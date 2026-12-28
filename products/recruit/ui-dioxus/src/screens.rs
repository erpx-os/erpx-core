use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Application, ApplicationAction, ApplicationDetail, ApplicationDocumentContext,
    ApplicationEvent, ApplicationPage, ApplicationReceipt, Candidate, CandidateReceipt,
    CandidatePrivacy, DocumentLink, DocumentPage, HireConsume, HireHandoff,
    HireHandoffDetail, HireHandoffQueueRow, HirePayGroupCreate,
    HirePayGroupOption, HirePersonMatch, HireWorkspace, OfferAction, OfferReceipt, Owner,
    PrivacyAction, PrivacyEvent,
    PrivacyReceipt, ProposalAction, ProposalReceipt, Recommendation, RecruitError, RecruitPort,
    Requisition, RequisitionAction, RequisitionDetail, RequisitionEvent, RequisitionPage,
    ERASED_CANDIDATE_LABEL, RequisitionReceipt, UploadFile, Workspace, upload_file_ok,
    upload_media_type,
};

const CSS: &str = include_str!("recruit.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const FORBIDDEN_TEXT: &str =
    "Access denied — you do not have permission to do this. Ask an administrator if this looks wrong.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a RecruitError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, RecruitError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn read_error<T>(value: Option<&Result<T, RecruitError>>) -> Option<RecruitError> {
    match view(value) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    }
}

pub fn entry_error(
    value: Option<&Result<Workspace, RecruitError>>,
) -> Option<RecruitError> {
    read_error(value)
}

pub fn entry_blocked(error: Option<&RecruitError>) -> bool {
    error.is_some()
}

pub fn hire_handoff_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<HireHandoffDetail>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<HireHandoffDetail>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|detail| want != Some(detail.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn candidate_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<Candidate>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<Candidate>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|candidate| want != Some(candidate.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn candidate_privacy_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<CandidatePrivacy>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<CandidatePrivacy>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|privacy| want != Some(privacy.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn application_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<ApplicationDetail>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<ApplicationDetail>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|detail| want != Some(detail.application.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn application_doc_context(
    record_pending: bool,
    doc_pending: bool,
    value: Option<&Result<Option<ApplicationDocumentContext>, RecruitError>>,
) -> Option<ApplicationDocumentContext> {
    if record_pending || doc_pending {
        return None;
    }
    match view(value) {
        View::Ready(Some(ctx)) => Some(ctx.clone()),
        _ => None,
    }
}

pub fn application_doc_context_error(
    record_pending: bool,
    doc_pending: bool,
    value: Option<&Result<Option<ApplicationDocumentContext>, RecruitError>>,
) -> Option<RecruitError> {
    if record_pending || doc_pending {
        return None;
    }
    match view(value) {
        View::Fail(error) if *error != RecruitError::Forbidden => Some(error.clone()),
        _ => None,
    }
}

pub fn hire_workspace_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<HireWorkspace>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<HireWorkspace>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|workspace| want != Some(workspace.handoff.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn requisition_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<Requisition>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<Requisition>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|req| want != Some(req.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn requisition_detail_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<RequisitionDetail>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<RequisitionDetail>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|detail| want != Some(detail.requisition.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn embedded_handoff_denied(error: Option<&RecruitError>) -> bool {
    matches!(error, Some(RecruitError::Forbidden))
}

pub fn error_line(error: &RecruitError) -> String {
    match error {
        RecruitError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        RecruitError::Forbidden => FORBIDDEN_TEXT.to_owned(),
        RecruitError::NotFound => "That record was not found.".to_owned(),
        RecruitError::Conflict(message) => message.clone(),
        RecruitError::Unavailable(message) => message.clone(),
        RecruitError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &RecruitError) -> bool {
    matches!(
        error,
        RecruitError::Unauthorized | RecruitError::Unavailable(_)
    )
}

pub fn held_uncertain(held: bool, error: Option<&RecruitError>) -> bool {
    held && error.is_some_and(retryable)
}

pub fn held_locked(held: bool, pending: bool, error: Option<&RecruitError>) -> bool {
    held && (pending || error.is_some_and(retryable))
}

pub fn document_held(
    add_held: bool,
    add_error: Option<&RecruitError>,
    bind_held: bool,
    bind_error: Option<&RecruitError>,
) -> bool {
    held_uncertain(add_held, add_error) || held_uncertain(bind_held, bind_error)
}

pub fn conflict_blocked(error: Option<&RecruitError>) -> bool {
    matches!(error, Some(RecruitError::Conflict(_)))
}

pub fn held_without_error(held: bool, error: Option<&RecruitError>) -> bool {
    held && error.is_none()
}

pub fn hide_pending<T>(pending: bool, value: Option<T>) -> Option<T> {
    if pending { None } else { value }
}

pub fn offer_saved_for(
    detail: Option<&ApplicationDetail>,
    draft: Option<&OfferCreateDraft>,
    receipt: &OfferReceipt,
) -> Option<OfferReceipt> {
    let detail = detail?;
    let draft = draft?;
    (draft.application_id == detail.application.id
        && receipt.id == format!("talent-offer-{}", draft.key))
        .then(|| receipt.clone())
}

pub fn offer_error_for(
    detail: Option<&ApplicationDetail>,
    draft: Option<&OfferCreateDraft>,
    error: &RecruitError,
) -> Option<RecruitError> {
    let detail = detail?;
    let draft = draft?;
    (draft.application_id == detail.application.id).then(|| error.clone())
}

pub fn offer_change_saved_for(
    detail: Option<&ApplicationDetail>,
    draft: Option<&OfferChangeDraft>,
    receipt: &OfferReceipt,
) -> Option<OfferReceipt> {
    let detail = detail?;
    let draft = draft?;
    let current = detail
        .offer
        .as_ref()
        .is_some_and(|offer| draft.offer_id == offer.id);
    (current && receipt.id == draft.offer_id).then(|| receipt.clone())
}

pub fn offer_change_error_for(
    detail: Option<&ApplicationDetail>,
    draft: Option<&OfferChangeDraft>,
    error: &RecruitError,
) -> Option<RecruitError> {
    let detail = detail?;
    let draft = draft?;
    let current = detail
        .offer
        .as_ref()
        .is_some_and(|offer| draft.offer_id == offer.id);
    current.then(|| error.clone())
}

pub fn requisition_row(req: &Requisition) -> Row {
    Row {
        id: req.id.clone(),
        title: req.title.clone(),
        sub: join_bits(&[&req.state, &format!("{} openings", req.openings)]),
        amount: req.starts.clone(),
    }
}

pub fn application_row(app: &Application) -> Row {
    Row {
        id: app.id.clone(),
        title: app.title.clone(),
        sub: app.candidate.clone(),
        amount: app.state.clone(),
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

pub fn requisition_rows(page: &RequisitionPage) -> Vec<Row> {
    page.items.iter().map(requisition_row).collect()
}

pub fn application_rows(page: &ApplicationPage) -> Vec<Row> {
    page.items.iter().map(application_row).collect()
}

pub const STAGES: [&str; 7] = [
    "applied",
    "interview",
    "selected",
    "offered",
    "accepted",
    "rejected",
    "withdrawn",
];

pub fn stage_label(status: &str) -> String {
    match status {
        "applied" => "Applied".to_owned(),
        "interview" => "Interview".to_owned(),
        "selected" => "Selected".to_owned(),
        "offered" => "Offered".to_owned(),
        "accepted" => "Accepted".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "withdrawn" => "Withdrawn".to_owned(),
        other => other.to_owned(),
    }
}

pub fn next_step(status: &str) -> Option<&'static str> {
    match status {
        "applied" => Some("Schedule interview"),
        "interview" => Some("Record proposal"),
        "selected" | "offered" => Some("Complete offer"),
        "accepted" => Some("Hired"),
        _ => None,
    }
}

pub fn action_label(action: ApplicationAction) -> &'static str {
    match action {
        ApplicationAction::Interview => "Schedule interview",
        ApplicationAction::Select => "Select candidate",
        ApplicationAction::Reject => "Reject candidate",
        ApplicationAction::Withdraw => "Withdraw candidate",
        ApplicationAction::Reassign => "Reassign owner",
        ApplicationAction::Reschedule => "Reschedule interview",
    }
}

pub fn legal_actions(
    status: &str,
    owner_eligible: Option<bool>,
    proposal_status: Option<&str>,
) -> Vec<ApplicationAction> {
    let mut actions = match status {
        "applied" => vec![
            ApplicationAction::Interview,
            ApplicationAction::Reject,
            ApplicationAction::Withdraw,
            ApplicationAction::Reassign,
        ],
        "interview" => {
            let mut actions = Vec::new();
            if proposal_status == Some("accepted") {
                actions.push(ApplicationAction::Select);
            }
            actions.push(ApplicationAction::Reschedule);
            actions.push(ApplicationAction::Withdraw);
            actions.push(ApplicationAction::Reassign);
            actions
        }
        "selected" => vec![
            ApplicationAction::Withdraw,
            ApplicationAction::Reassign,
        ],
        "offered" => vec![ApplicationAction::Reassign],
        _ => Vec::new(),
    };
    if owner_eligible == Some(false) && !actions.contains(&ApplicationAction::Reassign) {
        actions.push(ApplicationAction::Reassign);
    }
    actions
}

pub fn can_reject(detail: &ApplicationDetail) -> bool {
    matches!(
        (detail.actor_id.as_deref(), detail.created_by.as_deref()),
        (Some(actor), Some(created))
            if !actor.is_empty() && !created.is_empty() && actor != created
    )
}

pub fn purchase_ok(detail: &ApplicationDetail, capability: &str, settlement: bool) -> bool {
    match &detail.purchases {
        None => true,
        Some(controls) => controls.get(capability).is_some_and(|row| {
            if settlement {
                row.settle_existing
            } else {
                row.new_work
            }
        }),
    }
}

pub fn candidate_current(detail: &ApplicationDetail) -> bool {
    match detail.candidate_status.as_deref() {
        None => true,
        Some("active") => match detail.retention_until.as_deref() {
            None => true,
            Some(retention) => {
                let Some(retention_days) =
                    erpx_client::wire::booking::date_days(retention)
                else {
                    return false;
                };
                let Some(now) = erpx_client::now_ms() else {
                    return true;
                };
                retention_days >= now.div_euclid(86_400_000)
            }
        },
        Some(_) => false,
    }
}

fn retention_current(retention: &str) -> bool {
    let Some(days) = erpx_client::wire::booking::date_days(retention) else {
        return false;
    };
    let Some(now) = erpx_client::now_ms() else {
        return true;
    };
    days >= now.div_euclid(86_400_000)
}

fn retention_future(retention: &str) -> bool {
    let Some(days) = erpx_client::wire::booking::date_days(retention) else {
        return false;
    };
    let Some(now) = erpx_client::now_ms() else {
        return true;
    };
    days > now.div_euclid(86_400_000)
}

pub fn review_purchase_ok(detail: &ApplicationDetail, action: ProposalAction) -> bool {
    (action == ProposalAction::Reject || candidate_current(detail))
        && purchase_ok(
            detail,
            "recruit.applications",
            action == ProposalAction::Reject,
        )
}

pub fn legal_actions_for(detail: &ApplicationDetail) -> Vec<ApplicationAction> {
    let allowed = can_reject(detail);
    legal_actions(
        &detail.application.state,
        detail.owner_eligible,
        detail.proposal_status.as_deref(),
    )
    .into_iter()
    .filter(|act| {
        (allowed || *act != ApplicationAction::Reject)
            && (candidate_current(detail)
                || !matches!(
                    act,
                    ApplicationAction::Interview
                        | ApplicationAction::Select
                        | ApplicationAction::Reassign
                        | ApplicationAction::Reschedule
                ))
            && (*act != ApplicationAction::Reassign || !detail.owners.is_empty())
            && purchase_ok(
                detail,
                "recruit.applications",
                matches!(
                    act,
                    ApplicationAction::Withdraw
                        | ApplicationAction::Reject
                        | ApplicationAction::Reassign
                ),
            )
    })
    .collect()
}

pub fn change_ok(
    action: ApplicationAction,
    reason: &str,
    owner_id: &str,
    owners: &[Owner],
    starts: &str,
    ends: &str,
) -> bool {
    if !(3..=3000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action == ApplicationAction::Reassign {
        let owner = owner_id.trim();
        !owner.is_empty() && owners.iter().any(|person| person.id == owner)
    } else if matches!(
        action,
        ApplicationAction::Interview | ApplicationAction::Reschedule
    ) {
        schedule_of(starts, ends).is_some()
    } else {
        true
    }
}

pub fn change_submit_ok(
    detail: &ApplicationDetail,
    action: ApplicationAction,
    reason: &str,
    owner: &str,
    starts: &str,
    ends: &str,
) -> bool {
    detail.can_write == Some(true)
        && legal_actions_for(detail).contains(&action)
        && change_ok(action, reason, owner, &detail.owners, starts, ends)
}

pub fn score_of(text: &str) -> Option<i64> {
    let score = text.trim().parse::<i64>().ok()?;
    (0..=10_000).contains(&score).then_some(score)
}

pub fn schedule_of(starts: &str, ends: &str) -> Option<(i64, i64)> {
    let starts = starts.trim().parse::<i64>().ok()?;
    let ends = ends.trim().parse::<i64>().ok()?;
    (starts > 0 && ends > starts).then_some((starts, ends))
}

pub fn score_label(score_bps: i64) -> String {
    format!("{}.{:02}%", score_bps / 100, score_bps % 100)
}

pub fn recommendation_of(value: &str) -> Option<Recommendation> {
    match value {
        "hire" => Some(Recommendation::Hire),
        "hold" => Some(Recommendation::Hold),
        "reject" => Some(Recommendation::Reject),
        _ => None,
    }
}

pub fn recommendation_label(value: &str) -> String {
    match value {
        "hire" => "Hire".to_owned(),
        "hold" => "Hold".to_owned(),
        "reject" => "Reject".to_owned(),
        other => other.to_owned(),
    }
}

pub fn proposal_status_label(status: &str) -> String {
    match status {
        "submitted" => "Submitted".to_owned(),
        "accepted" => "Accepted".to_owned(),
        "rejected" => "Rejected".to_owned(),
        other => other.to_owned(),
    }
}

pub fn review_action_label(action: ProposalAction) -> &'static str {
    match action {
        ProposalAction::Accept => "Accept proposal",
        ProposalAction::Reject => "Reject proposal",
    }
}

pub fn proposal_ok(score: &str, evidence: &str) -> bool {
    score_of(score).is_some() && (3..=3000).contains(&evidence.trim().chars().count())
}

pub fn review_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn can_submit_proposal(detail: &ApplicationDetail) -> bool {
    detail.can_write == Some(true)
        && candidate_current(detail)
        && purchase_ok(detail, "recruit.applications", false)
        && detail.application.state == "interview"
        && detail.proposal.is_none()
        && detail.version.is_some_and(|version| version >= 1)
        && matches!(
            (detail.actor_id.as_deref(), detail.owner_id.as_deref()),
            (Some(actor), Some(owner)) if !actor.is_empty() && actor == owner
        )
}

pub fn can_review_proposal(detail: &ApplicationDetail) -> bool {
    let Some(proposal) = &detail.proposal else {
        return false;
    };
    detail.can_write == Some(true)
        && (purchase_ok(detail, "recruit.applications", false)
            || purchase_ok(detail, "recruit.applications", true))
        && detail.can_review == Some(true)
        && proposal.status == "submitted"
        && proposal.version >= 1
        && matches!(
            (detail.actor_id.as_deref(), proposal.submitted_by.as_deref()),
            (Some(actor), Some(submitted)) if !actor.is_empty() && !submitted.is_empty() && actor != submitted
        )
}

fn mint_proposal_key(prefix: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("{prefix}{nonce}");
    (8..=180).contains(&key.len()).then_some(key)
}

pub fn proposal_create_key() -> Option<String> {
    mint_proposal_key("rec-proposal-")
}

pub fn proposal_review_key() -> Option<String> {
    mint_proposal_key("rec-proposal-review-")
}

pub fn offer_create_key() -> Option<String> {
    mint_proposal_key("rec-offer-")
}

pub fn offer_change_key() -> Option<String> {
    mint_proposal_key("rec-offer-change-")
}

pub fn requisition_create_key() -> Option<String> {
    mint_proposal_key("rec-requisition-")
}

pub fn requisition_change_key() -> Option<String> {
    mint_proposal_key("rec-requisition-change-")
}

pub fn requisition_action_label(action: RequisitionAction) -> &'static str {
    match action {
        RequisitionAction::Approve => "Approve requisition",
        RequisitionAction::Reject => "Reject requisition",
        RequisitionAction::Open => "Open requisition",
        RequisitionAction::Close => "Close requisition",
        RequisitionAction::Cancel => "Cancel requisition",
    }
}

pub fn legal_requisition_actions(req: &Requisition) -> Vec<RequisitionAction> {
    let mut actions = Vec::new();
    if req.state == "draft" && req.can_approve == Some(true) {
        actions.push(RequisitionAction::Approve);
    }
    if req.state == "draft" && req.can_reject == Some(true) {
        actions.push(RequisitionAction::Reject);
    }
    if req.state == "approved" && req.can_open == Some(true) {
        actions.push(RequisitionAction::Open);
    }
    if req.state == "open" && req.can_close == Some(true) {
        actions.push(RequisitionAction::Close);
    }
    if req.state == "draft" && req.can_cancel == Some(true) {
        actions.push(RequisitionAction::Cancel);
    }
    actions
}

pub fn application_change_key() -> Option<String> {
    mint_proposal_key("rec-application-")
}

pub fn openings_of(text: &str) -> Option<i64> {
    let value = text.trim().parse::<i64>().ok()?;
    (1..=1000).contains(&value).then_some(value)
}

pub fn requisition_draft_ok(title: &str, openings: &str, starts: &str, description: &str) -> bool {
    let title = title.trim();
    let description = description.trim();
    (2..=160).contains(&title.chars().count())
        && !title.chars().any(char::is_control)
        && openings_of(openings).is_some()
        && date_ok(starts)
        && (3..=3000).contains(&description.chars().count())
        && !description.chars().any(char::is_control)
}

pub fn requisition_status_label(status: &str) -> String {
    match status {
        "draft" => "Draft".to_owned(),
        "approved" => "Approved".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "open" => "Open".to_owned(),
        "closed" => "Closed".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        other => other.to_owned(),
    }
}

pub fn currency_of(text: &str) -> Option<String> {
    let text = text.trim();
    (text.len() == 3 && text.bytes().all(|byte| byte.is_ascii_alphabetic()))
        .then(|| text.to_ascii_uppercase())
}

pub fn amount_minor_of(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || text.len() > 32 {
        return None;
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || whole.len() > 18
        || fraction.is_some_and(|seen| {
            seen.is_empty() || seen.len() > 2 || !seen.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let fraction: i64 = match fraction {
        None => 0,
        Some(value) if value.len() == 1 => value.parse::<i64>().ok()? * 10,
        Some(value) => value.parse().ok()?,
    };
    let amount = whole.checked_mul(100)?.checked_add(fraction)?;
    (amount <= 9_000_000_000_000_000).then_some(amount)
}

pub fn date_ok(text: &str) -> bool {
    let value = text.trim();
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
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
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

pub fn offer_draft_ok(
    currency: &str,
    amount: &str,
    start: &str,
    expires: &str,
    terms: &str,
) -> bool {
    currency_of(currency).is_some()
        && amount_minor_of(amount).is_some()
        && date_ok(start)
        && date_ok(expires)
        && start.trim() <= expires.trim()
        && (3..=3000).contains(&terms.trim().chars().count())
}

pub fn offer_change_ok(action: OfferAction, reason: &str, evidence: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
        && (action != OfferAction::Accept || (3..=3000).contains(&evidence.trim().chars().count()))
}

pub fn amount_label(minor: i64, currency: &str) -> String {
    format!("{currency} {}.{:02}", minor / 100, minor % 100)
}

pub fn offer_status_label(status: &str) -> String {
    match status {
        "draft" => "Draft".to_owned(),
        "approved" => "Approved".to_owned(),
        "sent" => "Sent".to_owned(),
        "accepted" => "Accepted".to_owned(),
        "declined" => "Declined".to_owned(),
        "withdrawn" => "Withdrawn".to_owned(),
        other => other.to_owned(),
    }
}

pub fn offer_action_label(action: OfferAction) -> &'static str {
    match action {
        OfferAction::Approve => "Approve offer",
        OfferAction::Send => "Send offer",
        OfferAction::Accept => "Accept offer",
        OfferAction::Decline => "Decline offer",
        OfferAction::Withdraw => "Withdraw offer",
    }
}

pub fn can_draft_offer(detail: &ApplicationDetail) -> bool {
    detail.can_write == Some(true)
        && purchase_ok(detail, "recruit.offers", false)
        && detail.application.state == "selected"
        && detail.offer.is_none()
        && detail.version.is_some_and(|version| version >= 1)
        && detail.proposal_status.as_deref() == Some("accepted")
}

pub fn legal_offer_actions(detail: &ApplicationDetail) -> Vec<OfferAction> {
    if detail.can_write != Some(true) {
        return Vec::new();
    }
    let Some(offer) = &detail.offer else {
        return Vec::new();
    };
    let independent = detail.can_review == Some(true)
        && matches!(
            (detail.actor_id.as_deref(), offer.created_by.as_deref()),
            (Some(actor), Some(created))
                if !actor.is_empty() && !created.is_empty() && actor != created
        );
    let actions = match offer.status.as_str() {
        "draft" => {
            let mut actions = Vec::new();
            if independent {
                actions.push(OfferAction::Approve);
            }
            actions.push(OfferAction::Withdraw);
            actions
        }
        "approved" => vec![OfferAction::Send, OfferAction::Withdraw],
        "sent" => vec![
            OfferAction::Accept,
            OfferAction::Decline,
            OfferAction::Withdraw,
        ],
        _ => Vec::new(),
    };
    actions
        .into_iter()
        .filter(|act| {
            purchase_ok(
                detail,
                "recruit.offers",
                matches!(
                    act,
                    OfferAction::Accept | OfferAction::Decline | OfferAction::Withdraw
                ),
            )
        })
        .collect()
}

pub fn privacy_status_label(status: &str) -> String {
    match status {
        "active" => "Active".to_owned(),
        "withdrawn" => "Withdrawn".to_owned(),
        "erased" => "Erased".to_owned(),
        other => other.to_owned(),
    }
}

pub fn privacy_action_of(wire: &str) -> Option<PrivacyAction> {
    match wire {
        "hold" => Some(PrivacyAction::Hold),
        "release" => Some(PrivacyAction::Release),
        "withdraw" => Some(PrivacyAction::Withdraw),
        "erase" => Some(PrivacyAction::Erase),
        _ => None,
    }
}

pub fn privacy_action_label(action: PrivacyAction) -> &'static str {
    match action {
        PrivacyAction::Hold => "Preserve candidate contact",
        PrivacyAction::Release => "Release candidate preservation hold",
        PrivacyAction::Withdraw => "Withdraw recruitment processing",
        PrivacyAction::Erase => "Independently erase withdrawn contact",
    }
}

pub fn privacy_action_note(action: PrivacyAction) -> &'static str {
    match action {
        PrivacyAction::Erase => {
            "This independently approved action erases recruitment contact fields after withdrawal and release of preservation holds. Original decisions, source identifiers and audit evidence remain."
        }
        PrivacyAction::Withdraw => {
            "Withdraw recruitment processing while preserving existing source decisions and Legal holds."
        }
        PrivacyAction::Hold => {
            "Preserve the existing contact record for an authorized obligation. The hold does not authorize new recruitment processing."
        }
        PrivacyAction::Release => {
            "Release the existing preservation hold after reviewing the obligation. Recruitment consent and withdrawal state remain separate."
        }
    }
}

pub fn legal_privacy_actions(view: &CandidatePrivacy) -> Vec<PrivacyAction> {
    let granted = |action: PrivacyAction| match action {
        PrivacyAction::Hold => view.can_hold == Some(true),
        PrivacyAction::Release => view.can_release == Some(true),
        PrivacyAction::Withdraw => view.can_withdraw == Some(true),
        PrivacyAction::Erase => view.can_erase == Some(true),
    };
    let purchased = |action: PrivacyAction| match &view.purchase {
        None => true,
        Some(purchase) => {
            if action == PrivacyAction::Withdraw {
                purchase.settle_existing
            } else {
                purchase.history
            }
        }
    };
    let state_ok = |action: PrivacyAction| match action {
        PrivacyAction::Hold => !view.privacy_hold && view.status != "erased",
        PrivacyAction::Release => view.privacy_hold && view.status != "erased",
        PrivacyAction::Withdraw => view.status == "active",
        PrivacyAction::Erase => view.status == "withdrawn" && !view.privacy_hold,
    };
    [
        PrivacyAction::Hold,
        PrivacyAction::Release,
        PrivacyAction::Withdraw,
        PrivacyAction::Erase,
    ]
    .into_iter()
    .filter(|action| granted(*action) && purchased(*action) && state_ok(*action))
    .collect()
}

pub fn candidate_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn candidate_record_section_is_index(section: &str) -> bool {
    candidate_record_section_ok(section)
}

pub fn requisition_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn application_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn hire_handoff_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn candidate_privacy_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn privacy_ok(reason: &str) -> bool {
    (8..=2000).contains(&reason.trim().chars().count())
}

fn civil_from_days(days_in: i64) -> (i64, i64, i64) {
    let shifted = days_in + 719_468;
    let era = shifted.div_euclid(146_097);
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub fn privacy_time_label(ms: i64) -> String {
    if ms < 0 {
        return ms.to_string();
    }
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    if !(1970..=9999).contains(&year) {
        return ms.to_string();
    }
    let hour = rest / 3_600_000;
    let minute = (rest % 3_600_000) / 60_000;
    let second = (rest % 60_000) / 1_000;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z",
        rest % 1_000
    )
}

pub fn privacy_event_line(event: &PrivacyEvent) -> String {
    let label = match privacy_action_of(&event.action) {
        Some(action) => privacy_action_label(action).to_owned(),
        None if event.action.is_empty() => "Privacy decision".to_owned(),
        None => event.action.clone(),
    };
    format!(
        "Revision {} · {} · {}",
        event.candidate_version,
        label,
        privacy_time_label(event.created_at)
    )
}

pub fn application_event_line(event: &ApplicationEvent) -> String {
    format!(
        "Version {} · {} · {}",
        event.version, event.action, event.reason
    )
}

pub fn requisition_event_line(event: &RequisitionEvent) -> String {
    format!(
        "Version {} · {} · {}",
        event.version, event.action, event.reason
    )
}

pub fn handoff_status_label(status: &str) -> String {
    match status {
        "open" => "Open".to_owned(),
        other => other.to_owned(),
    }
}

pub fn handoff_line(handoff: &HireHandoff) -> String {
    format!(
        "Accepted offer version {} · {}",
        handoff.source_offer_version,
        handoff_status_label(&handoff.status)
    )
}

pub fn application_handoff_id(detail: &ApplicationDetail) -> Option<&str> {
    detail
        .handoff
        .as_ref()
        .map(|handoff| handoff.id.as_str())
        .filter(|id| !id.trim().is_empty())
}

pub fn hire_handoff_consumed_label(consumed: bool) -> &'static str {
    if consumed {
        "Consumed by People"
    } else {
        "Waiting for People"
    }
}

pub fn hire_handoff_row(row: &HireHandoffQueueRow) -> Row {
    Row {
        id: row.id.clone(),
        title: if row.candidate_status == "erased" {
            ERASED_CANDIDATE_LABEL.to_owned()
        } else {
            row.legal_name.clone()
        },
        sub: join_bits(&[
            &row.job_title,
            &hire_handoff_consumed_label(row.consumed).to_owned(),
        ]),
        amount: amount_label(row.base_amount_minor, &row.currency),
    }
}

pub fn hire_handoff_rows(rows: &[HireHandoffQueueRow]) -> Vec<Row> {
    rows.iter().map(hire_handoff_row).collect()
}

pub const CANDIDATE_DOCUMENT_LABELS: [(&str, &str); 4] = [
    ("cv", "CV / résumé"),
    ("portfolio", "Portfolio"),
    ("work_sample", "Work sample"),
    ("background_document", "Background document"),
];

pub fn candidate_document_label(purpose: &str) -> &'static str {
    CANDIDATE_DOCUMENT_LABELS
        .iter()
        .find(|(key, _)| *key == purpose)
        .map(|(_, label)| *label)
        .unwrap_or("Document")
}

const MAX_DOCUMENT_VERSION: i64 = 9_007_199_254_740_991;

fn documents_readable(ctx: &ApplicationDocumentContext) -> bool {
    match ctx.can_read_documents {
        Some(readable) => readable,
        None => ctx.can_manage_documents == Some(true),
    }
}

pub fn can_read_candidate_documents(ctx: &ApplicationDocumentContext) -> bool {
    documents_readable(ctx)
        && ctx
            .candidate_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty())
        && ctx
            .candidate_version
            .is_some_and(|version| (1..=MAX_DOCUMENT_VERSION).contains(&version))
}

pub fn can_manage_candidate_documents(ctx: &ApplicationDocumentContext) -> bool {
    can_read_candidate_documents(ctx)
        && ctx.can_manage_documents == Some(true)
        && ctx.candidate_settle_existing != Some(false)
}

pub fn can_read_offer_documents(
    ctx: &ApplicationDocumentContext,
    detail: &ApplicationDetail,
) -> bool {
    documents_readable(ctx)
        && detail
            .offer
            .as_ref()
            .is_some_and(|offer| (1..=MAX_DOCUMENT_VERSION).contains(&offer.version))
}

pub const CANDIDATE_DOCUMENT_DESCRIPTIONS: [(&str, &str, &str); 4] = [
    (
        "cv",
        "Attach the candidate-provided CV for this retained candidate record.",
        "",
    ),
    (
        "portfolio",
        "Attach candidate portfolio material relevant to this application.",
        "",
    ),
    (
        "work_sample",
        "Attach a candidate-provided work sample with recorded consent.",
        "",
    ),
    (
        "background_document",
        "Attach authorized background or eligibility documents.",
        "Restricted to the assigned Talent owner and dedicated Talent document managers.",
    ),
];

pub const OFFER_DOCUMENT_DESCRIPTION: &str =
    "Attach the reviewed or signed offer revision. Candidate acceptance text remains separate workflow evidence.";

pub fn candidate_document_description(purpose: &str) -> &'static str {
    CANDIDATE_DOCUMENT_DESCRIPTIONS
        .iter()
        .find(|(key, _, _)| *key == purpose)
        .map(|(_, description, _)| *description)
        .unwrap_or("")
}

pub fn candidate_document_visibility(purpose: &str) -> &'static str {
    CANDIDATE_DOCUMENT_DESCRIPTIONS
        .iter()
        .find(|(key, _, _)| *key == purpose)
        .map(|(_, _, visibility)| *visibility)
        .unwrap_or("")
}

pub const HIRE_DELIVERY_NOTICE: &str = "Offer files remain read only until the original HR hire delivery is confirmed. Existing documents remain available. ไฟล์ข้อเสนอยังคงอ่านได้อย่างเดียวจนกว่าจะยืนยันการรับมอบผู้เข้าทำงานเดิมโดย HR เอกสารเดิมยังคงเปิดอ่านได้";

pub fn hire_delivery_notice(
    ctx: &ApplicationDocumentContext,
    detail: &ApplicationDetail,
) -> Option<&'static str> {
    let accepted = detail
        .offer
        .as_ref()
        .is_some_and(|offer| offer.status == "accepted");
    (accepted
        && ctx.can_manage_documents == Some(true)
        && ctx.offer_documents_editable == Some(false))
    .then_some(HIRE_DELIVERY_NOTICE)
}

pub fn candidate_row(candidate: &Candidate) -> Row {
    if candidate.status == "erased" {
        return Row {
            id: candidate.id.clone(),
            title: ERASED_CANDIDATE_LABEL.to_owned(),
            sub: privacy_status_label(&candidate.status),
            amount: candidate.retention_until.clone(),
        };
    }
    Row {
        id: candidate.id.clone(),
        title: candidate.name.clone(),
        sub: join_bits(&[
            &privacy_status_label(&candidate.status),
            &candidate.email,
        ]),
        amount: candidate.retention_until.clone(),
    }
}

pub fn candidate_rows(candidates: &[Candidate]) -> Vec<Row> {
    candidates.iter().map(candidate_row).collect()
}

pub fn home_application_candidate(app: &Application) -> String {
    if app.candidate == ERASED_CANDIDATE_LABEL {
        return ERASED_CANDIDATE_LABEL.to_owned();
    }
    app.candidate.clone()
}

pub fn home_application_rows(page: &ApplicationPage) -> Vec<Row> {
    page.items
        .iter()
        .map(|app| Row {
            id: app.id.clone(),
            title: app.title.clone(),
            sub: home_application_candidate(app),
            amount: stage_label(&app.state),
        })
        .collect()
}

pub fn can_manage_offer_documents(
    ctx: &ApplicationDocumentContext,
    detail: &ApplicationDetail,
) -> bool {
    can_read_offer_documents(ctx, detail)
        && ctx.offer_documents_editable == Some(true)
        && ctx.offer_settle_existing != Some(false)
}

pub fn hire_purchase_allows(purchase: Option<&crate::port::HirePurchase>, new_work: bool) -> bool {
    match purchase {
        None => true,
        Some(found) => {
            if new_work {
                found.new_work
            } else {
                found.settle_existing
            }
        }
    }
}

pub fn can_create_hire_pay_group(workspace: &HireWorkspace) -> bool {
    workspace.can_create_pay_group == Some(true)
        && workspace.receipt.is_none()
        && workspace.pay_groups.is_empty()
        && hire_purchase_allows(workspace.purchase.as_ref(), true)
}

pub fn can_consume_hire_handoff(workspace: &HireWorkspace) -> bool {
    workspace.can_consume
        && workspace.receipt.is_none()
        && hire_purchase_allows(workspace.purchase.as_ref(), true)
}

pub fn hire_pay_group_row(group: &HirePayGroupOption) -> Row {
    Row {
        id: group.id.clone(),
        title: group.name.clone(),
        sub: group.frequency.clone(),
        amount: group.currency.clone(),
    }
}

pub fn hire_person_row(person: &HirePersonMatch) -> Row {
    Row {
        id: person.id.clone(),
        title: person.legal_name.clone(),
        sub: join_bits(&[&person.status, &format!("version {}", person.version)]),
        amount: String::new(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HirePayGroupForm {
    pub name: String,
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
    pub timezone: String,
    pub overtime_bps: String,
    pub proration_method: String,
}

impl HirePayGroupForm {
    pub fn error(&self, workspace: &HireWorkspace) -> Option<String> {
        if !can_create_hire_pay_group(workspace) {
            return Some("This handoff cannot create a pay group.".to_owned());
        }
        let name_ok = !self.name.trim().is_empty() && self.name.trim().chars().count() <= 120;
        if !name_ok {
            return Some("Enter a pay group name between 1 and 120 characters.".to_owned());
        }
        let country = self.country_code.trim();
        if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Some("Enter a two-letter country code.".to_owned());
        }
        if !self
            .currency
            .trim()
            .eq_ignore_ascii_case(&workspace.handoff.currency)
        {
            return Some("Enter the handoff currency.".to_owned());
        }
        if !crate::port::HIRE_PAY_GROUP_FREQUENCIES.contains(&self.frequency.trim()) {
            return Some("Choose a valid pay frequency.".to_owned());
        }
        let tz = self.timezone.trim();
        if !tz.is_empty() && (tz.chars().count() > 80 || tz.chars().any(char::is_control)) {
            return Some("Enter a valid timezone.".to_owned());
        }
        let bps = self.overtime_bps.trim();
        if !bps.is_empty() {
            match bps.parse::<i64>() {
                Ok(value) if (10_000..=50_000).contains(&value) => {}
                _ => {
                    return Some(
                        "Enter an overtime multiplier between 10000 and 50000.".to_owned(),
                    );
                }
            }
        }
        let method = self.proration_method.trim();
        if !method.is_empty() && !crate::port::HIRE_PRORATION_METHODS.contains(&method) {
            return Some("Choose a valid proration method.".to_owned());
        }
        None
    }

    pub fn ok(&self, workspace: &HireWorkspace) -> bool {
        self.error(workspace).is_none()
    }

    pub fn request(&self, workspace: &HireWorkspace) -> Option<HirePayGroupCreate> {
        if !self.ok(workspace) {
            return None;
        }
        Some(HirePayGroupCreate {
            handoff_id: workspace.handoff.id.clone(),
            expected_offer_version: workspace.handoff.offer_version,
            expected_candidate_version: workspace.handoff.candidate_version,
            name: self.name.trim().to_owned(),
            country_code: self.country_code.trim().to_owned(),
            currency: self.currency.trim().to_owned(),
            frequency: self.frequency.trim().to_owned(),
            timezone: (!self.timezone.trim().is_empty()).then(|| self.timezone.trim().to_owned()),
            overtime_multiplier_bps: (!self.overtime_bps.trim().is_empty())
                .then(|| self.overtime_bps.trim().parse().ok())
                .flatten(),
            proration_method: (!self.proration_method.trim().is_empty())
                .then(|| self.proration_method.trim().to_owned()),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirePayGroupDraft {
    pub req: HirePayGroupCreate,
    pub key: String,
}

pub fn hire_pay_group_key() -> Option<String> {
    mint_proposal_key("rec-hire-pay-group-")
}

pub fn hire_consume_key() -> Option<String> {
    mint_proposal_key("rec-hire-consume-")
}

fn hire_key_ok(key: &str, prefix: &str) -> bool {
    key.starts_with(prefix) && (8..=180).contains(&key.len())
}

pub fn plan_hire_pay_group_create(
    current: &Option<HirePayGroupDraft>,
    workspace: &HireWorkspace,
    form: &HirePayGroupForm,
) -> Option<HirePayGroupDraft> {
    let req = form.request(workspace)?;
    if let Some(held) = current {
        if held.req == req && hire_key_ok(&held.key, "rec-hire-pay-group-") {
            return Some(held.clone());
        }
    }
    let key = hire_pay_group_key()?;
    Some(HirePayGroupDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HireConsumeForm {
    pub pay_group_id: String,
    pub country_code: String,
    pub reconcile_person_id: String,
    pub evidence_ref: String,
}

impl HireConsumeForm {
    pub fn person<'a>(&self, workspace: &'a HireWorkspace) -> Option<&'a HirePersonMatch> {
        let wanted = self.reconcile_person_id.trim();
        if wanted.is_empty() {
            return None;
        }
        workspace.people.iter().find(|person| person.id == wanted)
    }

    pub fn error(&self, workspace: &HireWorkspace) -> Option<String> {
        if !can_consume_hire_handoff(workspace) {
            return Some("This handoff cannot be consumed.".to_owned());
        }
        let group = self.pay_group_id.trim();
        if group.is_empty() || !workspace.pay_groups.iter().any(|found| found.id == group) {
            return Some("Choose an active same-currency company pay group.".to_owned());
        }
        let country = self.country_code.trim();
        if !country.is_empty()
            && (country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()))
        {
            return Some("Enter a two-letter country code.".to_owned());
        }
        if !workspace.people.is_empty() {
            match self.person(workspace) {
                Some(person) if person.status == "active" && person.merged_into_id.is_none() => {}
                _ => {
                    return Some(
                        "Reconcile the existing HR identity for this email before consuming."
                            .to_owned(),
                    );
                }
            }
        } else if !self.reconcile_person_id.trim().is_empty() {
            return Some("Reload this handoff before reconciling an identity.".to_owned());
        }
        let evidence = self.evidence_ref.trim();
        if !(8..=2000).contains(&evidence.chars().count()) {
            return Some(
                "Enter identity, acceptance and onboarding review evidence of at least 8 characters."
                    .to_owned(),
            );
        }
        None
    }

    pub fn ok(&self, workspace: &HireWorkspace) -> bool {
        self.error(workspace).is_none()
    }

    pub fn request(&self, workspace: &HireWorkspace) -> Option<HireConsume> {
        if !self.ok(workspace) {
            return None;
        }
        let person = self.person(workspace);
        Some(HireConsume {
            handoff_id: workspace.handoff.id.clone(),
            expected_offer_version: workspace.handoff.offer_version,
            expected_candidate_version: workspace.handoff.candidate_version,
            country_code: self.country_code.trim().to_owned(),
            pay_group_id: self.pay_group_id.trim().to_owned(),
            reconcile_person_id: person.map(|found| found.id.clone()),
            expected_person_version: person.map(|found| found.version),
            evidence_ref: self.evidence_ref.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireConsumeDraft {
    pub req: HireConsume,
    pub key: String,
}

pub fn plan_hire_consume(
    current: &Option<HireConsumeDraft>,
    workspace: &HireWorkspace,
    form: &HireConsumeForm,
) -> Option<HireConsumeDraft> {
    let req = form.request(workspace)?;
    if let Some(held) = current {
        if held.req == req && hire_key_ok(&held.key, "rec-hire-consume-") {
            return Some(held.clone());
        }
    }
    let key = hire_consume_key()?;
    Some(HireConsumeDraft { req, key })
}

pub fn size_text(bytes: Option<i64>) -> String {
    match bytes {
        Some(value) if value < 0 => "—".to_owned(),
        Some(value) if value < 1024 => format!("{value} B"),
        Some(value) if value < 1024 * 1024 => format!("{} KB", value.saturating_add(1023) / 1024),
        Some(value) => format!("{} MB", value.saturating_add(524_288) / 1_048_576),
        None => "—".to_owned(),
    }
}

fn document_line(link: &DocumentLink) -> String {
    let state = if link.ready() {
        "Ready".to_owned()
    } else {
        link.link_state.clone()
    };
    join_bits(&[
        &link.filename,
        &link.media_type,
        &size_text(link.bytes),
        &state,
    ])
}

pub fn document_lines(page: &DocumentPage) -> Vec<String> {
    let mut out = Vec::new();
    for set in &page.items {
        for link in &set.links {
            out.push(document_line(link));
        }
    }
    out
}

pub fn document_active(link: &DocumentLink) -> bool {
    !matches!(link.link_state.as_str(), "withdrawn" | "expired")
}

pub fn document_preview_ok(link: &DocumentLink) -> bool {
    document_active(link) && link.preview_available && !link.id.trim().is_empty()
}

pub fn document_download_ok(link: &DocumentLink) -> bool {
    document_active(link)
        && link.source_state.as_deref() == Some("available")
        && !link.id.trim().is_empty()
}

pub fn can_bind_document_set(page: &DocumentPage) -> Option<String> {
    page.items
        .iter()
        .find(|set| {
            set.state == "draft"
                && !set.links.is_empty()
                && set.links.iter().all(|link| {
                    !matches!(link.link_state.as_str(), "withdrawn" | "expired")
                        && link.source_state.as_deref() == Some("available")
                })
        })
        .map(|set| set.id.clone())
}

pub fn document_add_key() -> Option<String> {
    mint_proposal_key("rec-document-add-")
}

pub fn document_bind_key() -> Option<String> {
    mint_proposal_key("rec-document-bind-")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentAddDraft {
    pub target_id: String,
    pub purpose: String,
    pub expected_version: i64,
    pub file: UploadFile,
    pub key: String,
}

pub fn plan_document_add(
    current: &Option<DocumentAddDraft>,
    target_id: &str,
    purpose: &str,
    expected_version: i64,
    file: &UploadFile,
) -> Option<DocumentAddDraft> {
    let target_id = target_id.trim();
    if target_id.is_empty()
        || target_id.chars().count() > 200
        || purpose.trim().is_empty()
        || !(1..=MAX_DOCUMENT_VERSION).contains(&expected_version)
        || !upload_file_ok(file)
    {
        return None;
    }
    let key = match current {
        Some(held)
            if held.target_id == target_id
                && held.purpose == purpose
                && held.expected_version == expected_version
                && held.file == *file =>
        {
            held.key.clone()
        }
        _ => document_add_key()?,
    };
    Some(DocumentAddDraft {
        target_id: target_id.to_owned(),
        purpose: purpose.to_owned(),
        expected_version,
        file: file.clone(),
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentBindDraft {
    pub set_id: String,
    pub target_id: String,
    pub purpose: String,
    pub expected_version: i64,
    pub key: String,
}

pub fn plan_document_bind(
    current: &Option<DocumentBindDraft>,
    page: &DocumentPage,
    target_id: &str,
    purpose: &str,
    expected_version: i64,
) -> Option<DocumentBindDraft> {
    let target_id = target_id.trim();
    if target_id.is_empty()
        || target_id.chars().count() > 200
        || purpose.trim().is_empty()
        || !(1..=MAX_DOCUMENT_VERSION).contains(&expected_version)
    {
        return None;
    }
    let set_id = can_bind_document_set(page)?;
    let key = match current {
        Some(held)
            if held.set_id == set_id
                && held.target_id == target_id
                && held.purpose == purpose
                && held.expected_version == expected_version =>
        {
            held.key.clone()
        }
        _ => document_bind_key()?,
    };
    Some(DocumentBindDraft {
        set_id,
        target_id: target_id.to_owned(),
        purpose: purpose.to_owned(),
        expected_version,
        key,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentKind {
    Candidate,
    Offer,
}

pub fn privacy_change_key() -> Option<String> {
    mint_proposal_key("rec-privacy-change-")
}

pub fn candidate_create_key() -> Option<String> {
    mint_proposal_key("rec-candidate-")
}

pub fn application_create_key() -> Option<String> {
    mint_proposal_key("rec-application-create-")
}

pub fn can_create_candidate(workspace: &Workspace) -> bool {
    workspace.can_write == Some(true)
        && (!workspace.purchases_present || workspace.candidate_new_work)
}

pub fn can_create_application(workspace: &Workspace) -> bool {
    workspace.can_write == Some(true)
        && (!workspace.purchases_present || workspace.application_new_work)
}

pub fn email_ok(text: &str) -> bool {
    let value = text.trim();
    if value.is_empty() || value.chars().count() > 320 || value.chars().any(char::is_control) {
        return false;
    }
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty()
        || local.chars().count() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~.".contains(&byte)
        })
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.chars().count() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
        && labels.last().is_some_and(|label| {
            label.chars().count() >= 2 && label.bytes().all(|byte| byte.is_ascii_alphabetic())
        })
}

pub fn candidate_draft_ok(
    legal_name: &str,
    email: &str,
    phone: &str,
    consent_evidence: &str,
    retention_until: &str,
) -> bool {
    let legal_name = legal_name.trim();
    let phone = phone.trim();
    (2..=200).contains(&legal_name.chars().count())
        && !legal_name.chars().any(char::is_control)
        && email_ok(email)
        && phone.chars().count() <= 60
        && (3..=2000).contains(&consent_evidence.trim().chars().count())
        && !consent_evidence
            .trim()
            .chars()
            .any(char::is_control)
        && date_ok(retention_until)
        && retention_future(retention_until)
}

pub fn open_requisitions(workspace: &Workspace) -> Vec<&Requisition> {
    workspace
        .requisitions
        .iter()
        .filter(|req| req.state == "open")
        .collect()
}

pub fn active_candidates(workspace: &Workspace) -> Vec<&crate::port::Candidate> {
    workspace
        .candidates
        .iter()
        .filter(|cand| {
            cand.status == "active" && cand.version >= 1 && retention_current(&cand.retention_until)
        })
        .collect()
}

pub fn application_create_ok(
    workspace: &Workspace,
    requisition_id: &str,
    candidate_id: &str,
    owner_id: &str,
) -> bool {
    open_requisitions(workspace)
        .iter()
        .any(|req| req.id == requisition_id)
        && active_candidates(workspace)
            .iter()
            .any(|cand| cand.id == candidate_id)
        && workspace.people.iter().any(|person| person.id == owner_id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyChangeDraft {
    pub id: String,
    pub action: PrivacyAction,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub struct PrivacyChangeHandlers {
    pub pick: Callback<PrivacyAction>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalCreateDraft {
    pub application_id: String,
    pub application_version: i64,
    pub recommendation: Recommendation,
    pub score_bps: i64,
    pub evidence: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalReviewDraft {
    pub proposal_id: String,
    pub action: ProposalAction,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub struct ProposalHandlers {
    pub recommendation: Callback<Recommendation>,
    pub score: Callback<String>,
    pub evidence: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

pub struct ReviewHandlers {
    pub pick: Callback<ProposalAction>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferCreateDraft {
    pub application_id: String,
    pub application_version: i64,
    pub currency: String,
    pub base_amount: String,
    pub start_date: String,
    pub expires_on: String,
    pub terms: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferChangeDraft {
    pub offer_id: String,
    pub action: OfferAction,
    pub expected_version: i64,
    pub reason: String,
    pub acceptance_evidence: Option<String>,
    pub key: String,
}

pub struct OfferHandlers {
    pub currency: Callback<String>,
    pub amount: Callback<String>,
    pub start: Callback<String>,
    pub expires: Callback<String>,
    pub terms: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

pub struct OfferChangeHandlers {
    pub pick: Callback<OfferAction>,
    pub reason: Callback<String>,
    pub evidence: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionCreateDraft {
    pub title: String,
    pub openings: i64,
    pub starts: String,
    pub description: String,
    pub key: String,
}

pub struct RequisitionCreateHandlers {
    pub title: Callback<String>,
    pub openings: Callback<String>,
    pub starts: Callback<String>,
    pub description: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionChangeDraft {
    pub id: String,
    pub action: RequisitionAction,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub struct RequisitionChangeHandlers {
    pub pick: Callback<RequisitionAction>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeDraft {
    pub id: String,
    pub action: ApplicationAction,
    pub expected_version: i64,
    pub reason: String,
    pub owner_id: Option<String>,
    pub schedule: Option<(i64, i64)>,
    pub current_status: String,
    pub key: String,
}

pub struct ChangeHandlers {
    pub pick: Callback<ApplicationAction>,
    pub owner: Callback<String>,
    pub reason: Callback<String>,
    pub starts: Callback<String>,
    pub ends: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateCreateDraft {
    pub legal_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub consent_evidence: String,
    pub retention_until: String,
    pub key: String,
}

pub struct CandidateCreateHandlers {
    pub name: Callback<String>,
    pub email: Callback<String>,
    pub phone: Callback<String>,
    pub consent: Callback<String>,
    pub retention: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationCreateDraft {
    pub requisition_id: String,
    pub requisition_version: i64,
    pub candidate_id: String,
    pub owner_id: String,
    pub key: String,
}

pub struct ApplicationCreateHandlers {
    pub requisition: Callback<String>,
    pub candidate: Callback<String>,
    pub owner: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

pub fn stage_counts(page: &ApplicationPage) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> =
        STAGES.iter().map(|stage| (stage.to_string(), 0)).collect();
    for app in &page.items {
        match counts.iter_mut().find(|(stage, _)| stage == &app.state) {
            Some((_, count)) => *count += 1,
            None => counts.push((app.state.clone(), 1)),
        }
    }
    counts
}

pub fn pipeline_jobs(page: &ApplicationPage) -> Vec<String> {
    let mut jobs: Vec<String> = Vec::new();
    for app in &page.items {
        if !jobs.contains(&app.title) {
            jobs.push(app.title.clone());
        }
    }
    jobs
}

pub fn filter_applications<'a>(
    page: &'a ApplicationPage,
    stage: Option<&str>,
    job: Option<&str>,
    query: &str,
) -> Vec<&'a Application> {
    let needle = query.trim().to_lowercase();
    page.items
        .iter()
        .filter(|app| stage.is_none_or(|stage| app.state == stage))
        .filter(|app| job.is_none_or(|job| job.is_empty() || app.title == job))
        .filter(|app| {
            needle.is_empty()
                || app.candidate.to_lowercase().contains(&needle)
                || app.title.to_lowercase().contains(&needle)
        })
        .collect()
}

fn tile<T>(value: View<T>, count: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (count(page).to_string(), "First page".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "rec-head",
            p { class: "rec-eyebrow", "Recruit · {slug}" }
            h1 { class: "rec-title", "{title}" }
        }
    }
}

fn fail_block(error: &RecruitError, retry: Callback<()>) -> Element {
    if *error == RecruitError::Unauthorized {
        rsx! {
            div { class: "rec-signin", role: "alert",
                p { class: "rec-signin-title", "Sign-in required" }
                p { class: "rec-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "rec-load-error",
                p { class: "rec-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn requisition_detail(req: &Requisition) -> Element {
    rsx! {
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Job title" } dd { "{req.title}" } }
            div { class: "rec-field", dt { "Openings" } dd { "{req.openings}" } }
            div { class: "rec-field", dt { "Target start" } dd { "{req.starts}" } }
            div { class: "rec-field", dt { "State" } dd { "{requisition_status_label(&req.state)}" } }
            div { class: "rec-field", dt { "Version" } dd { "{req.version}" } }
            if let Some(created_by) = &req.created_by {
                div { class: "rec-field", dt { "Created by" } dd { "{created_by}" } }
            }
        }
    }
}

fn requisition_history_view(detail: &RequisitionDetail) -> Element {
    rsx! {
        section { class: "rec-actions", aria_label: "Requisition history",
            h3 { class: "rec-h3", "Requisition history" }
            if detail.events.is_empty() {
                p { class: "rec-muted", "No requisition history has been recorded." }
            } else {
                for event in detail.events.clone() {
                    p { class: "rec-muted", "{requisition_event_line(&event)}" }
                }
            }
        }
    }
}

fn candidate_detail(candidate: &Candidate) -> Element {
    rsx! {
        if candidate.status == "erased" {
            p { class: "rec-blocker", role: "alert",
                "This candidate contact has been erased. Original decisions and audit evidence remain."
            }
        }
        dl { class: "rec-fields",
            if candidate.status != "erased" {
                div { class: "rec-field", dt { "Candidate" } dd { "{candidate.name}" } }
                div { class: "rec-field", dt { "Email" } dd { "{candidate.email}" } }
                if let Some(phone) = &candidate.phone {
                    div { class: "rec-field", dt { "Phone" } dd { "{phone}" } }
                }
            }
            div { class: "rec-field", dt { "Status" } dd { "{privacy_status_label(&candidate.status)}" } }
            div { class: "rec-field", dt { "Retained until" } dd { "{candidate.retention_until}" } }
            div { class: "rec-field", dt { "Version" } dd { "{candidate.version}" } }
        }
    }
}

fn home_application_detail(app: &Application) -> Element {
    rsx! {
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Job title" } dd { "{app.title}" } }
            div { class: "rec-field", dt { "Candidate" } dd { "{home_application_candidate(app)}" } }
            div { class: "rec-field", dt { "Stage" } dd { "{stage_label(&app.state)}" } }
            if let Some(step) = next_step(&app.state) {
                div { class: "rec-field", dt { "Next step" } dd { "{step}" } }
            }
        }
    }
}

fn candidate_privacy_detail(view: &CandidatePrivacy) -> Element {
    rsx! {
        if view.status == "erased" {
            p { class: "rec-blocker", role: "alert",
                "This candidate contact has been erased. Original decisions and audit evidence remain."
            }
        }
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Candidate" } dd { "{view.id}" } }
            div { class: "rec-field", dt { "Status" } dd { "{privacy_status_label(&view.status)}" } }
            div { class: "rec-field", dt { "Version" } dd { "{view.version}" } }
            div { class: "rec-field", dt { "Retained until" } dd { "{view.retention_until}" } }
            div { class: "rec-field",
                dt { "Preservation hold" }
                dd { if view.privacy_hold { "Active" } else { "Released" } }
            }
        }
        section { class: "rec-actions", aria_label: "Privacy decisions",
            h3 { class: "rec-h3", "Privacy decisions" }
            if view.history.is_empty() {
                p { class: "rec-muted", "No privacy decisions have been recorded." }
            } else {
                for event in view.history.clone() {
                    p { class: "rec-muted", "{privacy_event_line(&event)}" }
                }
            }
        }
    }
}

fn hire_handoff_detail_view(detail: &HireHandoffDetail) -> Element {
    rsx! {
        if detail.candidate_status == "erased" {
            p { class: "rec-blocker", role: "alert",
                "This candidate contact has been erased. Original decisions and audit evidence remain."
            }
        }
        dl { class: "rec-fields",
            if detail.candidate_status != "erased" {
                div { class: "rec-field", dt { "Candidate" } dd { "{detail.legal_name}" } }
                div { class: "rec-field", dt { "Email" } dd { "{detail.email}" } }
                if let Some(phone) = &detail.phone {
                    div { class: "rec-field", dt { "Phone" } dd { "{phone}" } }
                }
            }
            div { class: "rec-field", dt { "Job title" } dd { "{detail.job_title}" } }
            div { class: "rec-field", dt { "Start date" } dd { "{detail.start_date}" } }
            div { class: "rec-field", dt { "Base amount" } dd { "{amount_label(detail.base_amount_minor, &detail.currency)}" } }
            div { class: "rec-field", dt { "Offer" } dd { "{detail.offer_id} · version {detail.offer_version} · {offer_status_label(&detail.offer_status)}" } }
            div { class: "rec-field", dt { "Candidate status" } dd { "{detail.candidate_status}" } }
            div { class: "rec-field", dt { "Candidate version" } dd { "{detail.candidate_version}" } }
            div { class: "rec-field", dt { "Retention until" } dd { "{detail.retention_until}" } }
            div { class: "rec-field", dt { "State" } dd { "{handoff_status_label(&detail.status)}" } }
        }
        p { class: "rec-muted", "Company HR completes onboarding in People. Consume this accepted hire below, or review it in People." }
    }
}

#[allow(clippy::too_many_arguments)]
fn privacy_change_view(
    view: &CandidatePrivacy,
    action: Option<PrivacyAction>,
    reason: &str,
    saving: bool,
    uncertain: bool,
    saved: Option<&PrivacyReceipt>,
    error: Option<&RecruitError>,
    h: PrivacyChangeHandlers,
) -> Element {
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Privacy decision saved" }
                p { class: "rec-muted", "{privacy_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh candidate"
                }
            }
        };
    }
    let actions = legal_privacy_actions(view);
    if actions.is_empty() {
        let note = if view.status == "erased" {
            "This candidate contact has been erased, so no further privacy decision is available."
        } else {
            "No privacy decisions are available for your current role and package."
        };
        return rsx! {
            div { class: "rec-actions",
                h3 { class: "rec-h3", "Privacy decision" }
                p { class: "rec-muted", "{note}" }
            }
        };
    }
    let ready_ok = action.is_some_and(|act| {
        actions.contains(&act) && privacy_ok(reason)
    });
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Privacy decision" }
            div { class: "rec-stages", role: "group", aria_label: "Privacy decision",
                for act in actions.clone() {
                    button {
                        key: "{act.wire()}",
                        class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                        aria_pressed: if Some(act) == action { "true" } else { "false" },
                        disabled: saving,
                        onclick: move |_| h.pick.call(act),
                        span { class: "rec-stage-label", "{privacy_action_label(act)}" }
                    }
                }
            }
            if let Some(act) = action {
                p { class: "rec-muted", "{privacy_action_note(act)}" }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-privacy-reason", "Privacy decision reason" }
                textarea {
                    id: "rec-privacy-reason",
                    class: "rec-input rec-area",
                    placeholder: "Why is this privacy decision being made?",
                    value: "{reason}",
                    disabled: saving,
                    oninput: move |event| h.reason.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else if let Some(act) = action {
                        "{privacy_action_label(act)}"
                    } else {
                        "Privacy decision"
                    }
                }
                if saving && !uncertain {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
                if uncertain {
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.retry.call(()),
                        "Retry submitted privacy action"
                    }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh candidate"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

fn application_detail_full(detail: &ApplicationDetail) -> Element {
    let app = &detail.application;
    rsx! {
        if detail.owner_eligible == Some(false) {
            p { class: "rec-blocker", role: "alert",
                "Owner is no longer eligible; a Talent reviewer must reassign this application."
            }
        }
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Candidate" } dd { "{app.candidate}" } }
            if let Some(email) = &detail.candidate_email {
                div { class: "rec-field", dt { "Candidate email" } dd { "{email}" } }
            }
            div { class: "rec-field", dt { "Job title" } dd { "{app.title}" } }
            if let Some(requisition_id) = &detail.requisition_id {
                div { class: "rec-field", dt { "Requisition" } dd { "{requisition_id}" } }
            }
            div { class: "rec-field", dt { "Stage" } dd { "{stage_label(&app.state)}" } }
            if let Some(step) = next_step(&app.state) {
                div { class: "rec-field", dt { "Next step" } dd { "{step}" } }
            }
            if let Some(until) = &detail.retention_until {
                div { class: "rec-field", dt { "Candidate retention until" } dd { "{until}" } }
            }
            if let (Some(starts), Some(ends)) = (detail.interview_starts_at, detail.interview_ends_at) {
                div { class: "rec-field", dt { "Interview window" } dd { "{starts} to {ends}" } }
            }
            if let Some(eligible) = detail.owner_eligible {
                div { class: "rec-field",
                    dt { "Owner eligibility" }
                    dd { if eligible { "Eligible" } else { "Needs reassignment" } }
                }
            }
        }
        section { class: "rec-actions", aria_label: "Application history",
            h3 { class: "rec-h3", "Application history" }
            if detail.history.is_empty() {
                p { class: "rec-muted", "No application history has been recorded." }
            } else {
                for event in detail.history.clone() {
                    p { class: "rec-muted", "{application_event_line(&event)}" }
                }
            }
        }
        if let Some(handoff) = &detail.handoff {
            section { class: "rec-actions", aria_label: "Onboarding handoff",
                h3 { class: "rec-h3", "Onboarding handoff" }
                p { class: "rec-muted", "{handoff_line(handoff)}" }
                p { class: "rec-muted", "Company HR completes onboarding in People. Open hire handoff {handoff.id} to consume this accepted hire into HR onboarding." }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn application_change_view(
    detail: &ApplicationDetail,
    action: Option<ApplicationAction>,
    reason: &str,
    owner: &str,
    starts: &str,
    ends: &str,
    saving: bool,
    saved: Option<&ApplicationReceipt>,
    error: Option<&RecruitError>,
    h: ChangeHandlers,
) -> Element {
    if detail.can_write == Some(false) {
        return rsx! {
            div { class: "rec-notice rec-actions",
                p { class: "rec-signin-title", "View only" }
                p { class: "rec-muted", "You do not have write access in this workspace, so this application cannot be changed here. You can still view the candidate." }
            }
        };
    }
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Change saved" }
                p { class: "rec-muted", "{stage_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    let app = &detail.application;
    let actions = legal_actions_for(detail);
    if detail.version.is_none() {
        return rsx! {
            p { class: "rec-muted rec-actions", "Refresh the application before continuing." }
        };
    }
    let ready_ok = action.is_some_and(|act| change_ok(act, reason, owner, &detail.owners, starts, ends));
    let reason_bad = action.is_some()
        && !reason.trim().is_empty()
        && !(3..=3000).contains(&reason.trim().chars().count());
    let reason_by = if reason_bad {
        "rec-change-reason-hint rec-change-reason-error"
    } else {
        "rec-change-reason-hint"
    };
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Change application" }
            if actions.is_empty() {
                p { class: "rec-muted", "No changes are available while this application is {stage_label(&app.state)}." }
            } else {
                div { class: "rec-stages", role: "group", aria_label: "Application change",
                    for act in actions.clone() {
                        button {
                            key: "{act.wire()}",
                            class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                            aria_pressed: if Some(act) == action { "true" } else { "false" },
                            disabled: saving,
                            onclick: move |_| h.pick.call(act),
                            span { class: "rec-stage-label", "{action_label(act)}" }
                        }
                    }
                }
                if app.state == "interview" && detail.proposal_status.as_deref() != Some("accepted") {
                    p { class: "rec-muted", "Selecting a candidate needs an accepted proposal first." }
                }
                if app.state == "applied" && !can_reject(detail) {
                    p { class: "rec-muted", "The person who created this application cannot reject it; an independent reviewer must." }
                }
                if !candidate_current(detail) {
                    p { class: "rec-muted", "Current recruitment consent and retention evidence are required before progressing this application." }
                }
                div { class: "rec-filters",
                    if action == Some(ApplicationAction::Reassign) {
                        div { class: "rec-filter",
                            label { class: "rec-label", r#for: "rec-change-owner", "Owner" }
                            select {
                                id: "rec-change-owner",
                                class: "rec-input",
                                value: "{owner}",
                                disabled: saving,
                                onchange: move |event| h.owner.call(event.value()),
                                option { value: "", "Choose owner" }
                                for person in detail.owners.clone() {
                                    option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                }
                            }
                        }
                    }
                    if matches!(action, Some(ApplicationAction::Interview) | Some(ApplicationAction::Reschedule)) {
                        div { class: "rec-filter",
                            label { class: "rec-label", r#for: "rec-change-starts", "Interview start (epoch ms)" }
                            input {
                                id: "rec-change-starts",
                                class: "rec-input",
                                r#type: "text",
                                placeholder: "Example: 1800003600000",
                                value: "{starts}",
                                disabled: saving,
                                oninput: move |event| h.starts.call(event.value()),
                            }
                        }
                        div { class: "rec-filter",
                            label { class: "rec-label", r#for: "rec-change-ends", "Interview end (epoch ms)" }
                            input {
                                id: "rec-change-ends",
                                class: "rec-input",
                                r#type: "text",
                                placeholder: "Example: 1800007200000",
                                value: "{ends}",
                                disabled: saving,
                                oninput: move |event| h.ends.call(event.value()),
                            }
                        }
                        if action == Some(ApplicationAction::Reschedule) {
                            if let (Some(cur_starts), Some(cur_ends)) = (detail.interview_starts_at, detail.interview_ends_at) {
                                p { class: "rec-muted", "Current interview: {cur_starts} to {cur_ends} (epoch ms)." }
                            }
                        }
                    }
                    div { class: "rec-filter",
                        label { class: "rec-label", r#for: "rec-change-reason", "Reason" }
                        input {
                            id: "rec-change-reason",
                            class: "rec-input",
                            r#type: "text",
                            placeholder: "Why is this change being made?",
                            value: "{reason}",
                            aria_invalid: if reason_bad { "true" } else { "false" },
                            aria_describedby: "{reason_by}",
                            disabled: saving,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                        p { id: "rec-change-reason-hint", class: "rec-muted", "A reason of 3 to 3,000 characters is required." }
                        if reason_bad {
                            p { id: "rec-change-reason-error", class: "rec-error", role: "alert", "Use 3 to 3,000 characters." }
                        }
                    }
                }
                if action == Some(ApplicationAction::Reassign) && detail.owners.is_empty() {
                    p { class: "rec-muted", "No eligible owners are listed for this workspace." }
                }
                div { class: "rec-change-actions",
                    button {
                        class: "rec-btn",
                        disabled: saving || !ready_ok || conflict_blocked(error),
                        onclick: move |_| h.submit.call(()),
                        if saving {
                            "Saving…"
                        } else if let Some(act) = action {
                            "{action_label(act)}"
                        } else {
                            "Change application"
                        }
                    }
                    if saving {
                        span { class: "rec-muted", role: "status", "Saving…" }
                    }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh application"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn proposal_view(
    detail: &ApplicationDetail,
    recommendation: Recommendation,
    score: &str,
    evidence: &str,
    saving: bool,
    saved: Option<&ProposalReceipt>,
    error: Option<&RecruitError>,
    h: ProposalHandlers,
) -> Element {
    if let Some(proposal) = &detail.proposal {
        return rsx! {
            div { class: "rec-actions",
                h3 { class: "rec-h3", "Interview feedback" }
                dl { class: "rec-fields",
                    div { class: "rec-field",
                        dt { "Recommendation" }
                        dd { "{recommendation_label(&proposal.recommendation)}" }
                    }
                    div { class: "rec-field",
                        dt { "Score" }
                        dd { "{score_label(proposal.score_bps)}" }
                    }
                    div { class: "rec-field",
                        dt { "Proposal" }
                        dd { "{proposal_status_label(&proposal.status)}" }
                    }
                    div { class: "rec-field",
                        dt { "Evidence" }
                        dd { "{proposal.evidence}" }
                    }
                }
            }
        };
    }
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    if detail.application.state != "interview" {
        return rsx! {};
    }
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Interview feedback saved" }
                p { class: "rec-muted", "{proposal_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    if !can_submit_proposal(detail) {
        let note = match (detail.actor_id.as_deref(), detail.owner_id.as_deref()) {
            (Some(actor), Some(owner)) if !actor.is_empty() && actor != owner => {
                "Only the application owner can record interview feedback for this candidate."
            }
            _ if !candidate_current(detail) => {
                "Current recruitment consent and retention evidence are required before recording interview feedback for this candidate."
            }
            _ if detail.version.is_none() => {
                "Refresh the application before recording interview feedback."
            }
            _ => "The application owner can record interview feedback here.",
        };
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = proposal_ok(score, evidence);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Interview feedback" }
            div { class: "rec-filters",
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-proposal-recommendation", "Recommendation" }
                    select {
                        id: "rec-proposal-recommendation",
                        class: "rec-input",
                        value: "{recommendation.wire()}",
                        disabled: saving,
                        onchange: move |event| {
                            if let Some(value) = recommendation_of(&event.value()) {
                                h.recommendation.call(value);
                            }
                        },
                        option { value: "hire", "Hire" }
                        option { value: "hold", "Hold" }
                        option { value: "reject", "Reject" }
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-proposal-score", "Score (0 to 10000)" }
                    input {
                        id: "rec-proposal-score",
                        class: "rec-input",
                        r#type: "number",
                        min: "0",
                        max: "10000",
                        step: "1",
                        placeholder: "8750",
                        value: "{score}",
                        disabled: saving,
                        oninput: move |event| h.score.call(event.value()),
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-proposal-evidence", "Interview evidence" }
                textarea {
                    id: "rec-proposal-evidence",
                    class: "rec-input rec-area",
                    rows: "3",
                    placeholder: "What did the interview show?",
                    value: "{evidence}",
                    disabled: saving,
                    oninput: move |event| h.evidence.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else {
                        "Submit interview feedback"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh application"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn review_view(
    detail: &ApplicationDetail,
    action: Option<ProposalAction>,
    reason: &str,
    saving: bool,
    saved: Option<&ProposalReceipt>,
    error: Option<&RecruitError>,
    h: ReviewHandlers,
) -> Element {
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    let Some(proposal) = &detail.proposal else {
        return rsx! {};
    };
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Proposal review saved" }
                p { class: "rec-muted", "{proposal_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    if !can_review_proposal(detail) {
        let note = match (detail.actor_id.as_deref(), proposal.submitted_by.as_deref()) {
            (Some(actor), Some(submitted)) if !actor.is_empty() && actor == submitted => {
                "An independent reviewer must review this proposal."
            }
            _ if detail.can_review != Some(true) => {
                "Proposal review needs reviewer access in this workspace."
            }
            _ if proposal.status == "submitted" => {
                "This proposal is waiting for an independent review."
            }
            _ => "",
        };
        if note.is_empty() {
            return rsx! {};
        }
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = action.is_some_and(|act| review_purchase_ok(detail, act)) && review_ok(reason);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Review proposal" }
            if !candidate_current(detail) {
                p { class: "rec-muted", "Accepting this proposal needs current recruitment consent and retention evidence for this candidate." }
            }
            div { class: "rec-stages", role: "group", aria_label: "Proposal review",
                for act in [ProposalAction::Accept, ProposalAction::Reject] {
                    if review_purchase_ok(detail, act) {
                        button {
                            key: "{act.wire()}",
                            class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                            aria_pressed: if Some(act) == action { "true" } else { "false" },
                            disabled: saving,
                            onclick: move |_| h.pick.call(act),
                            span { class: "rec-stage-label", "{review_action_label(act)}" }
                        }
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-review-reason", "Reason" }
                input {
                    id: "rec-review-reason",
                    class: "rec-input",
                    r#type: "text",
                    placeholder: "Why is this proposal being reviewed this way?",
                    value: "{reason}",
                    disabled: saving,
                    oninput: move |event| h.reason.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else if let Some(act) = action.filter(|act| review_purchase_ok(detail, *act)) {
                        "{review_action_label(act)}"
                    } else {
                        "Review proposal"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh application"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn offer_view(
    detail: &ApplicationDetail,
    currency: &str,
    amount: &str,
    start: &str,
    expires: &str,
    terms: &str,
    saving: bool,
    saved: Option<&OfferReceipt>,
    error: Option<&RecruitError>,
    h: OfferHandlers,
) -> Element {
    if let Some(offer) = &detail.offer {
        return rsx! {
            div { class: "rec-actions",
                h3 { class: "rec-h3", "Offer" }
                dl { class: "rec-fields",
                    div { class: "rec-field",
                        dt { "Offer status" }
                        dd { "{offer_status_label(&offer.status)}" }
                    }
                    div { class: "rec-field",
                        dt { "Monthly compensation" }
                        dd { "{amount_label(offer.base_amount_minor, &offer.currency)}" }
                    }
                    div { class: "rec-field",
                        dt { "Start date" }
                        dd { "{offer.start_date}" }
                    }
                    div { class: "rec-field",
                        dt { "Expiry date" }
                        dd { "{offer.expires_on}" }
                    }
                    div { class: "rec-field",
                        dt { "Terms" }
                        dd { "{offer.terms}" }
                    }
                    if let Some(evidence) = &offer.accepted_evidence {
                        div { class: "rec-field",
                            dt { "Acceptance evidence" }
                            dd { "{evidence}" }
                        }
                    }
                }
            }
        };
    }
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    if detail.application.state != "selected" {
        return rsx! {};
    }
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Offer drafted" }
                p { class: "rec-muted", "{offer_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    if !can_draft_offer(detail) {
        let note = match detail.proposal_status.as_deref() {
            Some("accepted") => "Refresh the application before drafting an offer.",
            _ => "Drafting an offer needs an accepted proposal for this selected candidate.",
        };
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = offer_draft_ok(currency, amount, start, expires, terms);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Draft offer" }
            div { class: "rec-filters",
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-currency", "Currency" }
                    input {
                        id: "rec-offer-currency",
                        class: "rec-input",
                        r#type: "text",
                        placeholder: "THB",
                        value: "{currency}",
                        disabled: saving,
                        oninput: move |event| h.currency.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-amount", "Monthly amount" }
                    input {
                        id: "rec-offer-amount",
                        class: "rec-input",
                        r#type: "text",
                        placeholder: "45000.50",
                        value: "{amount}",
                        disabled: saving,
                        oninput: move |event| h.amount.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-start", "Start date" }
                    input {
                        id: "rec-offer-start",
                        class: "rec-input",
                        r#type: "date",
                        value: "{start}",
                        disabled: saving,
                        oninput: move |event| h.start.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-expires", "Expiry date" }
                    input {
                        id: "rec-offer-expires",
                        class: "rec-input",
                        r#type: "date",
                        value: "{expires}",
                        disabled: saving,
                        oninput: move |event| h.expires.call(event.value()),
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-offer-terms", "Terms" }
                textarea {
                    id: "rec-offer-terms",
                    class: "rec-input rec-area",
                    rows: "3",
                    placeholder: "Terms of this offer",
                    value: "{terms}",
                    disabled: saving,
                    oninput: move |event| h.terms.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else {
                        "Draft offer"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh application"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn offer_change_view(
    detail: &ApplicationDetail,
    action: Option<OfferAction>,
    reason: &str,
    evidence: &str,
    saving: bool,
    saved: Option<&OfferReceipt>,
    error: Option<&RecruitError>,
    h: OfferChangeHandlers,
) -> Element {
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    let Some(offer) = &detail.offer else {
        return rsx! {};
    };
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Offer saved" }
                p { class: "rec-muted", "{offer_status_label(&receipt.status)} · Version {receipt.version}" }
                if let Some(handoff) = &receipt.handoff_id {
                    p { class: "rec-muted", "Hire handoff {handoff}" }
                }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    let actions = legal_offer_actions(detail);
    if actions.is_empty() {
        let note = match (
            offer.status.as_str(),
            detail.actor_id.as_deref(),
            offer.created_by.as_deref(),
        ) {
            ("draft", Some(actor), Some(created)) if !actor.is_empty() && actor == created => {
                "An independent reviewer must approve this offer."
            }
            ("draft", ..) if detail.can_review != Some(true) => {
                "Offer approval needs reviewer access in this workspace."
            }
            ("draft", ..) => "This offer is waiting for an independent review.",
            _ => "",
        };
        if note.is_empty() {
            return rsx! {};
        }
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = action.is_some_and(|act| offer_change_ok(act, reason, evidence));
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Change offer" }
            div { class: "rec-stages", role: "group", aria_label: "Offer change",
                for act in actions.clone() {
                    button {
                        key: "{act.wire()}",
                        class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                        aria_pressed: if Some(act) == action { "true" } else { "false" },
                        disabled: saving,
                        onclick: move |_| h.pick.call(act),
                        span { class: "rec-stage-label", "{offer_action_label(act)}" }
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-offer-change-reason", "Reason" }
                input {
                    id: "rec-offer-change-reason",
                    class: "rec-input",
                    r#type: "text",
                    placeholder: "Why is this offer changing?",
                    value: "{reason}",
                    disabled: saving,
                    oninput: move |event| h.reason.call(event.value()),
                }
            }
            if action == Some(OfferAction::Accept) {
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-evidence", "Candidate acceptance evidence" }
                    textarea {
                        id: "rec-offer-evidence",
                        class: "rec-input rec-area",
                        rows: "3",
                        placeholder: "How did the candidate accept?",
                        value: "{evidence}",
                        disabled: saving,
                        oninput: move |event| h.evidence.call(event.value()),
                    }
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else if let Some(act) = action {
                        "{offer_action_label(act)}"
                    } else {
                        "Change offer"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh application"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn requisition_change_view(
    req: &Requisition,
    action: Option<RequisitionAction>,
    reason: &str,
    saving: bool,
    saved: Option<&RequisitionReceipt>,
    error: Option<&RecruitError>,
    h: RequisitionChangeHandlers,
) -> Element {
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Requisition change saved" }
                p { class: "rec-muted", "{requisition_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh requisition"
                }
            }
        };
    }
    let actions = legal_requisition_actions(req);
    if actions.is_empty() {
        let note = match (req.state.as_str(), req.can_approve, req.can_cancel) {
            ("draft", Some(false), Some(true)) => {
                "An independent reviewer must approve or reject this requisition."
            }
            ("draft", None, None) => "Refresh the requisition before continuing.",
            _ => "",
        };
        if note.is_empty() {
            return rsx! {};
        }
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = action.is_some() && review_ok(reason);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Change requisition" }
            div { class: "rec-stages", role: "group", aria_label: "Requisition change",
                for act in actions.clone() {
                    button {
                        key: "{act.wire()}",
                        class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                        aria_pressed: if Some(act) == action { "true" } else { "false" },
                        disabled: saving,
                        onclick: move |_| h.pick.call(act),
                        span { class: "rec-stage-label", "{requisition_action_label(act)}" }
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-requisition-change-reason", "Reason" }
                input {
                    id: "rec-requisition-change-reason",
                    class: "rec-input",
                    r#type: "text",
                    placeholder: "Why is this requisition changing?",
                    value: "{reason}",
                    disabled: saving,
                    oninput: move |event| h.reason.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else if let Some(act) = action {
                        "{requisition_action_label(act)}"
                    } else {
                        "Change requisition"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh requisition"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn requisition_create_view(
    title: &str,
    openings: &str,
    starts: &str,
    description: &str,
    saving: bool,
    saved: Option<&RequisitionReceipt>,
    error: Option<&RecruitError>,
    h: RequisitionCreateHandlers,
) -> Element {
    if let Some(receipt) = saved {
        return rsx! {
            section { class: "rec-card", aria_label: "New requisition",
                div { class: "rec-done", role: "status",
                    p { class: "rec-done-title", "Requisition drafted" }
                    p { class: "rec-muted", "{requisition_status_label(&receipt.status)} · Version {receipt.version}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh requisitions"
                    }
                }
            }
        };
    }
    let ready_ok = requisition_draft_ok(title, openings, starts, description);
    rsx! {
        section { class: "rec-card", aria_label: "New requisition",
            h2 { class: "rec-h2", "New requisition" }
            p { class: "rec-muted", "Draft a hiring need. An independent reviewer approves it before applications open." }
            div { class: "rec-filters",
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-requisition-title", "Job title" }
                    input {
                        id: "rec-requisition-title",
                        class: "rec-input",
                        r#type: "text",
                        placeholder: "Service specialist",
                        value: "{title}",
                        disabled: saving,
                        oninput: move |event| h.title.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-requisition-openings", "Openings" }
                    input {
                        id: "rec-requisition-openings",
                        class: "rec-input",
                        r#type: "number",
                        min: "1",
                        max: "1000",
                        step: "1",
                        placeholder: "1",
                        value: "{openings}",
                        disabled: saving,
                        oninput: move |event| h.openings.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-requisition-starts", "Target start" }
                    input {
                        id: "rec-requisition-starts",
                        class: "rec-input",
                        r#type: "date",
                        value: "{starts}",
                        disabled: saving,
                        oninput: move |event| h.starts.call(event.value()),
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-requisition-description", "Description" }
                textarea {
                    id: "rec-requisition-description",
                    class: "rec-input rec-area",
                    rows: "3",
                    placeholder: "What will this role do?",
                    value: "{description}",
                    disabled: saving,
                    oninput: move |event| h.description.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else {
                        "Draft requisition"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh requisitions"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn candidate_create_view(
    workspace: Option<&Workspace>,
    legal_name: &str,
    email: &str,
    phone: &str,
    consent: &str,
    retention: &str,
    saving: bool,
    saved: Option<&CandidateReceipt>,
    error: Option<&RecruitError>,
    h: CandidateCreateHandlers,
) -> Element {
    if let Some(receipt) = saved {
        return rsx! {
            section { class: "rec-card", aria_label: "New candidate",
                div { class: "rec-done", role: "status",
                    p { class: "rec-done-title", "Candidate recorded" }
                    p { class: "rec-muted", "{privacy_status_label(&receipt.status)} · Version {receipt.version}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh candidates"
                    }
                }
            }
        };
    }
    let Some(workspace) = workspace else {
        return rsx! {};
    };
    if !can_create_candidate(workspace) {
        let note = if workspace.can_write == Some(false) {
            "View only — you do not have write access in this workspace, so a candidate cannot be recorded here."
        } else if workspace.can_write != Some(true) {
            "Refresh the workspace before recording a candidate."
        } else {
            "Recording a candidate needs the recruit.candidates new-work purchase in this workspace."
        };
        return rsx! {
            section { class: "rec-card", aria_label: "New candidate",
                h2 { class: "rec-h2", "Record candidate consent" }
                p { class: "rec-muted", "{note}" }
            }
        };
    }
    let ready_ok = candidate_draft_ok(legal_name, email, phone, consent, retention);
    rsx! {
        section { class: "rec-card", aria_label: "New candidate",
            h2 { class: "rec-h2", "Record candidate consent" }
            p { class: "rec-muted", "Store a candidate privately with recorded consent before any application uses their contact details." }
            div { class: "rec-filters",
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-candidate-name", "Legal name" }
                    input {
                        id: "rec-candidate-name",
                        class: "rec-input",
                        r#type: "text",
                        placeholder: "Jane Doe",
                        value: "{legal_name}",
                        disabled: saving,
                        oninput: move |event| h.name.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-candidate-email", "Email" }
                    input {
                        id: "rec-candidate-email",
                        class: "rec-input",
                        r#type: "email",
                        placeholder: "jane@example.test",
                        value: "{email}",
                        disabled: saving,
                        oninput: move |event| h.email.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-candidate-phone", "Phone (optional)" }
                    input {
                        id: "rec-candidate-phone",
                        class: "rec-input",
                        r#type: "tel",
                        placeholder: "081-234-5678",
                        value: "{phone}",
                        disabled: saving,
                        oninput: move |event| h.phone.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-candidate-retention", "Retain until" }
                    input {
                        id: "rec-candidate-retention",
                        class: "rec-input",
                        r#type: "date",
                        value: "{retention}",
                        disabled: saving,
                        oninput: move |event| h.retention.call(event.value()),
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-candidate-consent", "Consent evidence" }
                textarea {
                    id: "rec-candidate-consent",
                    class: "rec-input rec-area",
                    rows: "3",
                    placeholder: "How was consent recorded?",
                    value: "{consent}",
                    disabled: saving,
                    oninput: move |event| h.consent.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else {
                        "Create private candidate"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh candidates"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn application_create_view(
    workspace: Option<&Workspace>,
    requisition_id: &str,
    candidate_id: &str,
    owner_id: &str,
    saving: bool,
    saved: Option<&ApplicationReceipt>,
    error: Option<&RecruitError>,
    h: ApplicationCreateHandlers,
) -> Element {
    if let Some(receipt) = saved {
        return rsx! {
            section { class: "rec-card", aria_label: "New application",
                div { class: "rec-done", role: "status",
                    p { class: "rec-done-title", "Application created" }
                    p { class: "rec-muted", "{stage_label(&receipt.status)} · Version {receipt.version}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Open application"
                    }
                }
            }
        };
    }
    let Some(workspace) = workspace else {
        return rsx! {};
    };
    if !can_create_application(workspace) {
        let note = if workspace.can_write == Some(false) {
            "View only — you do not have write access in this workspace, so an application cannot be created here."
        } else if workspace.can_write != Some(true) {
            "Refresh the workspace before creating an application."
        } else {
            "Creating an application needs the recruit.applications new-work purchase in this workspace."
        };
        return rsx! {
            section { class: "rec-card", aria_label: "New application",
                h2 { class: "rec-h2", "Create application" }
                p { class: "rec-muted", "{note}" }
            }
        };
    }
    let requisitions = open_requisitions(workspace);
    let candidates = active_candidates(workspace);
    let ready_ok = application_create_ok(workspace, requisition_id, candidate_id, owner_id);
    rsx! {
        section { class: "rec-card", aria_label: "New application",
            h2 { class: "rec-h2", "Create application" }
            p { class: "rec-muted", "Assign a consenting candidate to an open requisition." }
            div { class: "rec-filters",
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-application-requisition", "Open requisition" }
                    select {
                        id: "rec-application-requisition",
                        class: "rec-input",
                        value: "{requisition_id}",
                        disabled: saving,
                        onchange: move |event| h.requisition.call(event.value()),
                        option { value: "", "Choose requisition" }
                        for req in requisitions.clone() {
                            option { key: "{req.id}", value: "{req.id}", "{req.title}" }
                        }
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-application-candidate", "Candidate" }
                    select {
                        id: "rec-application-candidate",
                        class: "rec-input",
                        value: "{candidate_id}",
                        disabled: saving,
                        onchange: move |event| h.candidate.call(event.value()),
                        option { value: "", "Choose candidate" }
                        for cand in candidates.clone() {
                            option { key: "{cand.id}", value: "{cand.id}", "{cand.name}" }
                        }
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-application-owner", "Owner" }
                    select {
                        id: "rec-application-owner",
                        class: "rec-input",
                        value: "{owner_id}",
                        disabled: saving,
                        onchange: move |event| h.owner.call(event.value()),
                        option { value: "", "Choose owner" }
                        for person in workspace.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
            }
            if requisitions.is_empty() {
                p { class: "rec-muted", "No open requisitions are available in this workspace." }
            }
            if candidates.is_empty() {
                p { class: "rec-muted", "No active candidates are available yet; record candidate consent first." }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else {
                        "Create application"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh pipeline"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "rec-empty",
            p { class: "rec-empty-title", "{title}" }
            p { class: "rec-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[derive(Clone)]
struct RecPort(Arc<dyn RecruitPort>);

impl PartialEq for RecPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) && self.0.scope_stamp() == other.0.scope_stamp()
    }
}

pub fn flight_stamp(port: &Arc<dyn RecruitPort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{ptr:x}\u{1f}{}", port.scope_stamp())
}

pub fn stamp_guard<T>(
    started: &str,
    now: &str,
    outcome: Result<T, RecruitError>,
) -> Result<T, RecruitError> {
    if started != now {
        Err(RecruitError::Unavailable(
            "This result belongs to a previous selection. Reload to continue.".into(),
        ))
    } else {
        outcome
    }
}

pub fn scope_key(holding_slug: &str, port: &Arc<dyn RecruitPort>) -> String {
    format!("{holding_slug}\u{1f}{}", flight_stamp(port))
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn DocumentSection(
    port: Arc<dyn RecruitPort>,
    kind: DocumentKind,
    target_id: String,
    expected_version: i64,
    editable: bool,
    visible: bool,
) -> Element {
    let scope = format!("{}\u{1f}{kind:?}\u{1f}{target_id}", scope_key("", &port));
    rsx! {
        DocumentSectionBodyView { key: "{scope}", port: RecPort(port), kind: kind, target_id: target_id, expected_version: expected_version, editable: editable, visible: visible }
    }
}

#[component]
fn DocumentSectionBodyView(
    port: RecPort,
    kind: DocumentKind,
    target_id: String,
    expected_version: i64,
    editable: bool,
    visible: bool,
) -> Element {
    document_section_body(port.0, kind, target_id, expected_version, editable, visible)
}

#[allow(non_snake_case)]
fn document_section_body(
    port: Arc<dyn RecruitPort>,
    kind: DocumentKind,
    target_id: String,
    expected_version: i64,
    editable: bool,
    visible: bool,
) -> Element {
    let is_candidate = kind == DocumentKind::Candidate;
    let title = if is_candidate {
        "Candidate documents"
    } else {
        "Offer documents"
    };
    let input_id = if is_candidate {
        "rec-candidate-documents-file"
    } else {
        "rec-offer-documents-file"
    };
    let mut purpose_pick = use_signal(|| "cv".to_owned());
    let purpose_now = if is_candidate {
        let picked = purpose_pick.read().clone();
        if CANDIDATE_DOCUMENT_LABELS
            .iter()
            .any(|(key, _)| *key == picked.as_str())
        {
            picked
        } else {
            "cv".to_owned()
        }
    } else {
        crate::port::OFFER_DOCUMENT_PURPOSE.to_owned()
    };
    let want_target = target_id.clone();
    let list_port = port.clone();
    let docs = use_resource(move || {
        let p = list_port.clone();
        let target = want_target.clone();
        async move {
            let stamp = flight_stamp(&p);
            let purpose = if is_candidate {
                let picked = purpose_pick.read().clone();
                if CANDIDATE_DOCUMENT_LABELS
                    .iter()
                    .any(|(key, _)| *key == picked.as_str())
                {
                    picked
                } else {
                    "cv".to_owned()
                }
            } else {
                crate::port::OFFER_DOCUMENT_PURPOSE.to_owned()
            };
            if !visible
                || target.trim().is_empty()
                || !(1..=MAX_DOCUMENT_VERSION).contains(&expected_version)
            {
                return Ok(None);
            }
            let outcome = if is_candidate {
                p.list_candidate_documents(target.trim(), &purpose, expected_version)
                    .await
            } else {
                p.list_offer_documents(target.trim(), expected_version)
                    .await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome.map(Some))
        }
    });
    let mut doc_picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut doc_add_draft = use_signal(|| None::<DocumentAddDraft>);
    let mut doc_bind_draft = use_signal(|| None::<DocumentBindDraft>);
    let available_port = port.clone();
    let doc_available = use_resource(move || {
        let p = available_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = if editable {
                p.document_upload_available().await
            } else {
                Ok(false)
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let doc_pick_read = use_resource(move || {
        let picked = doc_picked;
        async move {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type) if (1..=10_485_760u64).contains(&size) => {
                            match data.read_bytes().await {
                                Ok(bytes) => match UploadFile::new(name, media_type, bytes.to_vec())
                                {
                                    Some(file) => Ok(Some(file)),
                                    None => Err(
                                        "Select a PDF or image between 1 byte and 10 MB."
                                            .to_owned(),
                                    ),
                                },
                                Err(_) => Err("The selected file could not be read.".to_owned()),
                            }
                        }
                        _ => Err("Select a PDF or image between 1 byte and 10 MB.".to_owned()),
                    }
                }
                None => Ok(None),
            }
        }
    });
    let add_port = port.clone();
    let doc_add = use_resource(move || {
        let p = add_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = doc_add_draft.read().clone();
            let outcome = match current {
                Some(want) => {
                    let page = if is_candidate {
                        p.add_candidate_document(
                            &want.file,
                            &want.target_id,
                            &want.purpose,
                            want.expected_version,
                            &want.key,
                        )
                        .await
                    } else {
                        p.add_offer_document(
                            &want.file,
                            &want.target_id,
                            want.expected_version,
                            &want.key,
                        )
                        .await
                    };
                    page.map(Some)
                }
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let bind_port = port.clone();
    let doc_bind = use_resource(move || {
        let p = bind_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = doc_bind_draft.read().clone();
            let outcome = match current {
                Some(want) => {
                    let page = if is_candidate {
                        p.bind_candidate_documents(
                            &want.set_id,
                            &want.target_id,
                            &want.purpose,
                            want.expected_version,
                            &want.key,
                        )
                        .await
                    } else {
                        p.bind_offer_documents(
                            &want.set_id,
                            &want.target_id,
                            want.expected_version,
                            &want.key,
                        )
                        .await
                    };
                    page.map(Some)
                }
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let docs_pending = *docs.state().read() == UseResourceState::Pending;
    let got_docs = docs.read();
    let docs_page = hide_pending(
        docs_pending,
        match view((*got_docs).as_ref()) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        },
    );
    let docs_error = hide_pending(
        docs_pending,
        match view((*got_docs).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let docs_waiting = visible && (docs_pending || (*got_docs).is_none()) && docs_page.is_none();
    let retry_docs = Callback::new(move |_: ()| {
        let mut d = docs;
        d.restart();
    });
    let got_available = doc_available.read();
    let upload_ok = matches!(view((*got_available).as_ref()), View::Ready(true));
    let ready_file = match &*doc_pick_read.read() {
        Some(Ok(Some(file))) => Some(file.clone()),
        _ => None,
    };
    let pick_error = match &*doc_pick_read.read() {
        Some(Err(message)) => Some(message.clone()),
        _ => None,
    };
    let add_pending = *doc_add.state().read() == UseResourceState::Pending;
    let got_add = doc_add.read();
    let add_saved = hide_pending(
        add_pending,
        match view((*got_add).as_ref()) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        },
    );
    let add_error = hide_pending(
        add_pending,
        match view((*got_add).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let bind_pending = *doc_bind.state().read() == UseResourceState::Pending;
    let got_bind = doc_bind.read();
    let bind_saved = hide_pending(
        bind_pending,
        match view((*got_bind).as_ref()) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        },
    );
    let bind_error = hide_pending(
        bind_pending,
        match view((*got_bind).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let effective_page = bind_saved
        .clone()
        .or_else(|| add_saved.clone())
        .or_else(|| docs_page.clone());
    let write_error = bind_error.clone().or_else(|| add_error.clone());
    let held = document_held(
        doc_add_draft.read().is_some(),
        add_error.as_ref(),
        doc_bind_draft.read().is_some(),
        bind_error.as_ref(),
    );
    let busy = (doc_add_draft.read().is_some() && add_pending)
        || (doc_bind_draft.read().is_some() && bind_pending);
    let bindable_set = effective_page.as_ref().and_then(can_bind_document_set);
    let retry_add_error = add_error.clone();
    let retry_bind_error = bind_error.clone();
    let retry_write = Callback::new(move |_: ()| {
        if held_uncertain(doc_bind_draft.read().is_some(), retry_bind_error.as_ref()) {
            let mut r = doc_bind;
            r.restart();
            return;
        }
        if held_uncertain(doc_add_draft.read().is_some(), retry_add_error.as_ref()) {
            let mut r = doc_add;
            r.restart();
            return;
        }
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        let mut a = doc_add;
        a.restart();
        let mut b = doc_bind;
        b.restart();
        let mut d = docs;
        d.restart();
    });
    let refresh_docs = Callback::new(move |_: ()| {
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        doc_picked.set(None);
        let mut a = doc_add;
        a.restart();
        let mut b = doc_bind;
        b.restart();
        let mut p = doc_pick_read;
        p.restart();
        let mut d = docs;
        d.restart();
    });
    let submit_add = {
        let target_for_submit = target_id.clone();
        let purpose_for_submit = purpose_now.clone();
        let file_for_submit = ready_file.clone();
        let error_for_submit = add_error.clone();
        let bind_error_for_submit = bind_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(doc_add_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(doc_add_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            if held_uncertain(
                doc_bind_draft.read().is_some(),
                bind_error_for_submit.as_ref(),
            ) {
                return;
            }
            let Some(file) = file_for_submit.clone() else {
                return;
            };
            let Some(planned) = plan_document_add(
                &doc_add_draft.read().clone(),
                &target_for_submit,
                &purpose_for_submit,
                expected_version,
                &file,
            ) else {
                return;
            };
            doc_add_draft.set(Some(planned));
        })
    };
    let submit_bind = {
        let target_for_bind = target_id.clone();
        let purpose_for_bind = purpose_now.clone();
        let page_for_bind = effective_page.clone();
        let error_for_bind = bind_error.clone();
        let add_error_for_bind = add_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(doc_bind_draft.read().is_some(), error_for_bind.as_ref()) {
                return;
            }
            if conflict_blocked(error_for_bind.as_ref()) {
                return;
            }
            if held_without_error(doc_bind_draft.read().is_some(), error_for_bind.as_ref()) {
                return;
            }
            if held_uncertain(doc_add_draft.read().is_some(), add_error_for_bind.as_ref()) {
                return;
            }
            let Some(page) = page_for_bind.clone() else {
                return;
            };
            let Some(planned) = plan_document_bind(
                &doc_bind_draft.read().clone(),
                &page,
                &target_for_bind,
                &purpose_for_bind,
                expected_version,
            ) else {
                return;
            };
            doc_bind_draft.set(Some(planned));
        })
    };
    if !visible {
        return rsx! {};
    }
    let links: Vec<DocumentLink> = effective_page
        .as_ref()
        .map(|page| {
            page.items
                .iter()
                .flat_map(|set| set.links.iter().cloned())
                .collect()
        })
        .unwrap_or_default();
    let write_failed = matches!(write_error, Some(RecruitError::Conflict(_)));
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "{title}" }
            if is_candidate {
                div { class: "rec-stages", role: "group", aria_label: "Candidate document type",
                    for (key, label) in CANDIDATE_DOCUMENT_LABELS {
                        button {
                            key: "{key}",
                            class: if key == purpose_now.as_str() { "rec-stage rec-stage-active" } else { "rec-stage" },
                            aria_pressed: if key == purpose_now.as_str() { "true" } else { "false" },
                            disabled: busy || held,
                            onclick: move |_| purpose_pick.set(key.to_owned()),
                            span { class: "rec-stage-label", "{label}" }
                        }
                    }
                }
            }
            if is_candidate {
                p { class: "rec-muted", "{candidate_document_description(&purpose_now)}" }
                if !candidate_document_visibility(&purpose_now).is_empty() {
                    p { class: "rec-muted", "{candidate_document_visibility(&purpose_now)}" }
                }
            } else {
                p { class: "rec-muted", "{OFFER_DOCUMENT_DESCRIPTION}" }
            }
            if docs_waiting {
                p { class: "rec-muted", "Loading documents…" }
            }
            if let Some(error) = &docs_error {
                {fail_block(error, retry_docs)}
            }
            if effective_page.is_some() {
                if links.is_empty() {
                    p { class: "rec-muted", "No documents yet." }
                }
                div { class: "rec-rows",
                    for link in links.clone() {
                        div { key: "{link.id}", class: "rec-row rec-row-static",
                            span {
                                span { class: "rec-row-title", "{document_line(&link)}" }
                            }
                            span { class: "rec-row-amount",
                                if document_preview_ok(&link) {
                                    if let Some(href) = port.document_href(&link.id, true) {
                                        a {
                                            class: "rec-btn rec-btn-ghost",
                                            href: "{href}",
                                            target: "_blank",
                                            rel: "noopener noreferrer",
                                            aria_label: "Open sanitized preview of {link.filename}",
                                            "Preview"
                                        }
                                    }
                                }
                                if document_download_ok(&link) {
                                    if let Some(href) = port.document_href(&link.id, false) {
                                        a {
                                            class: "rec-btn rec-btn-ghost",
                                            href: "{href}",
                                            aria_label: "Download {link.filename}",
                                            "Download"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if editable {
                if !upload_ok {
                    p { class: "rec-muted", "Adding documents is not available in this workspace." }
                }
                if upload_ok {
                    div { class: "rec-filter",
                        label { class: "rec-label", r#for: "{input_id}", "Document (PDF or image, up to 10 MB)" }
                        input {
                            id: "{input_id}",
                            class: "rec-input",
                            r#type: "file",
                            accept: ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif",
                            disabled: busy || held,
                            onchange: move |event| {
                                if let Some(data) = event.files().into_iter().next() {
                                    doc_picked.set(Some(data));
                                    let mut r = doc_pick_read;
                                    r.restart();
                                }
                            },
                        }
                    }
                    if let Some(file) = &ready_file {
                        p { class: "rec-muted", "{file.name} · {file.bytes.len()} bytes" }
                    }
                    if let Some(message) = &pick_error {
                        p { class: "rec-error", role: "alert", "{message}" }
                    }
                    div { class: "rec-change-actions",
                        button {
                            class: "rec-btn",
                            disabled: busy || held || ready_file.is_none(),
                            onclick: move |_| submit_add.call(()),
                            if busy { "Adding…" } else { "Add document" }
                        }
                        if bindable_set.is_some() {
                            button {
                                class: "rec-btn rec-btn-ghost",
                                disabled: busy || held,
                                onclick: move |_| submit_bind.call(()),
                                "Bind documents"
                            }
                        }
                        if held {
                            button {
                                class: "rec-btn rec-btn-ghost",
                                disabled: busy,
                                onclick: move |_| retry_write.call(()),
                                "Retry submitted document action"
                            }
                        }
                    }
                }
                if (add_saved.is_some() || bind_saved.is_some()) && !held && !write_failed {
                    div { class: "rec-change-actions",
                        p { class: "rec-muted", role: "status", "Document saved." }
                        button {
                            class: "rec-btn rec-btn-ghost",
                            onclick: move |_| refresh_docs.call(()),
                            "Refresh documents"
                        }
                    }
                }
                if let Some(error) = &write_error {
                    if matches!(error, RecruitError::Conflict(_)) {
                        div { class: "rec-load-error",
                            p { class: "rec-error", role: "alert", "{error_line(error)}" }
                            button {
                                class: "rec-btn rec-btn-ghost",
                                onclick: move |_| refresh_docs.call(()),
                                "Refresh documents"
                            }
                        }
                    } else {
                        {fail_block(error, retry_write)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RecruitHome(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        RecruitHomeBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn RecruitHomeBodyView(port: RecPort, holding_slug: String) -> Element {
    recruit_home_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn recruit_home_body(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let requisitions = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.list_requisitions().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let second = port.clone();
    let applications = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.list_applications().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let third = port.clone();
    let workspace = use_resource(move || {
        let p = third.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.get_workspace().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let fourth = port.clone();
    let handoffs = use_resource(move || {
        let p = fourth.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.list_hire_handoffs().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut picked_candidate = use_signal(|| None::<String>);
    let mut picked_application = use_signal(|| None::<String>);
    let mut picked_handoff = use_signal(|| None::<String>);
    let fifth = port.clone();
    let application_record = use_resource(move || {
        let p = fifth.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = picked_application.read().clone();
            let outcome = match want {
                Some(id) => p.get_application_detail(&id).await,
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let got_reqs = requisitions.read();
    let (req_value, req_caption) = tile(view((*got_reqs).as_ref()), |page: &RequisitionPage| {
        page.items.len()
    });
    let requisitions_error = read_error((*got_reqs).as_ref());
    let got_apps = applications.read();
    let (app_value, app_caption) = tile(view((*got_apps).as_ref()), |page: &ApplicationPage| {
        page.items.len()
    });
    let got_workspace = workspace.read();
    let (cand_value, cand_caption) = tile(view((*got_workspace).as_ref()), |page: &Workspace| {
        page.candidates.len()
    });
    let candidates_now = match view((*got_workspace).as_ref()) {
        View::Ready(found) => found.candidates.clone(),
        _ => Vec::new(),
    };
    let workspace_error = entry_error((*got_workspace).as_ref());
    let applications_now: Vec<Application> = match view((*got_apps).as_ref()) {
        View::Ready(page) => page.items.clone(),
        _ => Vec::new(),
    };
    let applications_error = read_error((*got_apps).as_ref());
    let application_rows_now: Vec<Row> = match view((*got_apps).as_ref()) {
        View::Ready(page) => home_application_rows(page),
        _ => Vec::new(),
    };
    let got_handoffs = handoffs.read();
    let handoff_rows_now = match view((*got_handoffs).as_ref()) {
        View::Ready(rows) => rows.clone(),
        _ => Vec::new(),
    };
    let pending_handoffs: Vec<Row> = handoff_rows_now
        .iter()
        .filter(|row| !row.consumed)
        .map(hire_handoff_row)
        .collect();
    let handoffs_error = read_error((*got_handoffs).as_ref());
    let handoffs_denied = embedded_handoff_denied(handoffs_error.as_ref());
    let retry_requisitions = Callback::new(move |_: ()| {
        let mut r = requisitions;
        r.restart();
    });
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let retry_handoffs = Callback::new(move |_: ()| {
        let mut r = handoffs;
        r.restart();
    });
    let retry_applications = Callback::new(move |_: ()| {
        let mut r = applications;
        r.restart();
    });
    let want_candidate = picked_candidate.read().clone();
    let want_application = picked_application.read().clone();
    let want_handoff = picked_handoff.read().clone();
    let application_record_pending =
        *application_record.state().read() == UseResourceState::Pending;
    let got_application_record = application_record.read();
    let retry_application_record = Callback::new(move |_: ()| {
        let mut r = application_record;
        r.restart();
    });
    let picked_candidate_detail = candidates_now
        .iter()
        .find(|candidate| Some(&candidate.id) == want_candidate.as_ref())
        .cloned();
    let picked_application_detail = applications_now
        .iter()
        .find(|app| Some(&app.id) == want_application.as_ref())
        .cloned();
    if let Some(error) = &workspace_error {
        if entry_blocked(Some(error)) {
            return rsx! {
                div { class: "rec-root",
                    style { "{CSS}" }
                    {head("Recruit home", &holding_slug)}
                    section { class: "rec-card", aria_label: "Recruit workspace",
                        {fail_block(error, retry_workspace)}
                    }
                }
            };
        }
    }
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Recruit home", &holding_slug)}
            section { class: "rec-tiles", aria_label: "Recruit summary",
                div { class: "rec-tile",
                    span { class: "rec-tile-label", "Requisitions" }
                    span { class: "rec-tile-value", "{req_value}" }
                    span { class: "rec-tile-caption", "{req_caption}" }
                }
                div { class: "rec-tile",
                    span { class: "rec-tile-label", "Applications" }
                    span { class: "rec-tile-value", "{app_value}" }
                    span { class: "rec-tile-caption", "{app_caption}" }
                }
                div { class: "rec-tile",
                    span { class: "rec-tile-label", "Candidates" }
                    span { class: "rec-tile-value", "{cand_value}" }
                    span { class: "rec-tile-caption", "{cand_caption}" }
                }
            }
            if let Some(error) = &requisitions_error {
                section { class: "rec-card", aria_label: "Requisitions",
                    {fail_block(error, retry_requisitions)}
                }
            }
            section { class: "rec-card", aria_label: "Candidates",
                h2 { class: "rec-h2", "Candidates" }
                if (*got_workspace).is_none() {
                    p { class: "rec-muted", "Loading…" }
                }
                if let Some(error) = &workspace_error {
                    {fail_block(error, retry_workspace)}
                }
                if workspace_error.is_none() && candidates_now.is_empty() && (*got_workspace).is_some() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No candidates yet" }
                        p { class: "rec-muted", "Candidates appear here once they are recorded." }
                    }
                }
                div { class: "rec-rows",
                    for row in candidate_rows(&candidates_now) {
                        button {
                            key: "{row.id}",
                            class: if want_candidate.as_ref() == Some(&row.id) { "rec-row rec-row-active" } else { "rec-row" },
                            aria_pressed: if want_candidate.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked_candidate.set(Some(row.id.clone())),
                            span {
                                span { class: "rec-row-title", "{row.title}" }
                                span { class: "rec-row-sub", "{row.sub}" }
                            }
                            span { class: "rec-row-amount", "{row.amount}" }
                        }
                    }
                }
                if let Some(candidate) = &picked_candidate_detail {
                    { candidate_detail(candidate) }
                }
            }
            section { class: "rec-card", aria_label: "Applications",
                h2 { class: "rec-h2", "Applications" }
                if (*got_apps).is_none() {
                    p { class: "rec-muted", "Loading…" }
                }
                if let Some(error) = &applications_error {
                    {fail_block(error, retry_applications)}
                }
                if applications_error.is_none() && applications_now.is_empty() && (*got_apps).is_some() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No applications yet" }
                        p { class: "rec-muted", "Applications appear here once a candidate is assigned to a requisition." }
                    }
                }
                div { class: "rec-rows",
                    for row in application_rows_now.clone() {
                        button {
                            key: "{row.id}",
                            class: if want_application.as_ref() == Some(&row.id) { "rec-row rec-row-active" } else { "rec-row" },
                            aria_pressed: if want_application.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked_application.set(Some(row.id.clone())),
                            span {
                                span { class: "rec-row-title", "{row.title}" }
                                span { class: "rec-row-sub", "{row.sub}" }
                            }
                            span { class: "rec-row-amount", "{row.amount}" }
                        }
                    }
                }
                if let Some(app) = &picked_application_detail {
                    match application_view(
                        application_record_pending,
                        (*got_application_record).as_ref(),
                        want_application.as_deref(),
                    ) {
                        View::Ready(Some(detail)) => rsx! {
                            { application_detail_full(detail) }
                        },
                        View::Fail(error) => rsx! {
                            { home_application_detail(app) }
                            { fail_block(error, retry_application_record) }
                        },
                        _ => rsx! {
                            { home_application_detail(app) }
                        },
                    }
                }
            }
            section { class: "rec-card", aria_label: "Consume accepted offers",
                h2 { class: "rec-h2", "Consume accepted offers into HR onboarding" }
                if (*got_handoffs).is_none() {
                    p { class: "rec-muted", "Loading…" }
                }
                if handoffs_denied {
                    p { class: "rec-muted", "HR onboarding handoffs require People access. Your Talent workspace above is unaffected." }
                }
                if let Some(error) = &handoffs_error {
                    if !handoffs_denied {
                        {fail_block(error, retry_handoffs)}
                    }
                }
                if handoffs_error.is_none() && pending_handoffs.is_empty() && (*got_handoffs).is_some() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No accepted offers waiting" }
                        p { class: "rec-muted", "Accepted offers appear here once their handoff is recorded." }
                    }
                }
                div { class: "rec-rows",
                    for row in pending_handoffs.clone() {
                        button {
                            key: "{row.id}",
                            class: if want_handoff.as_ref() == Some(&row.id) { "rec-row rec-row-active" } else { "rec-row" },
                            aria_pressed: if want_handoff.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked_handoff.set(Some(row.id.clone())),
                            span {
                                span { class: "rec-row-title", "{row.title}" }
                                span { class: "rec-row-sub", "{row.sub}" }
                            }
                            span { class: "rec-row-amount", "{row.amount}" }
                        }
                    }
                }
                if let Some(id) = &want_handoff {
                    if !handoffs_denied {
                        { HireWorkspaceActions(port.clone(), id.clone()) }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionList(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        RequisitionListBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn RequisitionListBodyView(port: RecPort, holding_slug: String) -> Element {
    requisition_list_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn requisition_list_body(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.list_requisitions().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = picked.read().clone();
            let outcome = match want {
                Some(id) => p.get_requisition(&id).await,
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (requisition_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let mut req_change_action = use_signal(|| None::<RequisitionAction>);
    let mut req_change_reason = use_signal(String::new);
    let mut req_change_draft = use_signal(|| None::<RequisitionChangeDraft>);
    let req_change_port = port.clone();
    let req_change = use_resource(move || {
        let p = req_change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = req_change_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_requisition(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut req_title = use_signal(String::new);
    let mut req_openings = use_signal(String::new);
    let mut req_starts = use_signal(String::new);
    let mut req_description = use_signal(String::new);
    let mut req_draft = use_signal(|| None::<RequisitionCreateDraft>);
    let create_port = port.clone();
    let create = use_resource(move || {
        let p = create_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = req_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .create_requisition(
                        &want.title,
                        want.openings,
                        &want.starts,
                        &want.description,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let req_title_now = req_title.read().clone();
    let req_openings_now = req_openings.read().clone();
    let req_starts_now = req_starts.read().clone();
    let req_description_now = req_description.read().clone();
    let req_draft_now = req_draft.read().clone();
    let create_pending = *create.state().read() == UseResourceState::Pending;
    let got_create = create.read();
    let create_saved = hide_pending(
        create_pending,
        match view((*got_create).as_ref()) {
            View::Ready(Some(receipt)) => req_draft_now
                .as_ref()
                .filter(|draft| receipt.id == format!("talent-req-{}", draft.key))
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let create_error = hide_pending(
        create_pending,
        match view((*got_create).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let create_saving = held_locked(
        req_draft_now.is_some(),
        create_pending,
        create_error.as_ref(),
    );
    let retry_create = Callback::new(move |_: ()| {
        let mut r = create;
        r.restart();
    });
    let saved_id_now = create_saved.as_ref().map(|receipt| receipt.id.clone());
    let refresh_create = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut c = create;
        c.restart();
        req_draft.set(None);
        req_title.set(String::new());
        req_openings.set(String::new());
        req_starts.set(String::new());
        req_description.set(String::new());
        if let Some(id) = &saved_id_now {
            picked.set(Some(id.clone()));
        }
    });
    let create_error_for_submit = create_error.clone();
    let submit_create = Callback::new(move |_: ()| {
        if held_uncertain(req_draft.read().is_some(), create_error_for_submit.as_ref()) {
            return;
        }
        if conflict_blocked(create_error_for_submit.as_ref()) {
            return;
        }
        if held_without_error(req_draft.read().is_some(), create_error_for_submit.as_ref()) {
            return;
        }
        let title = req_title.read().trim().to_owned();
        let openings_text = req_openings.read().clone();
        let Some(openings) = openings_of(&openings_text) else {
            return;
        };
        let starts = req_starts.read().trim().to_owned();
        let description = req_description.read().trim().to_owned();
        if !requisition_draft_ok(&title, &openings_text, &starts, &description) {
            return;
        }
        let key = match req_draft.read().clone() {
            Some(current)
                if current.title == title
                    && current.openings == openings
                    && current.starts == starts
                    && current.description == description =>
            {
                current.key.clone()
            }
            _ => match requisition_create_key() {
                Some(key) => key,
                None => return,
            },
        };
        req_draft.set(Some(RequisitionCreateDraft {
            title,
            openings,
            starts,
            description,
            key,
        }));
    });
    let create_handlers = RequisitionCreateHandlers {
        title: Callback::new(move |value: String| req_title.set(value)),
        openings: Callback::new(move |value: String| req_openings.set(value)),
        starts: Callback::new(move |value: String| req_starts.set(value)),
        description: Callback::new(move |value: String| req_description.set(value)),
        submit: submit_create,
        retry: retry_create,
        refresh: refresh_create,
    };
    let req_now =
        match requisition_view(record_pending, (*got_record).as_ref(), want.as_deref()) {
            View::Ready(Some(req)) => Some(req.clone()),
            _ => None,
        };
    let req_change_draft_now = req_change_draft.read().clone();
    let req_change_pending = *req_change.state().read() == UseResourceState::Pending;
    let got_req_change = req_change.read();
    let req_change_saved = hide_pending(
        req_change_pending,
        match view((*got_req_change).as_ref()) {
            View::Ready(Some(receipt)) => req_change_draft_now
                .as_ref()
                .filter(|draft| receipt.id == draft.id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let req_change_error = hide_pending(
        req_change_pending,
        match view((*got_req_change).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let req_change_saving = held_locked(
        req_change_draft_now.is_some(),
        req_change_pending,
        req_change_error.as_ref(),
    );
    let req_legal_now = req_now
        .as_ref()
        .map(legal_requisition_actions)
        .unwrap_or_default();
    let req_action_now = req_change_action
        .read()
        .clone()
        .filter(|act| req_legal_now.contains(act))
        .or_else(|| req_legal_now.first().copied());
    let req_reason_now = req_change_reason.read().clone();
    let retry_req_change = Callback::new(move |_: ()| {
        let mut r = req_change;
        r.restart();
    });
    let refresh_req_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        let mut c = req_change;
        c.restart();
        req_change_draft.set(None);
        req_change_action.set(None);
        req_change_reason.set(String::new());
    });
    let submit_req_change = {
        let req_for_submit = req_now.clone();
        let action_for_submit = req_action_now;
        let error_for_submit = req_change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                req_change_draft.read().is_some(),
                error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(req_change_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            let (Some(req), Some(act)) = (&req_for_submit, action_for_submit) else {
                return;
            };
            if !legal_requisition_actions(req).contains(&act) {
                return;
            }
            let reason = req_change_reason.read().trim().to_owned();
            if !review_ok(&reason) {
                return;
            }
            let key = match req_change_draft.read().clone() {
                Some(current)
                    if current.id == req.id
                        && current.action == act
                        && current.expected_version == req.version
                        && current.reason == reason =>
                {
                    current.key.clone()
                }
                _ => match requisition_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            req_change_draft.set(Some(RequisitionChangeDraft {
                id: req.id.clone(),
                action: act,
                expected_version: req.version,
                reason,
                key,
            }));
        })
    };
    let req_change_handlers = RequisitionChangeHandlers {
        pick: Callback::new(move |act: RequisitionAction| req_change_action.set(Some(act))),
        reason: Callback::new(move |value: String| req_change_reason.set(value)),
        submit: submit_req_change,
        retry: retry_req_change,
        refresh: refresh_req_change,
    };
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Requisitions", &holding_slug)}
            {requisition_create_view(&req_title_now, &req_openings_now, &req_starts_now, &req_description_now, create_saving, create_saved.as_ref(), create_error.as_ref(), create_handlers)}
            section { class: "rec-card", aria_label: "Requisitions",
                h2 { class: "rec-h2", "Requisitions" }
                if waiting {
                    p { class: "rec-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No requisitions yet" }
                        p { class: "rec-muted", "New requisitions will appear here as soon as they arrive." }
                    }
                }
                div { class: "rec-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "rec-row rec-row-active" } else { "rec-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "rec-row-title", "{row.title}" }
                                span { class: "rec-row-sub", "{row.sub}" }
                            }
                            span { class: "rec-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "rec-card", aria_label: "Requisition record",
                    h2 { class: "rec-h2", "Requisition {id}" }
                    match requisition_view(record_pending, (*got_record).as_ref(), want.as_deref()) {
                        View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(req)) => rsx! {
                            { requisition_detail(req) }
                            { requisition_change_view(req, req_action_now, &req_reason_now, req_change_saving, req_change_saved.as_ref(), req_change_error.as_ref(), req_change_handlers) }
                        },
                        View::Ready(None) => not_found("Requisition not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionRecord(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        RequisitionRecordBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn RequisitionRecordBodyView(port: RecPort, holding_slug: String, id: String) -> Element {
    requisition_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn requisition_record_body(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let mut want_pick = use_signal(|| id.clone());
    if want_pick.read().as_str() != id.as_str() {
        want_pick.set(id.clone());
    }
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_requisition_detail(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let want_now = want_pick.read().clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let mut change_action = use_signal(|| None::<RequisitionAction>);
    let mut change_reason = use_signal(String::new);
    let mut change_draft = use_signal(|| None::<RequisitionChangeDraft>);
    let change_port = port.clone();
    let change = use_resource(move || {
        let p = change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = change_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_requisition(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let req_now = match requisition_detail_view(
        record_pending,
        (*got).as_ref(),
        Some(want_now.as_str()),
    ) {
        View::Ready(Some(detail)) => Some(detail.requisition.clone()),
        _ => None,
    };
    let change_draft_now = change_draft.read().clone();
    let change_pending = *change.state().read() == UseResourceState::Pending;
    let got_change = change.read();
    let change_saved = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Ready(Some(receipt)) => change_draft_now
                .as_ref()
                .filter(|draft| receipt.id == draft.id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let change_error = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let change_saving = held_locked(
        change_draft_now.is_some(),
        change_pending,
        change_error.as_ref(),
    );
    let legal_now = req_now
        .as_ref()
        .map(legal_requisition_actions)
        .unwrap_or_default();
    let action_now = change_action
        .read()
        .clone()
        .filter(|act| legal_now.contains(act))
        .or_else(|| legal_now.first().copied());
    let reason_now = change_reason.read().clone();
    let retry_change = Callback::new(move |_: ()| {
        let mut r = change;
        r.restart();
    });
    let refresh_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut c = change;
        c.restart();
        change_draft.set(None);
        change_action.set(None);
        change_reason.set(String::new());
    });
    let submit_change = {
        let req_for_submit = req_now.clone();
        let action_for_submit = action_now;
        let error_for_submit = change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(change_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(change_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            let (Some(req), Some(act)) = (&req_for_submit, action_for_submit) else {
                return;
            };
            if !legal_requisition_actions(req).contains(&act) {
                return;
            }
            let reason = change_reason.read().trim().to_owned();
            if !review_ok(&reason) {
                return;
            }
            let key = match change_draft.read().clone() {
                Some(current)
                    if current.id == req.id
                        && current.action == act
                        && current.expected_version == req.version
                        && current.reason == reason =>
                {
                    current.key.clone()
                }
                _ => match requisition_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            change_draft.set(Some(RequisitionChangeDraft {
                id: req.id.clone(),
                action: act,
                expected_version: req.version,
                reason,
                key,
            }));
        })
    };
    let change_handlers = RequisitionChangeHandlers {
        pick: Callback::new(move |act: RequisitionAction| change_action.set(Some(act))),
        reason: Callback::new(move |value: String| change_reason.set(value)),
        submit: submit_change,
        retry: retry_change,
        refresh: refresh_change,
    };
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Requisition", &holding_slug)}
            section { class: "rec-card", aria_label: "Requisition record",
                match requisition_detail_view(
                    record_pending,
                    (*got).as_ref(),
                    Some(want_now.as_str()),
                ) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        { requisition_detail(&detail.requisition) }
                        { requisition_history_view(detail) }
                        { requisition_change_view(&detail.requisition, action_now, &reason_now, change_saving, change_saved.as_ref(), change_error.as_ref(), change_handlers) }
                    },
                    View::Ready(None) => not_found("Requisition not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionRecordSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if requisition_record_section_ok(&section) {
        rsx! {
            { RequisitionRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Requisition", &holding_slug)}
                section { class: "rec-card", aria_label: "Requisition record",
                    {not_found("Requisition not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionRecordPane(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    rsx! {
        { RequisitionRecord(port, holding_slug, id) }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionRecordPaneSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if requisition_record_section_ok(&section) {
        rsx! {
            { RequisitionRecordPane(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Requisition", &holding_slug)}
                section { class: "rec-card", aria_label: "Requisition record",
                    {not_found("Requisition not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePipeline(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        CandidatePipelineBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn CandidatePipelineBodyView(port: RecPort, holding_slug: String) -> Element {
    candidate_pipeline_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn candidate_pipeline_body(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.list_applications().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut stage_pick = use_signal(|| None::<String>);
    let mut job_pick = use_signal(String::new);
    let mut query = use_signal(String::new);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = picked.read().clone();
            let outcome = match want {
                Some(id) => p.get_application_detail(&id).await,
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let doc_port = port.clone();
    let doc_context = use_resource(move || {
        let p = doc_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = match picked.read().clone() {
                Some(id) => p.get_application_document_context(&id).await,
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut action_pick = use_signal(|| None::<ApplicationAction>);
    let mut owner_pick = use_signal(String::new);
    let mut reason_pick = use_signal(String::new);
    let mut starts_pick = use_signal(String::new);
    let mut ends_pick = use_signal(String::new);
    let mut draft = use_signal(|| None::<ChangeDraft>);
    let mut recommendation_pick = use_signal(|| Recommendation::Hire);
    let mut score_pick = use_signal(String::new);
    let mut evidence_pick = use_signal(String::new);
    let mut review_pick = use_signal(|| None::<ProposalAction>);
    let mut review_reason_pick = use_signal(String::new);
    let mut prop_draft = use_signal(|| None::<ProposalCreateDraft>);
    let mut review_draft = use_signal(|| None::<ProposalReviewDraft>);
    let mut offer_currency = use_signal(String::new);
    let mut offer_amount = use_signal(String::new);
    let mut offer_start = use_signal(String::new);
    let mut offer_expires = use_signal(String::new);
    let mut offer_terms = use_signal(String::new);
    let mut offer_pick = use_signal(|| None::<OfferAction>);
    let mut offer_reason = use_signal(String::new);
    let mut offer_evidence = use_signal(String::new);
    let mut offer_draft = use_signal(|| None::<OfferCreateDraft>);
    let mut offer_change_draft = use_signal(|| None::<OfferChangeDraft>);
    let change_port = port.clone();
    let change = use_resource(move || {
        let p = change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_application(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        want.owner_id.as_deref(),
                        want.schedule,
                        &want.current_status,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let prop_port = port.clone();
    let prop_create = use_resource(move || {
        let p = prop_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = prop_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .create_proposal(
                        &want.application_id,
                        want.application_version,
                        want.recommendation,
                        want.score_bps,
                        &want.evidence,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let review_port = port.clone();
    let prop_review = use_resource(move || {
        let p = review_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = review_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_proposal(
                        &want.proposal_id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let offer_port = port.clone();
    let offer_create = use_resource(move || {
        let p = offer_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = offer_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .create_offer(
                        &want.application_id,
                        want.application_version,
                        &want.currency,
                        &want.base_amount,
                        &want.start_date,
                        &want.expires_on,
                        &want.terms,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let offer_change_port = port.clone();
    let offer_change = use_resource(move || {
        let p = offer_change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = offer_change_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_offer(
                        &want.offer_id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        want.acceptance_evidence.as_deref(),
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut cand_name = use_signal(String::new);
    let mut cand_email = use_signal(String::new);
    let mut cand_phone = use_signal(String::new);
    let mut cand_consent = use_signal(String::new);
    let mut cand_retention = use_signal(String::new);
    let mut cand_draft = use_signal(|| None::<CandidateCreateDraft>);
    let mut app_req_pick = use_signal(String::new);
    let mut app_cand_pick = use_signal(String::new);
    let mut app_owner_pick = use_signal(String::new);
    let mut app_draft = use_signal(|| None::<ApplicationCreateDraft>);
    let workspace_port = port.clone();
    let workspace = use_resource(move || {
        let p = workspace_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.get_workspace().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let cand_port = port.clone();
    let cand_create = use_resource(move || {
        let p = cand_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = cand_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .create_candidate(
                        &want.legal_name,
                        &want.email,
                        want.phone.as_deref(),
                        &want.consent_evidence,
                        &want.retention_until,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let app_create_port = port.clone();
    let app_create = use_resource(move || {
        let p = app_create_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = app_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .create_application(
                        &want.requisition_id,
                        want.requisition_version,
                        &want.candidate_id,
                        &want.owner_id,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let got = list.read();
    let waiting = (*got).is_none();
    let (page, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (page.clone(), None),
        View::Fail(error) => (ApplicationPage { items: Vec::new() }, Some(error.clone())),
        View::Wait => (ApplicationPage { items: Vec::new() }, None),
    };
    let total = page.items.len();
    let counts = stage_counts(&page);
    let jobs = pipeline_jobs(&page);
    let stage_text = stage_pick.read().clone();
    let job_text = job_pick.read().clone();
    let query_text = query.read().clone();
    let filtered_refs =
        filter_applications(&page, stage_text.as_deref(), Some(&job_text), &query_text);
    let filtered_active =
        stage_text.is_some() || !job_text.is_empty() || !query_text.trim().is_empty();
    let mut groups: Vec<(String, Vec<Application>)> = Vec::new();
    for app in &filtered_refs {
        match groups.iter_mut().find(|(stage, _)| stage == &app.state) {
            Some((_, rows)) => rows.push((*app).clone()),
            None => groups.push((app.state.clone(), vec![(*app).clone()])),
        }
    }
    let want = picked.read().clone();
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let doc_pending = *doc_context.state().read() == UseResourceState::Pending;
    let got_record = record.read();
    let detail_now =
        match application_view(record_pending, (*got_record).as_ref(), want.as_deref()) {
            View::Ready(Some(detail)) => Some(detail.clone()),
            _ => None,
        };
    let got_doc_context = doc_context.read();
    let document_context =
        application_doc_context(record_pending, doc_pending, (*got_doc_context).as_ref());
    let document_context_error =
        application_doc_context_error(record_pending, doc_pending, (*got_doc_context).as_ref());
    let retry_doc = Callback::new(move |_: ()| {
        let mut r = doc_context;
        r.restart();
    });
    let change_pending = *change.state().read() == UseResourceState::Pending;
    let got_change = change.read();
    let saved = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Ready(Some(receipt)) => detail_now
                .as_ref()
                .filter(|detail| detail.application.id == receipt.id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let change_error = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let saving = held_locked(draft.read().is_some(), change_pending, change_error.as_ref());
    let actions_now = detail_now
        .as_ref()
        .map(legal_actions_for)
        .unwrap_or_default();
    let action_now = action_pick
        .read()
        .clone()
        .filter(|act| actions_now.contains(act))
        .or_else(|| actions_now.first().copied());
    let reason_now = reason_pick.read().clone();
    let owner_now = owner_pick.read().clone();
    let starts_now = starts_pick.read().clone();
    let ends_now = ends_pick.read().clone();
    let recommendation_now = recommendation_pick.read().clone();
    let score_now = score_pick.read().clone();
    let evidence_now = evidence_pick.read().clone();
    let review_reason_now = review_reason_pick.read().clone();
    let prop_draft_now = prop_draft.read().clone();
    let review_draft_now = review_draft.read().clone();
    let proposal_pending = *prop_create.state().read() == UseResourceState::Pending;
    let got_proposal = prop_create.read();
    let proposal_saved = hide_pending(
        proposal_pending,
        match view((*got_proposal).as_ref()) {
            View::Ready(Some(receipt)) => prop_draft_now
                .as_ref()
                .filter(|draft| receipt.id == format!("talent-proposal-{}", draft.key))
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let proposal_error = hide_pending(
        proposal_pending,
        match view((*got_proposal).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let proposal_saving =
        held_locked(prop_draft_now.is_some(), proposal_pending, proposal_error.as_ref());
    let review_pending = *prop_review.state().read() == UseResourceState::Pending;
    let got_review = prop_review.read();
    let review_saved = hide_pending(
        review_pending,
        match view((*got_review).as_ref()) {
            View::Ready(Some(receipt)) => review_draft_now
                .as_ref()
                .filter(|draft| receipt.id == draft.proposal_id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let review_error = hide_pending(
        review_pending,
        match view((*got_review).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let review_saving =
        held_locked(review_draft_now.is_some(), review_pending, review_error.as_ref());
    let review_action_now = detail_now
        .as_ref()
        .is_some_and(can_review_proposal)
        .then(|| review_pick.read().clone().unwrap_or(ProposalAction::Accept));
    let offer_currency_now = offer_currency.read().clone();
    let offer_amount_now = offer_amount.read().clone();
    let offer_start_now = offer_start.read().clone();
    let offer_expires_now = offer_expires.read().clone();
    let offer_terms_now = offer_terms.read().clone();
    let offer_reason_now = offer_reason.read().clone();
    let offer_evidence_now = offer_evidence.read().clone();
    let offer_draft_now = offer_draft.read().clone();
    let offer_change_draft_now = offer_change_draft.read().clone();
    let offer_pending = *offer_create.state().read() == UseResourceState::Pending;
    let got_offer = offer_create.read();
    let offer_saved = hide_pending(
        offer_pending,
        match view((*got_offer).as_ref()) {
            View::Ready(Some(receipt)) => {
                offer_saved_for(detail_now.as_ref(), offer_draft_now.as_ref(), receipt)
            }
            _ => None,
        },
    );
    let offer_error = hide_pending(
        offer_pending,
        match view((*got_offer).as_ref()) {
            View::Fail(error) => {
                offer_error_for(detail_now.as_ref(), offer_draft_now.as_ref(), error)
            }
            _ => None,
        },
    );
    let offer_saving = held_locked(offer_draft_now.is_some(), offer_pending, offer_error.as_ref());
    let offer_change_pending = *offer_change.state().read() == UseResourceState::Pending;
    let got_offer_change = offer_change.read();
    let offer_change_saved = hide_pending(
        offer_change_pending,
        match view((*got_offer_change).as_ref()) {
            View::Ready(Some(receipt)) => offer_change_saved_for(
                detail_now.as_ref(),
                offer_change_draft_now.as_ref(),
                receipt,
            ),
            _ => None,
        },
    );
    let offer_change_error = hide_pending(
        offer_change_pending,
        match view((*got_offer_change).as_ref()) {
            View::Fail(error) => offer_change_error_for(
                detail_now.as_ref(),
                offer_change_draft_now.as_ref(),
                error,
            ),
            _ => None,
        },
    );
    let offer_change_saving = held_locked(
        offer_change_draft_now.is_some(),
        offer_change_pending,
        offer_change_error.as_ref(),
    );
    let offer_legal_now = detail_now
        .as_ref()
        .map(legal_offer_actions)
        .unwrap_or_default();
    let offer_action_now = offer_pick
        .read()
        .clone()
        .filter(|act| offer_legal_now.contains(act))
        .or_else(|| offer_legal_now.first().copied());
    let retry_proposal = Callback::new(move |_: ()| {
        let mut r = prop_create;
        r.restart();
    });
    let retry_review = Callback::new(move |_: ()| {
        let mut r = prop_review;
        r.restart();
    });
    let refresh_proposal = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        prop_draft.set(None);
        review_draft.set(None);
        recommendation_pick.set(Recommendation::Hire);
        score_pick.set(String::new());
        evidence_pick.set(String::new());
        review_pick.set(None);
        review_reason_pick.set(String::new());
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let refresh_review = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        prop_draft.set(None);
        review_draft.set(None);
        recommendation_pick.set(Recommendation::Hire);
        score_pick.set(String::new());
        evidence_pick.set(String::new());
        review_pick.set(None);
        review_reason_pick.set(String::new());
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let submit_proposal = {
        let detail_for_submit = detail_now.clone();
        let proposal_error_for_submit = proposal_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                prop_draft.read().is_some(),
                proposal_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(proposal_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(prop_draft.read().is_some(), proposal_error_for_submit.as_ref()) {
                return;
            }
            let Some(detail) = &detail_for_submit else {
                return;
            };
            if !can_submit_proposal(detail) {
                return;
            }
            let Some(score_bps) = score_of(&score_pick.read()) else {
                return;
            };
            let evidence = evidence_pick.read().trim().to_owned();
            if !proposal_ok(&score_pick.read(), &evidence) {
                return;
            }
            let key = match prop_draft.read().clone() {
                Some(current)
                    if current.application_id == detail.application.id
                        && current.application_version == detail.version.unwrap_or(0)
                        && current.recommendation == recommendation_now
                        && current.score_bps == score_bps
                        && current.evidence == evidence =>
                {
                    current.key.clone()
                }
                _ => match proposal_create_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            prop_draft.set(Some(ProposalCreateDraft {
                application_id: detail.application.id.clone(),
                application_version: detail.version.unwrap_or(0),
                recommendation: recommendation_now,
                score_bps,
                evidence,
                key,
            }));
        })
    };
    let submit_review = {
        let detail_for_submit = detail_now.clone();
        let review_error_for_submit = review_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                review_draft.read().is_some(),
                review_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(review_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(review_draft.read().is_some(), review_error_for_submit.as_ref()) {
                return;
            }
            let (Some(detail), Some(act)) = (&detail_for_submit, review_action_now) else {
                return;
            };
            if !can_review_proposal(detail) {
                return;
            }
            if !review_purchase_ok(detail, act) {
                return;
            }
            let reason = review_reason_pick.read().trim().to_owned();
            if !review_ok(&reason) {
                return;
            }
            let Some(proposal) = &detail.proposal else {
                return;
            };
            let key = match review_draft.read().clone() {
                Some(current)
                    if current.proposal_id == proposal.id
                        && current.action == act
                        && current.expected_version == proposal.version
                        && current.reason == reason =>
                {
                    current.key.clone()
                }
                _ => match proposal_review_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            review_draft.set(Some(ProposalReviewDraft {
                proposal_id: proposal.id.clone(),
                action: act,
                expected_version: proposal.version,
                reason,
                key,
            }));
        })
    };
    let proposal_handlers = ProposalHandlers {
        recommendation: Callback::new(move |value: Recommendation| recommendation_pick.set(value)),
        score: Callback::new(move |value: String| score_pick.set(value)),
        evidence: Callback::new(move |value: String| evidence_pick.set(value)),
        submit: submit_proposal,
        retry: retry_proposal,
        refresh: refresh_proposal,
    };
    let review_handlers = ReviewHandlers {
        pick: Callback::new(move |act: ProposalAction| review_pick.set(Some(act))),
        reason: Callback::new(move |value: String| review_reason_pick.set(value)),
        submit: submit_review,
        retry: retry_review,
        refresh: refresh_review,
    };
    let retry_offer = Callback::new(move |_: ()| {
        let mut r = offer_create;
        r.restart();
    });
    let retry_offer_change = Callback::new(move |_: ()| {
        let mut r = offer_change;
        r.restart();
    });
    let refresh_offer = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let refresh_offer_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let submit_offer = {
        let detail_for_submit = detail_now.clone();
        let offer_error_for_submit = offer_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                offer_draft.read().is_some(),
                offer_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(offer_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(offer_draft.read().is_some(), offer_error_for_submit.as_ref()) {
                return;
            }
            let Some(detail) = &detail_for_submit else {
                return;
            };
            if !can_draft_offer(detail) {
                return;
            }
            let currency = offer_currency.read().trim().to_owned();
            let amount = offer_amount.read().trim().to_owned();
            let start = offer_start.read().trim().to_owned();
            let expires = offer_expires.read().trim().to_owned();
            let terms = offer_terms.read().trim().to_owned();
            if !offer_draft_ok(&currency, &amount, &start, &expires, &terms) {
                return;
            }
            let key = match offer_draft.read().clone() {
                Some(current)
                    if current.application_id == detail.application.id
                        && current.application_version == detail.version.unwrap_or(0)
                        && current.currency == currency.to_ascii_uppercase()
                        && current.base_amount == amount
                        && current.start_date == start
                        && current.expires_on == expires
                        && current.terms == terms =>
                {
                    current.key.clone()
                }
                _ => match offer_create_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            offer_draft.set(Some(OfferCreateDraft {
                application_id: detail.application.id.clone(),
                application_version: detail.version.unwrap_or(0),
                currency: currency.to_ascii_uppercase(),
                base_amount: amount,
                start_date: start,
                expires_on: expires,
                terms,
                key,
            }));
        })
    };
    let submit_offer_change = {
        let detail_for_submit = detail_now.clone();
        let offer_change_error_for_submit = offer_change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                offer_change_draft.read().is_some(),
                offer_change_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(offer_change_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(offer_change_draft.read().is_some(), offer_change_error_for_submit.as_ref()) {
                return;
            }
            let (Some(detail), Some(act)) = (&detail_for_submit, offer_action_now) else {
                return;
            };
            if !legal_offer_actions(detail).contains(&act) {
                return;
            }
            let Some(offer) = &detail.offer else {
                return;
            };
            let reason = offer_reason.read().trim().to_owned();
            let evidence = offer_evidence.read().trim().to_owned();
            if !offer_change_ok(act, &reason, &evidence) {
                return;
            }
            let key = match offer_change_draft.read().clone() {
                Some(current)
                    if current.offer_id == offer.id
                        && current.action == act
                        && current.expected_version == offer.version
                        && current.reason == reason
                        && current.acceptance_evidence.as_deref()
                            == (act == OfferAction::Accept).then_some(evidence.as_str()) =>
                {
                    current.key.clone()
                }
                _ => match offer_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            offer_change_draft.set(Some(OfferChangeDraft {
                offer_id: offer.id.clone(),
                action: act,
                expected_version: offer.version,
                reason,
                acceptance_evidence: if act == OfferAction::Accept {
                    Some(evidence)
                } else {
                    None
                },
                key,
            }));
        })
    };
    let offer_handlers = OfferHandlers {
        currency: Callback::new(move |value: String| offer_currency.set(value)),
        amount: Callback::new(move |value: String| offer_amount.set(value)),
        start: Callback::new(move |value: String| offer_start.set(value)),
        expires: Callback::new(move |value: String| offer_expires.set(value)),
        terms: Callback::new(move |value: String| offer_terms.set(value)),
        submit: submit_offer,
        retry: retry_offer,
        refresh: refresh_offer,
    };
    let offer_change_handlers = OfferChangeHandlers {
        pick: Callback::new(move |act: OfferAction| offer_pick.set(Some(act))),
        reason: Callback::new(move |value: String| offer_reason.set(value)),
        evidence: Callback::new(move |value: String| offer_evidence.set(value)),
        submit: submit_offer_change,
        retry: retry_offer_change,
        refresh: refresh_offer_change,
    };
    let retry_change = Callback::new(move |_: ()| {
        let mut r = change;
        r.restart();
    });
    let refresh_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        draft.set(None);
        action_pick.set(None);
        owner_pick.set(String::new());
        reason_pick.set(String::new());
        starts_pick.set(String::new());
        ends_pick.set(String::new());
        prop_draft.set(None);
        review_draft.set(None);
        recommendation_pick.set(Recommendation::Hire);
        score_pick.set(String::new());
        evidence_pick.set(String::new());
        review_pick.set(None);
        review_reason_pick.set(String::new());
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let submit_change = {
        let detail_for_submit = detail_now.clone();
        let change_error_for_submit = change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(draft.read().is_some(), change_error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(change_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(draft.read().is_some(), change_error_for_submit.as_ref()) {
                return;
            }
            let (Some(detail), Some(act)) = (&detail_for_submit, action_now) else {
                return;
            };
            let reason = reason_pick.read().trim().to_owned();
            let owner = owner_pick.read().trim().to_owned();
            let starts = starts_pick.read().trim().to_owned();
            let ends = ends_pick.read().trim().to_owned();
            let schedule = schedule_of(&starts, &ends);
            if !change_submit_ok(detail, act, &reason, &owner, &starts, &ends) {
                return;
            }
            let owner_id = if act == ApplicationAction::Reassign {
                Some(owner.clone())
            } else {
                None
            };
            let key = match draft.read().clone() {
                Some(current)
                    if current.id == detail.application.id
                        && current.action == act
                        && current.expected_version == detail.version.unwrap_or(0)
                        && current.reason == reason
                        && current.owner_id == owner_id
                        && current.schedule == schedule
                        && current.current_status == detail.application.state =>
                {
                    current.key.clone()
                }
                _ => match application_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            draft.set(Some(ChangeDraft {
                id: detail.application.id.clone(),
                action: act,
                expected_version: detail.version.unwrap_or(0),
                reason,
                owner_id,
                schedule,
                current_status: detail.application.state.clone(),
                key,
            }));
        })
    };
    let change_handlers = ChangeHandlers {
        pick: Callback::new(move |act: ApplicationAction| action_pick.set(Some(act))),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        reason: Callback::new(move |value: String| reason_pick.set(value)),
        starts: Callback::new(move |value: String| starts_pick.set(value)),
        ends: Callback::new(move |value: String| ends_pick.set(value)),
        submit: submit_change,
        retry: retry_change,
        refresh: refresh_change,
    };
    let got_workspace = workspace.read();
    let workspace_now = match view((*got_workspace).as_ref()) {
        View::Ready(workspace) => Some(workspace.clone()),
        _ => None,
    };
    let workspace_error = match view((*got_workspace).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cand_draft_now = cand_draft.read().clone();
    let cand_pending = *cand_create.state().read() == UseResourceState::Pending;
    let got_cand_create = cand_create.read();
    let cand_saved = hide_pending(
        cand_pending,
        match view((*got_cand_create).as_ref()) {
            View::Ready(Some(receipt)) => cand_draft_now
                .as_ref()
                .filter(|draft| receipt.id == format!("talent-candidate-{}", draft.key))
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let cand_error = hide_pending(
        cand_pending,
        match view((*got_cand_create).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let cand_saving = held_locked(cand_draft_now.is_some(), cand_pending, cand_error.as_ref());
    let cand_name_now = cand_name.read().clone();
    let cand_email_now = cand_email.read().clone();
    let cand_phone_now = cand_phone.read().clone();
    let cand_consent_now = cand_consent.read().clone();
    let cand_retention_now = cand_retention.read().clone();
    let app_draft_now = app_draft.read().clone();
    let app_pending = *app_create.state().read() == UseResourceState::Pending;
    let got_app_create = app_create.read();
    let app_saved = hide_pending(
        app_pending,
        match view((*got_app_create).as_ref()) {
            View::Ready(Some(receipt)) => app_draft_now
                .as_ref()
                .filter(|draft| receipt.id == format!("talent-application-{}", draft.key))
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let app_error = hide_pending(
        app_pending,
        match view((*got_app_create).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let app_saving = held_locked(app_draft_now.is_some(), app_pending, app_error.as_ref());
    let app_req_now = workspace_now.as_ref().map(|workspace| {
        let pick = app_req_pick.read().clone();
        open_requisitions(workspace)
            .iter()
            .find(|req| req.id == pick)
            .map(|req| req.id.clone())
            .or_else(|| {
                open_requisitions(workspace)
                    .first()
                    .map(|req| req.id.clone())
            })
            .unwrap_or_default()
    });
    let app_cand_now = workspace_now.as_ref().map(|workspace| {
        let pick = app_cand_pick.read().clone();
        active_candidates(workspace)
            .iter()
            .find(|cand| cand.id == pick)
            .map(|cand| cand.id.clone())
            .or_else(|| {
                active_candidates(workspace)
                    .first()
                    .map(|cand| cand.id.clone())
            })
            .unwrap_or_default()
    });
    let app_owner_now = workspace_now.as_ref().map(|workspace| {
        let pick = app_owner_pick.read().clone();
        workspace
            .people
            .iter()
            .find(|person| person.id == pick)
            .map(|person| person.id.clone())
            .or_else(|| workspace.people.first().map(|person| person.id.clone()))
            .unwrap_or_default()
    });
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let retry_cand_create = Callback::new(move |_: ()| {
        let mut r = cand_create;
        r.restart();
    });
    let refresh_cand_create = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
        let mut c = cand_create;
        c.restart();
        cand_draft.set(None);
        cand_name.set(String::new());
        cand_email.set(String::new());
        cand_phone.set(String::new());
        cand_consent.set(String::new());
        cand_retention.set(String::new());
    });
    let submit_cand_create = {
        let workspace_for_submit = workspace_now.clone();
        let cand_error_for_submit = cand_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                cand_draft.read().is_some(),
                cand_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(cand_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(cand_draft.read().is_some(), cand_error_for_submit.as_ref()) {
                return;
            }
            let Some(workspace) = &workspace_for_submit else {
                return;
            };
            if !can_create_candidate(workspace) {
                return;
            }
            let legal_name = cand_name.read().trim().to_owned();
            let email = cand_email.read().trim().to_owned();
            let phone_text = cand_phone.read().trim().to_owned();
            let phone = if phone_text.is_empty() {
                None
            } else {
                Some(phone_text)
            };
            let consent = cand_consent.read().trim().to_owned();
            let retention = cand_retention.read().trim().to_owned();
            if !candidate_draft_ok(
                &legal_name,
                &email,
                phone.as_deref().unwrap_or(""),
                &consent,
                &retention,
            ) {
                return;
            }
            let key = match cand_draft.read().clone() {
                Some(current)
                    if current.legal_name == legal_name
                        && current.email == email
                        && current.phone == phone
                        && current.consent_evidence == consent
                        && current.retention_until == retention =>
                {
                    current.key.clone()
                }
                _ => match candidate_create_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            cand_draft.set(Some(CandidateCreateDraft {
                legal_name,
                email,
                phone,
                consent_evidence: consent,
                retention_until: retention,
                key,
            }));
        })
    };
    let cand_create_handlers = CandidateCreateHandlers {
        name: Callback::new(move |value: String| cand_name.set(value)),
        email: Callback::new(move |value: String| cand_email.set(value)),
        phone: Callback::new(move |value: String| cand_phone.set(value)),
        consent: Callback::new(move |value: String| cand_consent.set(value)),
        retention: Callback::new(move |value: String| cand_retention.set(value)),
        submit: submit_cand_create,
        retry: retry_cand_create,
        refresh: refresh_cand_create,
    };
    let retry_app_create = Callback::new(move |_: ()| {
        let mut r = app_create;
        r.restart();
    });
    let app_saved_id_now = app_saved.as_ref().map(|receipt| receipt.id.clone());
    let refresh_app_create = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
        let mut l = list;
        l.restart();
        let mut c = app_create;
        c.restart();
        app_draft.set(None);
        app_req_pick.set(String::new());
        app_cand_pick.set(String::new());
        app_owner_pick.set(String::new());
        if let Some(id) = &app_saved_id_now {
            offer_draft.set(None);
            offer_change_draft.set(None);
            offer_currency.set(String::new());
            offer_amount.set(String::new());
            offer_start.set(String::new());
            offer_expires.set(String::new());
            offer_terms.set(String::new());
            offer_pick.set(None);
            offer_reason.set(String::new());
            offer_evidence.set(String::new());
            picked.set(Some(id.clone()));
        }
    });
    let submit_app_create = {
        let workspace_for_submit = workspace_now.clone();
        let req_for_submit = app_req_now.clone().unwrap_or_default();
        let cand_for_submit = app_cand_now.clone().unwrap_or_default();
        let owner_for_submit = app_owner_now.clone().unwrap_or_default();
        let app_error_for_submit = app_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                app_draft.read().is_some(),
                app_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(app_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(app_draft.read().is_some(), app_error_for_submit.as_ref()) {
                return;
            }
            let Some(workspace) = &workspace_for_submit else {
                return;
            };
            if !can_create_application(workspace) {
                return;
            }
            let requisition_id = req_for_submit.clone();
            let candidate_id = cand_for_submit.clone();
            let owner_id = owner_for_submit.clone();
            if !application_create_ok(workspace, &requisition_id, &candidate_id, &owner_id) {
                return;
            }
            let requisitions = open_requisitions(workspace);
            let Some(requisition) = requisitions
                .iter()
                .find(|req| req.id == requisition_id)
            else {
                return;
            };
            let requisition_version = requisition.version;
            let key = match app_draft.read().clone() {
                Some(current)
                    if current.requisition_id == requisition_id
                        && current.requisition_version == requisition_version
                        && current.candidate_id == candidate_id
                        && current.owner_id == owner_id =>
                {
                    current.key.clone()
                }
                _ => match application_create_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            app_draft.set(Some(ApplicationCreateDraft {
                requisition_id,
                requisition_version,
                candidate_id,
                owner_id,
                key,
            }));
        })
    };
    let app_create_handlers = ApplicationCreateHandlers {
        requisition: Callback::new(move |value: String| app_req_pick.set(value)),
        candidate: Callback::new(move |value: String| app_cand_pick.set(value)),
        owner: Callback::new(move |value: String| app_owner_pick.set(value)),
        submit: submit_app_create,
        retry: retry_app_create,
        refresh: refresh_app_create,
    };
    let clear_filters = Callback::new(move |_: ()| {
        stage_pick.set(None);
        job_pick.set(String::new());
        query.set(String::new());
    });
    let clear_pick = Callback::new(move |_: ()| {
        picked.set(None);
        draft.set(None);
        action_pick.set(None);
        owner_pick.set(String::new());
        reason_pick.set(String::new());
        starts_pick.set(String::new());
        ends_pick.set(String::new());
        prop_draft.set(None);
        review_draft.set(None);
        recommendation_pick.set(Recommendation::Hire);
        score_pick.set(String::new());
        evidence_pick.set(String::new());
        review_pick.set(None);
        review_reason_pick.set(String::new());
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Candidate pipeline", &holding_slug)}
            if let Some(error) = &workspace_error {
                section { class: "rec-card", aria_label: "Recruit workspace",
                    {fail_block(error, retry_workspace)}
                }
            }
            {candidate_create_view(workspace_now.as_ref(), &cand_name_now, &cand_email_now, &cand_phone_now, &cand_consent_now, &cand_retention_now, cand_saving, cand_saved.as_ref(), cand_error.as_ref(), cand_create_handlers)}
            {application_create_view(workspace_now.as_ref(), app_req_now.as_deref().unwrap_or(""), app_cand_now.as_deref().unwrap_or(""), app_owner_now.as_deref().unwrap_or(""), app_saving, app_saved.as_ref(), app_error.as_ref(), app_create_handlers)}
            section { class: "rec-card", aria_label: "Candidate pipeline",
                h2 { class: "rec-h2", "Candidate pipeline" }
                if waiting {
                    p { class: "rec-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No applications yet" }
                        p { class: "rec-muted", "New applications will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "rec-stages", role: "group", aria_label: "Filter by stage",
                        button {
                            class: if stage_text.is_none() { "rec-stage rec-stage-active" } else { "rec-stage" },
                            aria_pressed: if stage_text.is_none() { "true" } else { "false" },
                            onclick: move |_| stage_pick.set(None),
                            span { class: "rec-stage-label", "All stages" }
                            span { class: "rec-stage-count", "{total}" }
                        }
                        for (stage, count) in counts.clone() {
                            button {
                                key: "stage-{stage}",
                                class: if stage_text.as_ref() == Some(&stage) { "rec-stage rec-stage-active" } else { "rec-stage" },
                                aria_pressed: if stage_text.as_ref() == Some(&stage) { "true" } else { "false" },
                                onclick: move |_| stage_pick.set(Some(stage.clone())),
                                span { class: "rec-stage-label", "{stage_label(&stage)}" }
                                span { class: "rec-stage-count", "{count}" }
                            }
                        }
                    }
                    div { class: "rec-filters", role: "search",
                        div { class: "rec-filter",
                            label { class: "rec-label", r#for: "rec-pipeline-search", "Search candidates" }
                            input {
                                id: "rec-pipeline-search",
                                class: "rec-input",
                                r#type: "search",
                                placeholder: "Candidate or job title",
                                value: "{query_text}",
                                oninput: move |event| query.set(event.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                    }
                                },
                            }
                        }
                        if jobs.len() > 1 {
                            div { class: "rec-filter",
                                label { class: "rec-label", r#for: "rec-pipeline-job", "Job" }
                                select {
                                    id: "rec-pipeline-job",
                                    class: "rec-input",
                                    value: "{job_text}",
                                    onchange: move |event| job_pick.set(event.value()),
                                    option { value: "", "All jobs" }
                                    for job in jobs.clone() {
                                        option { key: "job-{job}", value: "{job}", "{job}" }
                                    }
                                }
                            }
                        }
                        if filtered_active {
                            button {
                                class: "rec-btn rec-btn-ghost rec-filter-clear",
                                onclick: move |_| clear_filters.call(()),
                                "Clear filters"
                            }
                        }
                    }
                    p { class: "rec-muted rec-count", aria_live: "polite", "{filtered_refs.len()} of {total} applications" }
                }
                if !waiting && list_error.is_none() && total > 0 && filtered_refs.is_empty() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No candidates match" }
                        p { class: "rec-muted", "Try a different stage, job or search, or clear the filters." }
                        button {
                            class: "rec-btn rec-btn-ghost",
                            onclick: move |_| clear_filters.call(()),
                            "Clear filters"
                        }
                    }
                }
                if !waiting && list_error.is_none() && !groups.is_empty() {
                    div { class: "rec-board",
                        for (stage, rows) in groups.clone() {
                            section { class: "rec-column", aria_label: "{stage_label(&stage)}",
                                h3 { class: "rec-h3", "{stage_label(&stage)} · {rows.len()}" }
                                div { class: "rec-rows",
                                    for row in rows.clone() {
                                        button {
                                            key: "{row.id}",
                                            class: if want.as_ref() == Some(&row.id) { "rec-row rec-row-active" } else { "rec-row" },
                                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                            onclick: move |_| {
                                                draft.set(None);
                                                action_pick.set(None);
                                                owner_pick.set(String::new());
                                                reason_pick.set(String::new());
                                                starts_pick.set(String::new());
                                                ends_pick.set(String::new());
                                                prop_draft.set(None);
                                                review_draft.set(None);
                                                recommendation_pick.set(Recommendation::Hire);
                                                score_pick.set(String::new());
                                                evidence_pick.set(String::new());
                                                review_pick.set(None);
                                                review_reason_pick.set(String::new());
                                                offer_draft.set(None);
                                                offer_change_draft.set(None);
                                                offer_currency.set(String::new());
                                                offer_amount.set(String::new());
                                                offer_start.set(String::new());
                                                offer_expires.set(String::new());
                                                offer_terms.set(String::new());
                                                offer_pick.set(None);
                                                offer_reason.set(String::new());
                                                offer_evidence.set(String::new());
                                                picked.set(Some(row.id.clone()))
                                            },
                                            span {
                                                span { class: "rec-row-title", "{row.candidate}" }
                                                span { class: "rec-row-sub", "{row.title}" }
                                            }
                                            span { class: "rec-row-amount", "{stage_label(&row.state)}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "rec-card", aria_label: "Application record",
                    div { class: "rec-detail-head",
                        h2 { class: "rec-h2",
                            if let Some(detail) = &detail_now {
                                "Application · {detail.application.candidate}"
                            } else {
                                "Application {id}"
                            }
                        }
                        button {
                            class: "rec-btn rec-btn-ghost",
                            onclick: move |_| clear_pick.call(()),
                            "Close"
                        }
                    }
                    match application_view(record_pending, (*got_record).as_ref(), want.as_deref()) {
                        View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            if let Some(ctx) = &document_context {
                                if let Some(note) = hire_delivery_notice(ctx, detail) {
                                    p { class: "rec-muted", role: "status", "{note}" }
                                }
                            }
                            if let Some(error) = &document_context_error {
                                {fail_block(error, retry_doc)}
                            }
                            {application_detail_full(detail)}
                            {application_change_view(detail, action_now, &reason_now, &owner_now, &starts_now, &ends_now, saving, saved.as_ref(), change_error.as_ref(), change_handlers)}
                        {proposal_view(detail, recommendation_now, &score_now, &evidence_now, proposal_saving, proposal_saved.as_ref(), proposal_error.as_ref(), proposal_handlers)}
                        {review_view(detail, review_action_now, &review_reason_now, review_saving, review_saved.as_ref(), review_error.as_ref(), review_handlers)}
                        {offer_view(detail, &offer_currency_now, &offer_amount_now, &offer_start_now, &offer_expires_now, &offer_terms_now, offer_saving, offer_saved.as_ref(), offer_error.as_ref(), offer_handlers)}
                        {offer_change_view(detail, offer_action_now, &offer_reason_now, &offer_evidence_now, offer_change_saving, offer_change_saved.as_ref(), offer_change_error.as_ref(), offer_change_handlers)}
                        if let Some(ctx) = &document_context {
                            if can_read_candidate_documents(ctx) {
                                div { key: "rec-docs-candidate-{ctx.candidate_id.as_deref().unwrap_or(\"\")}-{ctx.candidate_version.unwrap_or(0)}-{can_manage_candidate_documents(ctx)}",
                                    { DocumentSection(port.clone(), DocumentKind::Candidate, ctx.candidate_id.clone().unwrap_or_default(), ctx.candidate_version.unwrap_or(0), can_manage_candidate_documents(ctx), true) }
                                }
                            }
                            if can_read_offer_documents(ctx, detail) {
                                if let Some(offer) = &detail.offer {
                                    div { key: "rec-docs-offer-{offer.id}-{offer.version}-{can_manage_offer_documents(ctx, detail)}",
                                        { DocumentSection(port.clone(), DocumentKind::Offer, offer.id.clone(), offer.version, can_manage_offer_documents(ctx, detail), true) }
                                    }
                                }
                            }
                        }
                        },
                        View::Ready(None) => not_found("Application not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ApplicationList(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    rsx! {
        { CandidatePipeline(port, holding_slug) }
    }
}

#[allow(non_snake_case)]
pub fn ApplicationRecord(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        ApplicationRecordBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn ApplicationRecordBodyView(port: RecPort, holding_slug: String, id: String) -> Element {
    application_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn application_record_body(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let mut want_pick = use_signal(|| id.clone());
    if want_pick.read().as_str() != id.as_str() {
        want_pick.set(id.clone());
    }
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_application_detail(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let doc_port = port.clone();
    let doc_context = use_resource(move || {
        let p = doc_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_application_document_context(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut action_pick = use_signal(|| None::<ApplicationAction>);
    let mut owner_pick = use_signal(String::new);
    let mut reason_pick = use_signal(String::new);
    let mut starts_pick = use_signal(String::new);
    let mut ends_pick = use_signal(String::new);
    let mut draft = use_signal(|| None::<ChangeDraft>);
    let mut recommendation_pick = use_signal(|| Recommendation::Hire);
    let mut score_pick = use_signal(String::new);
    let mut evidence_pick = use_signal(String::new);
    let mut review_pick = use_signal(|| None::<ProposalAction>);
    let mut review_reason_pick = use_signal(String::new);
    let mut prop_draft = use_signal(|| None::<ProposalCreateDraft>);
    let mut review_draft = use_signal(|| None::<ProposalReviewDraft>);
    let mut offer_currency = use_signal(String::new);
    let mut offer_amount = use_signal(String::new);
    let mut offer_start = use_signal(String::new);
    let mut offer_expires = use_signal(String::new);
    let mut offer_terms = use_signal(String::new);
    let mut offer_pick = use_signal(|| None::<OfferAction>);
    let mut offer_reason = use_signal(String::new);
    let mut offer_evidence = use_signal(String::new);
    let mut offer_draft = use_signal(|| None::<OfferCreateDraft>);
    let mut offer_change_draft = use_signal(|| None::<OfferChangeDraft>);
    let change_port = port.clone();
    let change = use_resource(move || {
        let p = change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_application(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        want.owner_id.as_deref(),
                        want.schedule,
                        &want.current_status,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let prop_port = port.clone();
    let prop_create = use_resource(move || {
        let p = prop_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = prop_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .create_proposal(
                        &want.application_id,
                        want.application_version,
                        want.recommendation,
                        want.score_bps,
                        &want.evidence,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let review_port = port.clone();
    let prop_review = use_resource(move || {
        let p = review_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = review_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_proposal(
                        &want.proposal_id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let offer_port = port.clone();
    let offer_create = use_resource(move || {
        let p = offer_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = offer_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .create_offer(
                        &want.application_id,
                        want.application_version,
                        &want.currency,
                        &want.base_amount,
                        &want.start_date,
                        &want.expires_on,
                        &want.terms,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let offer_change_port = port.clone();
    let offer_change = use_resource(move || {
        let p = offer_change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = offer_change_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_offer(
                        &want.offer_id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        want.acceptance_evidence.as_deref(),
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let doc_pending = *doc_context.state().read() == UseResourceState::Pending;
    let want_now = want_pick.read().clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let detail_now =
        match application_view(record_pending, (*got).as_ref(), Some(want_now.as_str())) {
            View::Ready(Some(detail)) => Some(detail.clone()),
            _ => None,
        };
    let got_doc_context = doc_context.read();
    let document_context =
        application_doc_context(record_pending, doc_pending, (*got_doc_context).as_ref());
    let document_context_error =
        application_doc_context_error(record_pending, doc_pending, (*got_doc_context).as_ref());
    let retry_doc = Callback::new(move |_: ()| {
        let mut r = doc_context;
        r.restart();
    });
    let change_pending = *change.state().read() == UseResourceState::Pending;
    let got_change = change.read();
    let saved = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Ready(Some(receipt)) => detail_now
                .as_ref()
                .filter(|detail| detail.application.id == receipt.id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let change_error = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let saving = held_locked(draft.read().is_some(), change_pending, change_error.as_ref());
    let actions_now = detail_now
        .as_ref()
        .map(legal_actions_for)
        .unwrap_or_default();
    let action_now = action_pick
        .read()
        .clone()
        .filter(|act| actions_now.contains(act))
        .or_else(|| actions_now.first().copied());
    let reason_now = reason_pick.read().clone();
    let owner_now = owner_pick.read().clone();
    let starts_now = starts_pick.read().clone();
    let ends_now = ends_pick.read().clone();
    let recommendation_now = recommendation_pick.read().clone();
    let score_now = score_pick.read().clone();
    let evidence_now = evidence_pick.read().clone();
    let review_reason_now = review_reason_pick.read().clone();
    let prop_draft_now = prop_draft.read().clone();
    let review_draft_now = review_draft.read().clone();
    let proposal_pending = *prop_create.state().read() == UseResourceState::Pending;
    let got_proposal = prop_create.read();
    let proposal_saved = hide_pending(
        proposal_pending,
        match view((*got_proposal).as_ref()) {
            View::Ready(Some(receipt)) => prop_draft_now
                .as_ref()
                .filter(|draft| receipt.id == format!("talent-proposal-{}", draft.key))
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let proposal_error = hide_pending(
        proposal_pending,
        match view((*got_proposal).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let proposal_saving =
        held_locked(prop_draft_now.is_some(), proposal_pending, proposal_error.as_ref());
    let review_pending = *prop_review.state().read() == UseResourceState::Pending;
    let got_review = prop_review.read();
    let review_saved = hide_pending(
        review_pending,
        match view((*got_review).as_ref()) {
            View::Ready(Some(receipt)) => review_draft_now
                .as_ref()
                .filter(|draft| receipt.id == draft.proposal_id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let review_error = hide_pending(
        review_pending,
        match view((*got_review).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let review_saving =
        held_locked(review_draft_now.is_some(), review_pending, review_error.as_ref());
    let review_action_now = detail_now
        .as_ref()
        .is_some_and(can_review_proposal)
        .then(|| review_pick.read().clone().unwrap_or(ProposalAction::Accept));
    let offer_currency_now = offer_currency.read().clone();
    let offer_amount_now = offer_amount.read().clone();
    let offer_start_now = offer_start.read().clone();
    let offer_expires_now = offer_expires.read().clone();
    let offer_terms_now = offer_terms.read().clone();
    let offer_reason_now = offer_reason.read().clone();
    let offer_evidence_now = offer_evidence.read().clone();
    let offer_draft_now = offer_draft.read().clone();
    let offer_change_draft_now = offer_change_draft.read().clone();
    let offer_pending = *offer_create.state().read() == UseResourceState::Pending;
    let got_offer = offer_create.read();
    let offer_saved = hide_pending(
        offer_pending,
        match view((*got_offer).as_ref()) {
            View::Ready(Some(receipt)) => {
                offer_saved_for(detail_now.as_ref(), offer_draft_now.as_ref(), receipt)
            }
            _ => None,
        },
    );
    let offer_error = hide_pending(
        offer_pending,
        match view((*got_offer).as_ref()) {
            View::Fail(error) => {
                offer_error_for(detail_now.as_ref(), offer_draft_now.as_ref(), error)
            }
            _ => None,
        },
    );
    let offer_saving = held_locked(offer_draft_now.is_some(), offer_pending, offer_error.as_ref());
    let offer_change_pending = *offer_change.state().read() == UseResourceState::Pending;
    let got_offer_change = offer_change.read();
    let offer_change_saved = hide_pending(
        offer_change_pending,
        match view((*got_offer_change).as_ref()) {
            View::Ready(Some(receipt)) => offer_change_saved_for(
                detail_now.as_ref(),
                offer_change_draft_now.as_ref(),
                receipt,
            ),
            _ => None,
        },
    );
    let offer_change_error = hide_pending(
        offer_change_pending,
        match view((*got_offer_change).as_ref()) {
            View::Fail(error) => offer_change_error_for(
                detail_now.as_ref(),
                offer_change_draft_now.as_ref(),
                error,
            ),
            _ => None,
        },
    );
    let offer_change_saving = held_locked(
        offer_change_draft_now.is_some(),
        offer_change_pending,
        offer_change_error.as_ref(),
    );
    let offer_legal_now = detail_now
        .as_ref()
        .map(legal_offer_actions)
        .unwrap_or_default();
    let offer_action_now = offer_pick
        .read()
        .clone()
        .filter(|act| offer_legal_now.contains(act))
        .or_else(|| offer_legal_now.first().copied());
    let retry_proposal = Callback::new(move |_: ()| {
        let mut r = prop_create;
        r.restart();
    });
    let retry_review = Callback::new(move |_: ()| {
        let mut r = prop_review;
        r.restart();
    });
    let refresh_proposal = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        prop_draft.set(None);
        review_draft.set(None);
        recommendation_pick.set(Recommendation::Hire);
        score_pick.set(String::new());
        evidence_pick.set(String::new());
        review_pick.set(None);
        review_reason_pick.set(String::new());
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let refresh_review = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        prop_draft.set(None);
        review_draft.set(None);
        recommendation_pick.set(Recommendation::Hire);
        score_pick.set(String::new());
        evidence_pick.set(String::new());
        review_pick.set(None);
        review_reason_pick.set(String::new());
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let submit_proposal = {
        let detail_for_submit = detail_now.clone();
        let proposal_error_for_submit = proposal_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                prop_draft.read().is_some(),
                proposal_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(proposal_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(prop_draft.read().is_some(), proposal_error_for_submit.as_ref()) {
                return;
            }
            let Some(detail) = &detail_for_submit else {
                return;
            };
            if !can_submit_proposal(detail) {
                return;
            }
            let Some(score_bps) = score_of(&score_pick.read()) else {
                return;
            };
            let evidence = evidence_pick.read().trim().to_owned();
            if !proposal_ok(&score_pick.read(), &evidence) {
                return;
            }
            let key = match prop_draft.read().clone() {
                Some(current)
                    if current.application_id == detail.application.id
                        && current.application_version == detail.version.unwrap_or(0)
                        && current.recommendation == recommendation_now
                        && current.score_bps == score_bps
                        && current.evidence == evidence =>
                {
                    current.key.clone()
                }
                _ => match proposal_create_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            prop_draft.set(Some(ProposalCreateDraft {
                application_id: detail.application.id.clone(),
                application_version: detail.version.unwrap_or(0),
                recommendation: recommendation_now,
                score_bps,
                evidence,
                key,
            }));
        })
    };
    let submit_review = {
        let detail_for_submit = detail_now.clone();
        let review_error_for_submit = review_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                review_draft.read().is_some(),
                review_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(review_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(review_draft.read().is_some(), review_error_for_submit.as_ref()) {
                return;
            }
            let (Some(detail), Some(act)) = (&detail_for_submit, review_action_now) else {
                return;
            };
            if !can_review_proposal(detail) {
                return;
            }
            if !review_purchase_ok(detail, act) {
                return;
            }
            let reason = review_reason_pick.read().trim().to_owned();
            if !review_ok(&reason) {
                return;
            }
            let Some(proposal) = &detail.proposal else {
                return;
            };
            let key = match review_draft.read().clone() {
                Some(current)
                    if current.proposal_id == proposal.id
                        && current.action == act
                        && current.expected_version == proposal.version
                        && current.reason == reason =>
                {
                    current.key.clone()
                }
                _ => match proposal_review_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            review_draft.set(Some(ProposalReviewDraft {
                proposal_id: proposal.id.clone(),
                action: act,
                expected_version: proposal.version,
                reason,
                key,
            }));
        })
    };
    let proposal_handlers = ProposalHandlers {
        recommendation: Callback::new(move |value: Recommendation| recommendation_pick.set(value)),
        score: Callback::new(move |value: String| score_pick.set(value)),
        evidence: Callback::new(move |value: String| evidence_pick.set(value)),
        submit: submit_proposal,
        retry: retry_proposal,
        refresh: refresh_proposal,
    };
    let review_handlers = ReviewHandlers {
        pick: Callback::new(move |act: ProposalAction| review_pick.set(Some(act))),
        reason: Callback::new(move |value: String| review_reason_pick.set(value)),
        submit: submit_review,
        retry: retry_review,
        refresh: refresh_review,
    };
    let retry_offer = Callback::new(move |_: ()| {
        let mut r = offer_create;
        r.restart();
    });
    let retry_offer_change = Callback::new(move |_: ()| {
        let mut r = offer_change;
        r.restart();
    });
    let refresh_offer = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let refresh_offer_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let submit_offer = {
        let detail_for_submit = detail_now.clone();
        let offer_error_for_submit = offer_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                offer_draft.read().is_some(),
                offer_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(offer_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(offer_draft.read().is_some(), offer_error_for_submit.as_ref()) {
                return;
            }
            let Some(detail) = &detail_for_submit else {
                return;
            };
            if !can_draft_offer(detail) {
                return;
            }
            let currency = offer_currency.read().trim().to_owned();
            let amount = offer_amount.read().trim().to_owned();
            let start = offer_start.read().trim().to_owned();
            let expires = offer_expires.read().trim().to_owned();
            let terms = offer_terms.read().trim().to_owned();
            if !offer_draft_ok(&currency, &amount, &start, &expires, &terms) {
                return;
            }
            let key = match offer_draft.read().clone() {
                Some(current)
                    if current.application_id == detail.application.id
                        && current.application_version == detail.version.unwrap_or(0)
                        && current.currency == currency.to_ascii_uppercase()
                        && current.base_amount == amount
                        && current.start_date == start
                        && current.expires_on == expires
                        && current.terms == terms =>
                {
                    current.key.clone()
                }
                _ => match offer_create_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            offer_draft.set(Some(OfferCreateDraft {
                application_id: detail.application.id.clone(),
                application_version: detail.version.unwrap_or(0),
                currency: currency.to_ascii_uppercase(),
                base_amount: amount,
                start_date: start,
                expires_on: expires,
                terms,
                key,
            }));
        })
    };
    let submit_offer_change = {
        let detail_for_submit = detail_now.clone();
        let offer_change_error_for_submit = offer_change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                offer_change_draft.read().is_some(),
                offer_change_error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(offer_change_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(offer_change_draft.read().is_some(), offer_change_error_for_submit.as_ref()) {
                return;
            }
            let (Some(detail), Some(act)) = (&detail_for_submit, offer_action_now) else {
                return;
            };
            if !legal_offer_actions(detail).contains(&act) {
                return;
            }
            let Some(offer) = &detail.offer else {
                return;
            };
            let reason = offer_reason.read().trim().to_owned();
            let evidence = offer_evidence.read().trim().to_owned();
            if !offer_change_ok(act, &reason, &evidence) {
                return;
            }
            let key = match offer_change_draft.read().clone() {
                Some(current)
                    if current.offer_id == offer.id
                        && current.action == act
                        && current.expected_version == offer.version
                        && current.reason == reason
                        && current.acceptance_evidence.as_deref()
                            == (act == OfferAction::Accept).then_some(evidence.as_str()) =>
                {
                    current.key.clone()
                }
                _ => match offer_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            offer_change_draft.set(Some(OfferChangeDraft {
                offer_id: offer.id.clone(),
                action: act,
                expected_version: offer.version,
                reason,
                acceptance_evidence: if act == OfferAction::Accept {
                    Some(evidence)
                } else {
                    None
                },
                key,
            }));
        })
    };
    let offer_handlers = OfferHandlers {
        currency: Callback::new(move |value: String| offer_currency.set(value)),
        amount: Callback::new(move |value: String| offer_amount.set(value)),
        start: Callback::new(move |value: String| offer_start.set(value)),
        expires: Callback::new(move |value: String| offer_expires.set(value)),
        terms: Callback::new(move |value: String| offer_terms.set(value)),
        submit: submit_offer,
        retry: retry_offer,
        refresh: refresh_offer,
    };
    let offer_change_handlers = OfferChangeHandlers {
        pick: Callback::new(move |act: OfferAction| offer_pick.set(Some(act))),
        reason: Callback::new(move |value: String| offer_reason.set(value)),
        evidence: Callback::new(move |value: String| offer_evidence.set(value)),
        submit: submit_offer_change,
        retry: retry_offer_change,
        refresh: refresh_offer_change,
    };
    let retry_change = Callback::new(move |_: ()| {
        let mut r = change;
        r.restart();
    });
    let refresh_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        draft.set(None);
        action_pick.set(None);
        owner_pick.set(String::new());
        reason_pick.set(String::new());
        starts_pick.set(String::new());
        ends_pick.set(String::new());
        prop_draft.set(None);
        review_draft.set(None);
        recommendation_pick.set(Recommendation::Hire);
        score_pick.set(String::new());
        evidence_pick.set(String::new());
        review_pick.set(None);
        review_reason_pick.set(String::new());
        offer_draft.set(None);
        offer_change_draft.set(None);
        offer_currency.set(String::new());
        offer_amount.set(String::new());
        offer_start.set(String::new());
        offer_expires.set(String::new());
        offer_terms.set(String::new());
        offer_pick.set(None);
        offer_reason.set(String::new());
        offer_evidence.set(String::new());
    });
    let submit_change = {
        let detail_for_submit = detail_now.clone();
        let change_error_for_submit = change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(draft.read().is_some(), change_error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(change_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(draft.read().is_some(), change_error_for_submit.as_ref()) {
                return;
            }
            let (Some(detail), Some(act)) = (&detail_for_submit, action_now) else {
                return;
            };
            let reason = reason_pick.read().trim().to_owned();
            let owner = owner_pick.read().trim().to_owned();
            let starts = starts_pick.read().trim().to_owned();
            let ends = ends_pick.read().trim().to_owned();
            let schedule = schedule_of(&starts, &ends);
            if !change_submit_ok(detail, act, &reason, &owner, &starts, &ends) {
                return;
            }
            let owner_id = if act == ApplicationAction::Reassign {
                Some(owner.clone())
            } else {
                None
            };
            let key = match draft.read().clone() {
                Some(current)
                    if current.id == detail.application.id
                        && current.action == act
                        && current.expected_version == detail.version.unwrap_or(0)
                        && current.reason == reason
                        && current.owner_id == owner_id
                        && current.schedule == schedule
                        && current.current_status == detail.application.state =>
                {
                    current.key.clone()
                }
                _ => match application_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            draft.set(Some(ChangeDraft {
                id: detail.application.id.clone(),
                action: act,
                expected_version: detail.version.unwrap_or(0),
                reason,
                owner_id,
                schedule,
                current_status: detail.application.state.clone(),
                key,
            }));
        })
    };
    let change_handlers = ChangeHandlers {
        pick: Callback::new(move |act: ApplicationAction| action_pick.set(Some(act))),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        reason: Callback::new(move |value: String| reason_pick.set(value)),
        starts: Callback::new(move |value: String| starts_pick.set(value)),
        ends: Callback::new(move |value: String| ends_pick.set(value)),
        submit: submit_change,
        retry: retry_change,
        refresh: refresh_change,
    };
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Application", &holding_slug)}
            section { class: "rec-card", aria_label: "Application record",
                match application_view(record_pending, (*got).as_ref(), Some(want_now.as_str())) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        if let Some(ctx) = &document_context {
                            if let Some(note) = hire_delivery_notice(ctx, detail) {
                                p { class: "rec-muted", role: "status", "{note}" }
                            }
                        }
                        if let Some(error) = &document_context_error {
                            {fail_block(error, retry_doc)}
                        }
                        {application_detail_full(detail)}
                        {application_change_view(detail, action_now, &reason_now, &owner_now, &starts_now, &ends_now, saving, saved.as_ref(), change_error.as_ref(), change_handlers)}
                        {proposal_view(detail, recommendation_now, &score_now, &evidence_now, proposal_saving, proposal_saved.as_ref(), proposal_error.as_ref(), proposal_handlers)}
                        {review_view(detail, review_action_now, &review_reason_now, review_saving, review_saved.as_ref(), review_error.as_ref(), review_handlers)}
                        {offer_view(detail, &offer_currency_now, &offer_amount_now, &offer_start_now, &offer_expires_now, &offer_terms_now, offer_saving, offer_saved.as_ref(), offer_error.as_ref(), offer_handlers)}
                        {offer_change_view(detail, offer_action_now, &offer_reason_now, &offer_evidence_now, offer_change_saving, offer_change_saved.as_ref(), offer_change_error.as_ref(), offer_change_handlers)}
                        if let Some(ctx) = &document_context {
                            if can_read_candidate_documents(ctx) {
                                div { key: "rec-docs-candidate-{ctx.candidate_id.as_deref().unwrap_or(\"\")}-{ctx.candidate_version.unwrap_or(0)}-{can_manage_candidate_documents(ctx)}",
                                    { DocumentSection(port.clone(), DocumentKind::Candidate, ctx.candidate_id.clone().unwrap_or_default(), ctx.candidate_version.unwrap_or(0), can_manage_candidate_documents(ctx), true) }
                                }
                            }
                            if can_read_offer_documents(ctx, detail) {
                                if let Some(offer) = &detail.offer {
                                    div { key: "rec-docs-offer-{offer.id}-{offer.version}-{can_manage_offer_documents(ctx, detail)}",
                                        { DocumentSection(port.clone(), DocumentKind::Offer, offer.id.clone(), offer.version, can_manage_offer_documents(ctx, detail), true) }
                                    }
                                }
                            }
                        }
                        if let Some(handoff_id) = application_handoff_id(detail) {
                            div { key: "rec-handoff-{handoff_id}",
                                { HireWorkspaceActions(port.clone(), handoff_id.to_owned()) }
                            }
                        }
                    },
                    View::Ready(None) => not_found("Application not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ApplicationRecordSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if application_record_section_ok(&section) {
        rsx! {
            { ApplicationRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Application", &holding_slug)}
                section { class: "rec-card", aria_label: "Application record",
                    {not_found("Application not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ApplicationRecordPane(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    rsx! {
        { ApplicationRecord(port, holding_slug, id) }
    }
}

#[allow(non_snake_case)]
pub fn ApplicationRecordPaneSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if application_record_section_ok(&section) {
        rsx! {
            { ApplicationRecordPane(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Application", &holding_slug)}
                section { class: "rec-card", aria_label: "Application record",
                    {not_found("Application not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidateRecord(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        CandidateRecordBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn CandidateRecordBodyView(port: RecPort, holding_slug: String, id: String) -> Element {
    candidate_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn candidate_record_body(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let mut want_pick = use_signal(|| id.clone());
    if want_pick.read().as_str() != id.as_str() {
        want_pick.set(id.clone());
    }
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_candidate(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let want = want_pick.read().clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Candidate", &holding_slug)}
            section { class: "rec-card", aria_label: "Candidate record",
                match candidate_view(record_pending, (*got).as_ref(), Some(want.as_str())) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(candidate)) => rsx! {
                        { candidate_detail(candidate) }
                    },
                    View::Ready(None) => not_found("Candidate not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidateRecordSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if candidate_record_section_ok(&section) {
        rsx! {
            { CandidateRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Candidate", &holding_slug)}
                section { class: "rec-card", aria_label: "Candidate record",
                    {not_found("Candidate not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidateRecordPane(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    rsx! {
        { CandidateRecord(port, holding_slug, id) }
    }
}

#[allow(non_snake_case)]
pub fn CandidateRecordPaneSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if candidate_record_section_ok(&section) {
        rsx! {
            { CandidateRecordPane(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Candidate", &holding_slug)}
                section { class: "rec-card", aria_label: "Candidate record",
                    {not_found("Candidate not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePrivacyRecord(port: Arc<dyn RecruitPort>, holding_slug: String, candidate_id: String) -> Element {
    let scope = format!("{}\u{1f}{candidate_id}", scope_key(&holding_slug, &port));
    rsx! {
        CandidatePrivacyRecordBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug, candidate_id: candidate_id }
    }
}

#[component]
fn CandidatePrivacyRecordBodyView(port: RecPort, holding_slug: String, candidate_id: String) -> Element {
    candidate_privacy_record_body(port.0, holding_slug, candidate_id)
}

#[allow(non_snake_case)]
fn candidate_privacy_record_body(port: Arc<dyn RecruitPort>, holding_slug: String, candidate_id: String) -> Element {
    let first = port.clone();
    let mut want_pick = use_signal(|| candidate_id.clone());
    if want_pick.read().as_str() != candidate_id.as_str() {
        want_pick.set(candidate_id.clone());
    }
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_candidate_privacy(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut action_pick = use_signal(|| None::<PrivacyAction>);
    let mut reason_pick = use_signal(String::new);
    let mut draft = use_signal(|| None::<PrivacyChangeDraft>);
    let change_port = port.clone();
    let change = use_resource(move || {
        let p = change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_candidate_privacy(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let want_now = want_pick.read().clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let view_now = match candidate_privacy_view(
        record_pending,
        (*got).as_ref(),
        Some(want_now.as_str()),
    ) {
        View::Ready(Some(privacy)) => Some(privacy.clone()),
        _ => None,
    };
    let draft_now = draft.read().clone();
    let change_pending = *change.state().read() == UseResourceState::Pending;
    let got_change = change.read();
    let saved = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Ready(Some(receipt)) => draft_now
                .as_ref()
                .filter(|draft| receipt.id == draft.id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let change_error = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let saving = held_locked(
        draft_now.is_some(),
        change_pending,
        change_error.as_ref(),
    );
    let uncertain_now = held_uncertain(draft_now.is_some(), change_error.as_ref());
    let actions_now = view_now
        .as_ref()
        .map(legal_privacy_actions)
        .unwrap_or_default();
    let action_now = action_pick
        .read()
        .clone()
        .filter(|act| actions_now.contains(act))
        .or_else(|| actions_now.first().copied());
    let reason_now = reason_pick.read().clone();
    let retry_change = Callback::new(move |_: ()| {
        let mut r = change;
        r.restart();
    });
    let refresh_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut c = change;
        c.restart();
        draft.set(None);
        action_pick.set(None);
        reason_pick.set(String::new());
    });
    let submit_change = {
        let view_for_submit = view_now.clone();
        let error_for_submit = change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            let (Some(privacy), Some(act)) = (&view_for_submit, action_now) else {
                return;
            };
            if !legal_privacy_actions(privacy).contains(&act) {
                return;
            }
            let reason = reason_pick.read().trim().to_owned();
            if !privacy_ok(&reason) {
                return;
            }
            let key = match draft.read().clone() {
                Some(current)
                    if current.id == privacy.id
                        && current.action == act
                        && current.expected_version == privacy.version
                        && current.reason == reason =>
                {
                    current.key.clone()
                }
                _ => match privacy_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            draft.set(Some(PrivacyChangeDraft {
                id: privacy.id.clone(),
                action: act,
                expected_version: privacy.version,
                reason,
                key,
            }));
        })
    };
    let change_handlers = PrivacyChangeHandlers {
        pick: Callback::new(move |act: PrivacyAction| action_pick.set(Some(act))),
        reason: Callback::new(move |value: String| reason_pick.set(value)),
        submit: submit_change,
        retry: retry_change,
        refresh: refresh_change,
    };
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Candidate privacy", &holding_slug)}
            section { class: "rec-card", aria_label: "Candidate privacy",
                match candidate_privacy_view(record_pending, (*got).as_ref(), Some(want_now.as_str())) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(privacy)) => rsx! {
                        {candidate_privacy_detail(privacy)}
                        {privacy_change_view(privacy, action_now, &reason_now, saving, uncertain_now, saved.as_ref(), change_error.as_ref(), change_handlers)}
                    },
                    View::Ready(None) => not_found("Candidate not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePrivacyRecordSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    candidate_id: String,
    section: String,
) -> Element {
    if candidate_privacy_record_section_ok(&section) {
        rsx! {
            { CandidatePrivacyRecord(port, holding_slug, candidate_id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Candidate privacy", &holding_slug)}
                section { class: "rec-card", aria_label: "Candidate privacy",
                    {not_found("Candidate not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePrivacyRecordPane(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    candidate_id: String,
) -> Element {
    rsx! {
        { CandidatePrivacyRecord(port, holding_slug, candidate_id) }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePrivacyRecordPaneSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    candidate_id: String,
    section: String,
) -> Element {
    if candidate_privacy_record_section_ok(&section) {
        rsx! {
            { CandidatePrivacyRecordPane(port, holding_slug, candidate_id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Candidate privacy", &holding_slug)}
                section { class: "rec-card", aria_label: "Candidate privacy",
                    {not_found("Candidate not found")}
                }
            }
        }
    }
}

fn hire_workspace_detail(workspace: &HireWorkspace) -> Element {
    let handoff = &workspace.handoff;
    rsx! {
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Candidate" } dd { "{handoff.legal_name}" } }
            div { class: "rec-field", dt { "Email" } dd { "{handoff.email}" } }
            div { class: "rec-field", dt { "Job title" } dd { "{handoff.job_title}" } }
            div { class: "rec-field", dt { "Base amount" } dd { "{amount_label(handoff.base_amount_minor, &handoff.currency)}" } }
            div { class: "rec-field", dt { "Start date" } dd { "{handoff.start_date}" } }
            div { class: "rec-field", dt { "Offer version" } dd { "{handoff.offer_version}" } }
            div { class: "rec-field", dt { "Candidate version" } dd { "{handoff.candidate_version}" } }
        }
        if !workspace.pay_groups.is_empty() {
            div { class: "rec-rows",
                for group in workspace.pay_groups.clone() {
                    div { key: "{group.id}", class: "rec-row rec-row-static",
                        span {
                            span { class: "rec-row-title", "{group.name}" }
                            span { class: "rec-row-sub", "{group.frequency}" }
                        }
                        span { class: "rec-row-amount", "{group.currency}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireWorkspaceActions(port: Arc<dyn RecruitPort>, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key("", &port));
    rsx! {
        HireWorkspaceActionsBodyView { key: "{scope}", port: RecPort(port), id: id }
    }
}

#[component]
fn HireWorkspaceActionsBodyView(port: RecPort, id: String) -> Element {
    hire_workspace_actions_body(port.0, id)
}

#[allow(non_snake_case)]
fn hire_workspace_actions_body(port: Arc<dyn RecruitPort>, id: String) -> Element {
    let want = id.clone();
    let ws_port = port.clone();
    let workspace = use_resource(move || {
        let p = ws_port.clone();
        let want = want.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = if want.trim().is_empty() {
                Ok(None)
            } else {
                p.get_hire_workspace(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut pg_name = use_signal(String::new);
    let mut pg_country = use_signal(String::new);
    let mut pg_currency = use_signal(String::new);
    let mut pg_frequency = use_signal(|| "monthly".to_owned());
    let mut pg_timezone = use_signal(String::new);
    let mut pg_overtime = use_signal(String::new);
    let mut pg_proration = use_signal(String::new);
    let mut pg_draft = use_signal(|| None::<HirePayGroupDraft>);
    let pg_port = port.clone();
    let pg_create = use_resource(move || {
        let p = pg_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = pg_draft.read().clone();
            let outcome = match current {
                Some(draft) => p.create_hire_pay_group(&draft.req, &draft.key).await.map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut cs_group = use_signal(String::new);
    let mut cs_country = use_signal(String::new);
    let mut cs_person = use_signal(String::new);
    let mut cs_evidence = use_signal(String::new);
    let mut cs_draft = use_signal(|| None::<HireConsumeDraft>);
    let cs_port = port.clone();
    let cs_create = use_resource(move || {
        let p = cs_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = cs_draft.read().clone();
            let outcome = match current {
                Some(draft) => p.consume_hire_handoff(&draft.req, &draft.key).await.map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_workspace = Callback::new(move |_: ()| {
        pg_draft.set(None);
        cs_draft.set(None);
        let mut r = workspace;
        r.restart();
        let mut p = pg_create;
        p.restart();
        let mut c = cs_create;
        c.restart();
    });
    let retry_pay_group = Callback::new(move |_: ()| {
        let mut r = pg_create;
        r.restart();
    });
    let retry_consume = Callback::new(move |_: ()| {
        let mut r = cs_create;
        r.restart();
    });
    let workspace_pending = *workspace.state().read() == UseResourceState::Pending;
    let got = workspace.read();
    let ws_now =
        match hire_workspace_view(workspace_pending, (*got).as_ref(), Some(id.trim())) {
            View::Ready(Some(found)) => Some(found.clone()),
            _ => None,
        };
    let pg_draft_now = pg_draft.read().clone();
    let pg_pending = *pg_create.state().read() == UseResourceState::Pending;
    let got_pg = pg_create.read();
    let pg_saved = hide_pending(
        pg_pending,
        match view((*got_pg).as_ref()) {
            View::Ready(Some(receipt)) => pg_draft_now
                .as_ref()
                .filter(|draft| receipt.handoff_id == draft.req.handoff_id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let pg_error = hide_pending(
        pg_pending,
        match view((*got_pg).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let pg_saving = held_locked(pg_draft_now.is_some(), pg_pending, pg_error.as_ref());
    let cs_draft_now = cs_draft.read().clone();
    let cs_pending = *cs_create.state().read() == UseResourceState::Pending;
    let got_cs = cs_create.read();
    let cs_saved = hide_pending(
        cs_pending,
        match view((*got_cs).as_ref()) {
            View::Ready(Some(receipt)) => cs_draft_now
                .as_ref()
                .filter(|draft| receipt.handoff_id == draft.req.handoff_id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let cs_error = hide_pending(
        cs_pending,
        match view((*got_cs).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let cs_saving = held_locked(cs_draft_now.is_some(), cs_pending, cs_error.as_ref());
    let submit_pay_group = {
        let ws_for_submit = ws_now.clone();
        let pg_error_for_submit = pg_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(pg_draft.read().is_some(), pg_error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(pg_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(pg_draft.read().is_some(), pg_error_for_submit.as_ref()) {
                return;
            }
            let Some(found) = &ws_for_submit else {
                return;
            };
            let country = pg_country.read().trim().to_owned();
            let currency = pg_currency.read().trim().to_owned();
            let form = HirePayGroupForm {
                name: pg_name.read().trim().to_owned(),
                country_code: if country.is_empty() {
                    "TH".to_owned()
                } else {
                    country
                },
                currency: if currency.is_empty() {
                    found.handoff.currency.clone()
                } else {
                    currency
                },
                frequency: pg_frequency.read().trim().to_owned(),
                timezone: pg_timezone.read().trim().to_owned(),
                overtime_bps: pg_overtime.read().trim().to_owned(),
                proration_method: pg_proration.read().trim().to_owned(),
            };
            let current = pg_draft.read().clone();
            if let Some(planned) = plan_hire_pay_group_create(&current, found, &form) {
                pg_draft.set(Some(planned));
            }
        })
    };
    let submit_consume = {
        let ws_for_submit = ws_now.clone();
        let cs_error_for_submit = cs_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(cs_draft.read().is_some(), cs_error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(cs_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(cs_draft.read().is_some(), cs_error_for_submit.as_ref()) {
                return;
            }
            let Some(found) = &ws_for_submit else {
                return;
            };
            let form = HireConsumeForm {
                pay_group_id: cs_group.read().trim().to_owned(),
                country_code: cs_country.read().trim().to_owned(),
                reconcile_person_id: cs_person.read().trim().to_owned(),
                evidence_ref: cs_evidence.read().trim().to_owned(),
            };
            let current = cs_draft.read().clone();
            if let Some(planned) = plan_hire_consume(&current, found, &form) {
                cs_draft.set(Some(planned));
            }
        })
    };
    let name_now = pg_name.read().clone();
    let country_now = pg_country.read().clone();
    let currency_now = pg_currency.read().clone();
    let frequency_now = pg_frequency.read().clone();
    let timezone_now = pg_timezone.read().clone();
    let overtime_now = pg_overtime.read().clone();
    let proration_now = pg_proration.read().clone();
    let group_now = cs_group.read().clone();
    let cs_country_now = cs_country.read().clone();
    let person_now = cs_person.read().clone();
    let evidence_now = cs_evidence.read().clone();
    rsx! {
        section { class: "rec-actions", aria_label: "HR onboarding",
            h3 { class: "rec-h3", "HR onboarding" }
            match hire_workspace_view(workspace_pending, (*got).as_ref(), Some(id.trim())) {
                View::Wait => rsx! { p { class: "rec-muted", "Loading hire workspace…" } },
                View::Fail(error) => fail_block(error, retry_workspace),
                View::Ready(None) => rsx! {},
                View::Ready(Some(found)) => rsx! {
                    { hire_workspace_detail(found) }
                    if let Some(receipt) = &found.receipt {
                        p { class: "rec-muted", role: "status",
                            "Consumed · receipt {receipt.id} · person {receipt.person_id} · onboarding engagement {receipt.engagement_id} · draft compensation {receipt.compensation_id}"
                        }
                    } else if let Some(receipt) = &cs_saved {
                        div { class: "rec-done", role: "status",
                            p { class: "rec-done-title", "Accepted hire consumed" }
                            p { class: "rec-muted",
                                "Receipt {receipt.id} · person {receipt.person_id} · engagement {receipt.engagement_id} · compensation {receipt.compensation_id}"
                            }
                            button {
                                class: "rec-btn rec-btn-ghost",
                                onclick: move |_| refresh_workspace.call(()),
                                "Refresh handoff"
                            }
                        }
                    } else {
                        if !found.can_consume {
                            p { class: "rec-muted", "Review the accepted offer revision and current candidate consent before HR intake." }
                        }
                        if found.pay_groups.is_empty() {
                            p { class: "rec-muted", "An active same-currency Company pay group is required." }
                        }
                        if !found.people.is_empty() {
                            p { class: "rec-muted", "Explicit reconciliation of the existing Company identity is required. This handoff does not merge identities." }
                        }
                        if can_create_hire_pay_group(found) {
                            div { class: "rec-filters",
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-name", "Pay group name" }
                                    input {
                                        id: "rec-hire-pg-name",
                                        class: "rec-input",
                                        value: "{name_now}",
                                        disabled: pg_saving,
                                        oninput: move |event| pg_name.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-country", "Country code" }
                                    input {
                                        id: "rec-hire-pg-country",
                                        class: "rec-input",
                                        value: "{country_now}",
                                        placeholder: "TH",
                                        disabled: pg_saving,
                                        oninput: move |event| pg_country.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-currency", "Currency" }
                                    input {
                                        id: "rec-hire-pg-currency",
                                        class: "rec-input",
                                        value: if currency_now.trim().is_empty() { found.handoff.currency.clone() } else { currency_now.clone() },
                                        disabled: pg_saving,
                                        oninput: move |event| pg_currency.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-frequency", "Pay frequency" }
                                    select {
                                        id: "rec-hire-pg-frequency",
                                        class: "rec-input",
                                        value: "{frequency_now}",
                                        disabled: pg_saving,
                                        onchange: move |event| pg_frequency.set(event.value()),
                                        for frequency in crate::port::HIRE_PAY_GROUP_FREQUENCIES {
                                            option { key: "{frequency}", value: "{frequency}", "{frequency}" }
                                        }
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-timezone", "Timezone (optional)" }
                                    input {
                                        id: "rec-hire-pg-timezone",
                                        class: "rec-input",
                                        value: "{timezone_now}",
                                        disabled: pg_saving,
                                        oninput: move |event| pg_timezone.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-overtime", "Overtime multiplier bps (optional)" }
                                    input {
                                        id: "rec-hire-pg-overtime",
                                        class: "rec-input",
                                        value: "{overtime_now}",
                                        disabled: pg_saving,
                                        oninput: move |event| pg_overtime.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-proration", "Proration method (optional)" }
                                    select {
                                        id: "rec-hire-pg-proration",
                                        class: "rec-input",
                                        value: "{proration_now}",
                                        disabled: pg_saving,
                                        onchange: move |event| pg_proration.set(event.value()),
                                        option { value: "", "None" }
                                        for method in crate::port::HIRE_PRORATION_METHODS {
                                            option { key: "{method}", value: "{method}", "{method}" }
                                        }
                                    }
                                }
                            }
                            div { class: "rec-change-actions",
                                button {
                                    class: "rec-btn",
                                    disabled: pg_saving || !HirePayGroupForm { name: name_now.clone(), country_code: if country_now.trim().is_empty() { "TH".to_owned() } else { country_now.clone() }, currency: if currency_now.trim().is_empty() { found.handoff.currency.clone() } else { currency_now.clone() }, frequency: frequency_now.clone(), timezone: timezone_now.clone(), overtime_bps: overtime_now.clone(), proration_method: proration_now.clone() }.ok(found),
                                    onclick: move |_| submit_pay_group.call(()),
                                    if pg_saving { "Creating pay group…" } else { "Create pay group" }
                                }
                                if pg_saved.is_some() {
                                    span { class: "rec-muted", role: "status", "Pay group saved." }
                                    button {
                                        class: "rec-btn rec-btn-ghost",
                                        onclick: move |_| refresh_workspace.call(()),
                                        "Refresh handoff"
                                    }
                                }
                                if held_uncertain(pg_draft_now.is_some(), pg_error.as_ref()) {
                                    button {
                                        class: "rec-btn rec-btn-ghost",
                                        disabled: pg_saving,
                                        onclick: move |_| retry_pay_group.call(()),
                                        "Retry submitted pay group request"
                                    }
                                }
                            }
                            if let Some(error) = &pg_error {
                                if matches!(error, RecruitError::Conflict(_)) {
                                    div { class: "rec-load-error",
                                        p { class: "rec-error", role: "alert", "{error_line(error)}" }
                                        button {
                                            class: "rec-btn rec-btn-ghost",
                                            onclick: move |_| refresh_workspace.call(()),
                                            "Refresh handoff"
                                        }
                                    }
                                } else {
                                    {fail_block(error, retry_pay_group)}
                                }
                            }
                        }
                        if can_consume_hire_handoff(found) {
                            div { class: "rec-filters",
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-cs-group", "Company pay group" }
                                    select {
                                        id: "rec-hire-cs-group",
                                        class: "rec-input",
                                        value: "{group_now}",
                                        disabled: cs_saving,
                                        onchange: move |event| cs_group.set(event.value()),
                                        option { value: "", "Choose pay group" }
                                        for group in found.pay_groups.clone() {
                                            option { key: "{group.id}", value: "{group.id}", "{group.name} · {group.currency} · {group.frequency}" }
                                        }
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-cs-country", "Country code" }
                                    input {
                                        id: "rec-hire-cs-country",
                                        class: "rec-input",
                                        value: "{cs_country_now}",
                                        placeholder: "TH",
                                        disabled: cs_saving,
                                        oninput: move |event| cs_country.set(event.value()),
                                    }
                                }
                                if !found.people.is_empty() {
                                    div { class: "rec-filter",
                                        label { class: "rec-label", r#for: "rec-hire-cs-person", "Existing matching identity" }
                                        select {
                                            id: "rec-hire-cs-person",
                                            class: "rec-input",
                                            value: "{person_now}",
                                            disabled: cs_saving,
                                            onchange: move |event| cs_person.set(event.value()),
                                            option { value: "", "Choose identity" }
                                            for person in found.people.clone() {
                                                if person.status == "active" && person.merged_into_id.is_none() {
                                                    option { key: "{person.id}", value: "{person.id}", "{person.legal_name} · revision {person.version}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-cs-evidence", "HR intake evidence" }
                                    textarea {
                                        id: "rec-hire-cs-evidence",
                                        class: "rec-input",
                                        value: "{evidence_now}",
                                        disabled: cs_saving,
                                        oninput: move |event| cs_evidence.set(event.value()),
                                    }
                                }
                            }
                            div { class: "rec-change-actions",
                                button {
                                    class: "rec-btn",
                                    disabled: cs_saving || !HireConsumeForm { pay_group_id: group_now.clone(), country_code: cs_country_now.clone(), reconcile_person_id: person_now.clone(), evidence_ref: evidence_now.clone() }.ok(found),
                                    onclick: move |_| submit_consume.call(()),
                                    if cs_saving { "Consuming…" } else { "Consume accepted hire" }
                                }
                                if held_uncertain(cs_draft_now.is_some(), cs_error.as_ref()) {
                                    button {
                                        class: "rec-btn rec-btn-ghost",
                                        disabled: cs_saving,
                                        onclick: move |_| retry_consume.call(()),
                                        "Retry submitted hire handoff"
                                    }
                                }
                            }
                            if let Some(error) = &cs_error {
                                if matches!(error, RecruitError::Conflict(_)) {
                                    div { class: "rec-load-error",
                                        p { class: "rec-error", role: "alert", "{error_line(error)}" }
                                        button {
                                            class: "rec-btn rec-btn-ghost",
                                            onclick: move |_| refresh_workspace.call(()),
                                            "Refresh handoff"
                                        }
                                    }
                                } else {
                                    {fail_block(error, retry_consume)}
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffQueue(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        HireHandoffQueueBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn HireHandoffQueueBodyView(port: RecPort, holding_slug: String) -> Element {
    hire_handoff_queue_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn hire_handoff_queue_body(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.list_hire_handoffs().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = picked.read().clone();
            let outcome = match want {
                Some(id) => p.get_hire_handoff(&id).await,
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(items) => (hire_handoff_rows(items), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Hire handoffs", &holding_slug)}
            section { class: "rec-card", aria_label: "Hire handoffs",
                h2 { class: "rec-h2", "Hire handoffs" }
                if waiting {
                    p { class: "rec-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No hire handoffs yet" }
                        p { class: "rec-muted", "Accepted offers appear here once their handoff is recorded." }
                    }
                }
                div { class: "rec-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "rec-row rec-row-active" } else { "rec-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "rec-row-title", "{row.title}" }
                                span { class: "rec-row-sub", "{row.sub}" }
                            }
                            span { class: "rec-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "rec-card", aria_label: "Hire handoff",
                    h2 { class: "rec-h2", "Hire handoff {id}" }
                    match hire_handoff_view(record_pending, (*got_record).as_ref(), want.as_deref()) {
                        View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            { hire_handoff_detail_view(detail) }
                            { HireWorkspaceActions(port.clone(), detail.id.clone()) }
                        },
                        View::Ready(None) => not_found("Hire handoff not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecord(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        HireHandoffRecordBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn HireHandoffRecordBodyView(port: RecPort, holding_slug: String, id: String) -> Element {
    hire_handoff_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn hire_handoff_record_body(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let mut want_pick = use_signal(|| id.clone());
    if want_pick.read().as_str() != id.as_str() {
        want_pick.set(id.clone());
    }
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_hire_handoff(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let want = want_pick.read().clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Hire handoff", &holding_slug)}
            section { class: "rec-card", aria_label: "Hire handoff",
                match hire_handoff_view(record_pending, (*got).as_ref(), Some(want.as_str())) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        { hire_handoff_detail_view(detail) }
                        { HireWorkspaceActions(port.clone(), detail.id.clone()) }
                    },
                    View::Ready(None) => not_found("Hire handoff not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecordSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if hire_handoff_record_section_ok(&section) {
        rsx! {
            { HireHandoffRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Hire handoff", &holding_slug)}
                section { class: "rec-card", aria_label: "Hire handoff",
                    {not_found("Hire handoff not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecordPane(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    rsx! {
        { HireHandoffRecord(port, holding_slug, id) }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecordPaneSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if hire_handoff_record_section_ok(&section) {
        rsx! {
            { HireHandoffRecordPane(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Hire handoff", &holding_slug)}
                section { class: "rec-card", aria_label: "Hire handoff",
                    {not_found("Hire handoff not found")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        amount_label, amount_minor_of, application_change_key, application_event_line,
        application_handoff_id,
        can_draft_offer, can_reject, candidate_current,
        can_review_proposal, can_submit_proposal, change_ok, currency_of, date_ok, schedule_of,
        application_doc_context, application_doc_context_error,
        application_record_section_ok, application_view, candidate_privacy_record_section_ok,
        candidate_privacy_view,
        candidate_view,
        filter_applications, handoff_line,
        handoff_status_label, hire_handoff_consumed_label, hire_handoff_record_section_ok,
        hire_handoff_row, hire_handoff_rows, legal_actions,
        legal_actions_for, legal_offer_actions,
        legal_privacy_actions, legal_requisition_actions, next_step, offer_action_label,
        offer_change_ok, offer_draft_ok, privacy_action_label, privacy_action_note, purchase_ok,
        review_purchase_ok,
        privacy_change_key, privacy_event_line, privacy_ok, privacy_status_label,
        offer_status_label, openings_of, pipeline_jobs, proposal_ok, recommendation_label,
        recommendation_of, requisition_action_label, requisition_change_key, requisition_create_key,
        requisition_draft_ok, requisition_status_label, requisition_view, review_ok, score_label, score_of,
        stage_counts, stage_label, can_bind_document_set, can_manage_candidate_documents,
        can_manage_offer_documents, can_read_candidate_documents, can_read_offer_documents,
        can_consume_hire_handoff, can_create_hire_pay_group, candidate_document_description,
        candidate_document_label, candidate_document_visibility, candidate_row, document_active,
        document_add_key, document_bind_key, document_download_ok, document_lines,
        document_preview_ok, embedded_handoff_denied, hire_delivery_notice, hire_handoff_view,
        hire_workspace_view,
        plan_document_add,
        plan_document_bind, plan_hire_consume, plan_hire_pay_group_create, size_text,
        HireConsumeForm, HirePayGroupForm,
    };
    use crate::port::{
        Application, ApplicationAction, ApplicationDetail, ApplicationDocumentContext,
        ApplicationEvent, ApplicationPage, CandidatePrivacy, DocumentLink, DocumentPage,
        Candidate, DocumentSet, HireHandoff, HireHandoffDetail, HireHandoffQueueRow,
        HirePayGroupOption, HirePersonMatch, HirePurchase, HireReceipt, HireWorkspace,
        HireWorkspaceHandoff, Offer, OfferAction, Owner, PrivacyAction,
        PrivacyEvent, PrivacyPurchase, Proposal, ProposalAction, Recommendation, Requisition,
        RequisitionAction,
        UploadFile,
    };

    fn app(id: &str, title: &str, candidate: &str, state: &str) -> Application {
        Application {
            id: id.to_owned(),
            title: title.to_owned(),
            candidate: candidate.to_owned(),
            state: state.to_owned(),
        }
    }

    fn page() -> ApplicationPage {
        ApplicationPage {
            items: vec![
                app("a1", "Engineer", "Jane Doe", "applied"),
                app("a2", "Engineer", "John Smith", "interview"),
                app("a3", "Designer", "Ada Lovelace", "interview"),
                app("a4", "Designer", "Alan Turing", "rejected"),
            ],
        }
    }

    #[test]
    fn stage_counts_cover_pipeline_in_order() {
        let counts = stage_counts(&page());
        assert_eq!(counts[0], ("applied".to_owned(), 1));
        assert_eq!(counts[1], ("interview".to_owned(), 2));
        assert_eq!(counts[2], ("selected".to_owned(), 0));
        assert_eq!(counts[5], ("rejected".to_owned(), 1));
        assert_eq!(stage_label("offered"), "Offered");
        assert_eq!(stage_label("custom"), "custom");
    }

    #[test]
    fn filters_combine_stage_job_and_query() {
        let page = page();
        let by_stage = filter_applications(&page, Some("interview"), None, "");
        assert_eq!(by_stage.len(), 2);
        let by_job = filter_applications(&page, None, Some("Designer"), "");
        assert_eq!(by_job.len(), 2);
        let by_query = filter_applications(&page, None, None, "jane");
        assert_eq!(by_query.len(), 1);
        assert_eq!(by_query[0].id, "a1");
        let combined = filter_applications(&page, Some("interview"), Some("Designer"), "ada");
        assert_eq!(combined.len(), 1);
        assert_eq!(combined[0].id, "a3");
        assert!(filter_applications(&page, None, None, "nobody").is_empty());
        assert_eq!(filter_applications(&page, None, Some(""), "").len(), 4);
    }

    #[test]
    fn jobs_are_distinct_in_first_seen_order() {
        assert_eq!(
            pipeline_jobs(&page()),
            vec!["Engineer".to_owned(), "Designer".to_owned()]
        );
    }

    #[test]
    fn legal_actions_follow_owner_transitions() {
        use ApplicationAction::{Interview, Reassign, Reject, Reschedule, Select, Withdraw};
        assert_eq!(
            legal_actions("applied", Some(true), None),
            vec![Interview, Reject, Withdraw, Reassign]
        );
        assert_eq!(
            legal_actions("interview", Some(true), Some("accepted")),
            vec![Select, Reschedule, Withdraw, Reassign]
        );
        assert_eq!(
            legal_actions("interview", Some(true), Some("submitted")),
            vec![Reschedule, Withdraw, Reassign]
        );
        assert_eq!(
            legal_actions("selected", Some(true), None),
            vec![Withdraw, Reassign]
        );
        assert_eq!(legal_actions("offered", Some(true), None), vec![Reassign]);
        assert!(legal_actions("accepted", Some(true), None).is_empty());
        assert!(legal_actions("rejected", Some(true), None).is_empty());
        assert!(legal_actions("withdrawn", Some(true), None).is_empty());
        assert_eq!(
            legal_actions("applied", Some(false), None),
            vec![Interview, Reject, Withdraw, Reassign]
        );
        assert_eq!(legal_actions("offered", Some(false), None), vec![Reassign]);
    }

    #[test]
    fn change_validation_matches_owner_contract() {
        let owners = vec![Owner {
            id: "user-2".to_owned(),
            name: "Recruiter".to_owned(),
        }];
        assert!(change_ok(
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            &owners,
            "1800003600000",
            "1800007200000"
        ));
        assert!(!change_ok(
            ApplicationAction::Interview,
            "no",
            "",
            &owners,
            "1800003600000",
            "1800007200000"
        ));
        assert!(!change_ok(
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            &owners,
            "",
            ""
        ));
        assert!(!change_ok(
            ApplicationAction::Reschedule,
            "Ready to talk",
            "",
            &owners,
            "1800007200000",
            "1800003600000"
        ));
        assert!(change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            &owners,
            "",
            ""
        ));
        assert!(!change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-9",
            &owners,
            "",
            ""
        ));
        assert!(!change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "",
            &owners,
            "",
            ""
        ));
        assert_eq!(schedule_of("1800003600000", "1800007200000"), Some((1_800_003_600_000, 1_800_007_200_000)));
        assert_eq!(schedule_of(" 1800003600000 ", "1800007200000"), Some((1_800_003_600_000, 1_800_007_200_000)));
        assert_eq!(schedule_of("soon", "1800007200000"), None);
        assert_eq!(schedule_of("1800007200000", "1800003600000"), None);
        if let Some(key) = application_change_key() {
            assert!(erpx_client::wire::valid_command_key(&key));
            assert_ne!(key, application_change_key().unwrap_or_default());
        }
        let mut mine = detail("applied", None, Some(true), Some("user-1"), Some("user-1"));
        mine.created_by = Some("user-1".to_owned());
        assert!(!can_reject(&mine));
        assert!(!legal_actions_for(&mine).contains(&ApplicationAction::Reject));
        let mut theirs = detail("applied", None, Some(true), Some("user-2"), Some("user-1"));
        theirs.created_by = Some("user-1".to_owned());
        assert!(can_reject(&theirs));
        assert!(legal_actions_for(&theirs).contains(&ApplicationAction::Reject));
    }

    fn detail(
        state: &str,
        proposal: Option<Proposal>,
        can_review: Option<bool>,
        actor: Option<&str>,
        owner: Option<&str>,
    ) -> ApplicationDetail {
        ApplicationDetail {
            application: app("a1", "Engineer", "Jane Doe", state),
            requisition_id: None,
            candidate_email: None,
            retention_until: None,
            candidate_status: None,
            interview_starts_at: None,
            interview_ends_at: None,
            owner_eligible: Some(true),
            version: Some(4),
            can_write: Some(true),
            proposal_status: proposal.as_ref().map(|row| row.status.clone()),
            owners: Vec::new(),
            proposal,
            offer: None,
            can_review,
            actor_id: actor.map(str::to_owned),
            owner_id: owner.map(str::to_owned),
            created_by: None,
            history: Vec::new(),
            handoff: None,
            purchases: None,
        }
    }

    fn proposal(status: &str, submitted_by: &str) -> Proposal {
        Proposal {
            id: "talent-proposal-1".to_owned(),
            recommendation: "hire".to_owned(),
            score_bps: 8750,
            evidence: "Strong interview evidence".to_owned(),
            status: status.to_owned(),
            submitted_by: Some(submitted_by.to_owned()),
            application_id: Some("a1".to_owned()),
            version: 1,
        }
    }

    #[test]
    fn proposal_gates_fail_closed_without_proven_facts() {
        let open = detail(
            "interview",
            None,
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(can_submit_proposal(&open));
        assert!(!can_review_proposal(&open));
        let not_owner = detail(
            "interview",
            None,
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_submit_proposal(&not_owner));
        let unknown_actor = detail("interview", None, Some(true), None, Some("user-1"));
        assert!(!can_submit_proposal(&unknown_actor));
        let applied = detail("applied", None, Some(true), Some("user-1"), Some("user-1"));
        assert!(!can_submit_proposal(&applied));
        let submitted = detail(
            "interview",
            Some(proposal("submitted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_submit_proposal(&submitted));
        assert!(can_review_proposal(&submitted));
        let own = detail(
            "interview",
            Some(proposal("submitted", "user-2")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_review_proposal(&own));
        let no_review_right = detail(
            "interview",
            Some(proposal("submitted", "user-1")),
            Some(false),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_review_proposal(&no_review_right));
        let accepted = detail(
            "interview",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_review_proposal(&accepted));
    }

    #[test]
    fn stage_advancement_requires_current_candidate() {
        use ApplicationAction::{Interview, Select, Withdraw};
        let mut withdrawn_applied =
            detail("applied", None, Some(true), Some("user-1"), Some("user-1"));
        withdrawn_applied.candidate_status = Some("withdrawn".to_owned());
        assert!(!candidate_current(&withdrawn_applied));
        assert!(!legal_actions_for(&withdrawn_applied).contains(&Interview));
        assert!(legal_actions_for(&withdrawn_applied).contains(&Withdraw));
        let mut withdrawn_interview = detail(
            "interview",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        withdrawn_interview.candidate_status = Some("withdrawn".to_owned());
        assert!(!legal_actions_for(&withdrawn_interview).contains(&Select));
        assert!(!legal_actions_for(&withdrawn_interview).contains(&ApplicationAction::Reschedule));
        assert!(legal_actions_for(&withdrawn_interview).contains(&Withdraw));
        let mut erased_interview = withdrawn_interview.clone();
        erased_interview.candidate_status = Some("erased".to_owned());
        assert!(!candidate_current(&erased_interview));
        assert!(!legal_actions_for(&erased_interview).contains(&Select));
        let mut expired = detail(
            "interview",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        expired.candidate_status = Some("active".to_owned());
        expired.retention_until = Some("1970-01-01".to_owned());
        assert!(!candidate_current(&expired));
        assert!(!legal_actions_for(&expired).contains(&Select));
        let mut invalid_retention = expired.clone();
        invalid_retention.retention_until = Some("2027-13-01".to_owned());
        assert!(!candidate_current(&invalid_retention));
        let mut current = expired.clone();
        current.retention_until = Some("2999-01-01".to_owned());
        assert!(candidate_current(&current));
        assert!(legal_actions_for(&current).contains(&Select));
        assert!(legal_actions_for(&current).contains(&ApplicationAction::Reschedule));
        let absent = detail(
            "applied",
            None,
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(candidate_current(&absent));
        assert!(legal_actions_for(&absent).contains(&Interview));
        let mut blocked_submit =
            detail("interview", None, Some(true), Some("user-1"), Some("user-1"));
        blocked_submit.candidate_status = Some("withdrawn".to_owned());
        assert!(!can_submit_proposal(&blocked_submit));
        let mut open_submit = blocked_submit.clone();
        open_submit.candidate_status = Some("active".to_owned());
        open_submit.retention_until = Some("2999-01-01".to_owned());
        assert!(can_submit_proposal(&open_submit));
        let mut blocked_review = detail(
            "interview",
            Some(proposal("submitted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        blocked_review.candidate_status = Some("withdrawn".to_owned());
        assert!(can_review_proposal(&blocked_review));
        assert!(!review_purchase_ok(&blocked_review, ProposalAction::Accept));
        assert!(review_purchase_ok(&blocked_review, ProposalAction::Reject));
        let mut open_review = blocked_review.clone();
        open_review.candidate_status = Some("active".to_owned());
        open_review.retention_until = Some("2999-01-01".to_owned());
        assert!(review_purchase_ok(&open_review, ProposalAction::Accept));
    }

    #[test]
    fn application_handoff_id_only_when_handoff_open() {
        let mut open = detail("accepted", None, Some(true), Some("user-1"), Some("user-1"));
        assert_eq!(application_handoff_id(&open), None);
        open.handoff = Some(HireHandoff {
            id: "hire1".to_owned(),
            offer_id: "offer1".to_owned(),
            candidate_id: "cand1".to_owned(),
            source_offer_version: 2,
            status: "open".to_owned(),
            created_at: 5,
        });
        assert_eq!(application_handoff_id(&open), Some("hire1"));
        open.handoff.as_mut().expect("handoff").id = "  ".to_owned();
        assert_eq!(application_handoff_id(&open), None);
    }

    fn buy(
        capability: &str,
        new_work: bool,
        settle_existing: bool,
    ) -> std::collections::BTreeMap<String, PrivacyPurchase> {
        std::collections::BTreeMap::from([(
            capability.to_owned(),
            PrivacyPurchase {
                new_work,
                settle_existing,
                history: true,
                revision: "rev-1".to_owned(),
            },
        )])
    }

    #[test]
    fn detail_purchase_gates_follow_capability_and_purpose() {
        let mut open = detail(
            "interview",
            None,
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(purchase_ok(&open, "recruit.applications", false));
        assert!(can_submit_proposal(&open));
        open.purchases = Some(buy("recruit.applications", false, true));
        assert!(!purchase_ok(&open, "recruit.applications", false));
        assert!(purchase_ok(&open, "recruit.applications", true));
        assert!(!can_submit_proposal(&open));
        assert!(!legal_actions_for(&open).contains(&ApplicationAction::Select));
        assert!(legal_actions_for(&open).contains(&ApplicationAction::Withdraw));
        open.purchases = Some(buy("recruit.offers", true, true));
        assert!(!can_submit_proposal(&open));
        assert!(legal_actions_for(&open).is_empty());
        let mut submitted = detail(
            "interview",
            Some(proposal("submitted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        submitted.purchases = Some(buy("recruit.applications", false, true));
        assert!(can_review_proposal(&submitted));
        assert!(!review_purchase_ok(&submitted, ProposalAction::Accept));
        assert!(review_purchase_ok(&submitted, ProposalAction::Reject));
        submitted.purchases = Some(buy("recruit.applications", false, false));
        assert!(!can_review_proposal(&submitted));
        let mut chosen = selected_detail(None);
        chosen.purchases = Some(buy("recruit.offers", false, true));
        assert!(!can_draft_offer(&chosen));
        let mut sent = selected_detail(Some(offer_row("sent", "user-1")));
        sent.purchases = Some(buy("recruit.offers", true, false));
        assert!(legal_offer_actions(&sent).is_empty());
        sent.purchases = Some(buy("recruit.offers", false, true));
        assert_eq!(
            legal_offer_actions(&sent),
            vec![
                OfferAction::Accept,
                OfferAction::Decline,
                OfferAction::Withdraw
            ]
        );
    }

    #[test]
    fn proposal_inputs_follow_owner_bounds() {
        assert_eq!(score_of("8750"), Some(8750));
        assert_eq!(score_of(" 0 "), Some(0));
        assert_eq!(score_of("10001"), None);
        assert_eq!(score_of("-1"), None);
        assert_eq!(score_of("87.5"), None);
        assert_eq!(score_label(8750), "87.50%");
        assert_eq!(score_label(5), "0.05%");
        assert!(proposal_ok("8750", "Strong interview evidence"));
        assert!(!proposal_ok("8750", "no"));
        assert!(!proposal_ok("10001", "Strong interview evidence"));
        assert!(review_ok("Panel agrees"));
        assert!(!review_ok("no"));
        assert_eq!(recommendation_of("hold"), Some(Recommendation::Hold));
        assert_eq!(recommendation_of("maybe"), None);
        assert_eq!(recommendation_label("reject"), "Reject");
    }

    #[test]
    fn history_and_handoff_lines_follow_owner_facts() {
        let event = ApplicationEvent {
            id: "talent-app-event-k2".to_owned(),
            application_id: Some("a1".to_owned()),
            version: 2,
            action: "interview".to_owned(),
            actor_id: "user-2".to_owned(),
            reason: "Panel scheduled for Tuesday".to_owned(),
            status: "interview".to_owned(),
            created_at: 1764100000000,
        };
        assert_eq!(
            application_event_line(&event),
            "Version 2 · interview · Panel scheduled for Tuesday"
        );
        let handoff = HireHandoff {
            id: "talent-hire-k3".to_owned(),
            offer_id: "talent-offer-1".to_owned(),
            candidate_id: "cand1".to_owned(),
            source_offer_version: 5,
            status: "open".to_owned(),
            created_at: 1764200000000,
        };
        assert_eq!(handoff_status_label("open"), "Open");
        assert_eq!(handoff_status_label("other"), "other");
        assert_eq!(handoff_line(&handoff), "Accepted offer version 5 · Open");
    }

    #[test]
    fn hire_handoff_queue_rows_follow_owner_facts() {
        let row = HireHandoffQueueRow {
            id: "hire1".to_owned(),
            offer_id: "offer1".to_owned(),
            application_id: "app1".to_owned(),
            candidate_id: "cand1".to_owned(),
            candidate_version: 3,
            offer_version: 4,
            currency: "THB".to_owned(),
            base_amount_minor: 6500000,
            start_date: "2027-03-01".to_owned(),
            job_title: "Engineer".to_owned(),
            legal_name: "Jane Doe".to_owned(),
            candidate_status: "accepted".to_owned(),
            consumed: false,
            created_at: 42,
        };
        let rendered = hire_handoff_row(&row);
        assert_eq!(rendered.id, "hire1");
        assert_eq!(rendered.title, "Jane Doe");
        assert_eq!(rendered.sub, "Engineer · Waiting for People");
        assert_eq!(rendered.amount, "THB 65000.00");
        let erased = HireHandoffQueueRow {
            candidate_status: "erased".to_owned(),
            ..row.clone()
        };
        let rendered = hire_handoff_row(&erased);
        assert_eq!(rendered.title, "Erased candidate");
        assert_eq!(rendered.sub, "Engineer · Waiting for People");
        assert_eq!(hire_handoff_rows(&[row]).len(), 1);
        assert_eq!(hire_handoff_consumed_label(true), "Consumed by People");
        assert_eq!(hire_handoff_consumed_label(false), "Waiting for People");
    }

    #[test]
    fn hire_handoff_and_privacy_section_gates_allow_overview_only() {
        for gate in [
            hire_handoff_record_section_ok as fn(&str) -> bool,
            candidate_privacy_record_section_ok,
        ] {
            assert!(gate(""));
            assert!(gate("overview"));
            assert!(!gate("history"));
            assert!(!gate("Overview"));
            assert!(!gate(" overview"));
        }
    }

    #[test]
    fn application_record_section_allows_overview_only() {
        assert!(application_record_section_ok(""));
        assert!(application_record_section_ok("overview"));
        assert!(!application_record_section_ok("history"));
        assert!(!application_record_section_ok("documents"));
        assert!(!application_record_section_ok("profile"));
        assert!(!application_record_section_ok("Overview"));
        assert!(!application_record_section_ok(" overview"));
    }

    #[test]
    fn application_record_forbidden_fails_closed_without_retry() {
        use super::View;
        use crate::port::RecruitError;
        assert!(application_record_section_ok("overview"));
        assert!(application_record_section_ok(""));
        assert!(!application_record_section_ok("history"));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            application_view(true, Some(&failed), Some("a1")),
            View::Wait
        ));
        match application_view(false, Some(&failed), Some("a1")) {
            View::Fail(error) => {
                assert_eq!(*error, RecruitError::Forbidden);
                let line = super::error_line(error);
                assert!(line.contains("Access denied"), "{line}");
                assert!(!line.contains("Sign-in required"), "{line}");
                assert!(!super::retryable(error));
            }
            View::Ready(_) => panic!("forbidden application must not render record"),
            View::Wait => panic!("settled forbidden application must not wait"),
        }
    }

    #[test]
    fn application_doc_context_denied_hides_panels_without_retry() {
        use crate::port::RecruitError;
        let ctx = doc_context();
        let ready = Ok(Some(ctx.clone()));
        assert_eq!(
            application_doc_context(false, false, Some(&ready)),
            Some(ctx.clone())
        );
        assert_eq!(
            application_doc_context_error(false, false, Some(&ready)),
            None
        );
        let denied = Err(RecruitError::Forbidden);
        assert_eq!(application_doc_context(false, false, Some(&denied)), None);
        assert_eq!(
            application_doc_context_error(false, false, Some(&denied)),
            None
        );
        let unavailable = Err(RecruitError::Unavailable("down".to_owned()));
        assert_eq!(
            application_doc_context(false, false, Some(&unavailable)),
            None
        );
        let error = application_doc_context_error(false, false, Some(&unavailable))
            .expect("unavailable document context must surface for retry");
        assert!(super::retryable(&error));
        let expired = Err(RecruitError::Unauthorized);
        assert!(application_doc_context_error(false, false, Some(&expired)).is_some());
        for error in [
            RecruitError::NotFound,
            RecruitError::Conflict("stale".to_owned()),
            RecruitError::Invalid("bad".to_owned()),
        ] {
            let failed = Err(error.clone());
            assert_eq!(application_doc_context(false, false, Some(&failed)), None);
            assert_eq!(
                application_doc_context_error(false, false, Some(&failed)),
                Some(error.clone())
            );
            assert!(!super::retryable(&error));
        }
        assert_eq!(
            application_doc_context_error(true, false, Some(&unavailable)),
            None
        );
        assert_eq!(
            application_doc_context_error(false, true, Some(&unavailable)),
            None
        );
        assert_eq!(application_doc_context(true, false, Some(&ready)), None);
        assert_eq!(application_doc_context(false, true, Some(&ready)), None);
    }

    fn next_steps_follow_pipeline() {
        assert_eq!(next_step("applied"), Some("Schedule interview"));
        assert_eq!(next_step("interview"), Some("Record proposal"));
        assert_eq!(next_step("selected"), Some("Complete offer"));
        assert_eq!(next_step("offered"), Some("Complete offer"));
        assert_eq!(next_step("accepted"), Some("Hired"));
        assert_eq!(next_step("rejected"), None);
        assert_eq!(next_step("withdrawn"), None);
    }

    fn offer_row(status: &str, created_by: &str) -> Offer {
        Offer {
            id: "talent-offer-1".to_owned(),
            application_id: Some("a1".to_owned()),
            application_version: 4,
            currency: "THB".to_owned(),
            base_amount_minor: 4500050,
            start_date: "2026-11-25".to_owned(),
            expires_on: "2026-12-01".to_owned(),
            terms: "Twelve-month contract".to_owned(),
            status: status.to_owned(),
            created_by: Some(created_by.to_owned()),
            approved_by: None,
            accepted_evidence: None,
            version: 2,
        }
    }

    fn selected_detail(offer: Option<Offer>) -> ApplicationDetail {
        let mut detail = detail(
            "selected",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        detail.offer = offer;
        detail
    }

    #[test]
    fn offer_gates_fail_closed_without_proven_facts() {
        assert!(can_draft_offer(&selected_detail(None)));
        assert!(!can_draft_offer(&selected_detail(Some(offer_row(
            "draft", "user-1"
        )))));
        let interview = detail(
            "interview",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(!can_draft_offer(&interview));
        let submitted = detail(
            "selected",
            Some(proposal("submitted", "user-1")),
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(!can_draft_offer(&submitted));
        let mut read_only = selected_detail(None);
        read_only.can_write = Some(false);
        assert!(!can_draft_offer(&read_only));
        assert!(legal_offer_actions(&selected_detail(None)).is_empty());
        assert_eq!(
            legal_offer_actions(&selected_detail(Some(offer_row("draft", "user-1")))),
            vec![OfferAction::Approve, OfferAction::Withdraw]
        );
        assert_eq!(
            legal_offer_actions(&selected_detail(Some(offer_row("draft", "user-2")))),
            vec![OfferAction::Withdraw]
        );
        let mut no_review = selected_detail(Some(offer_row("draft", "user-1")));
        no_review.can_review = Some(false);
        assert_eq!(legal_offer_actions(&no_review), vec![OfferAction::Withdraw]);
        assert_eq!(
            legal_offer_actions(&selected_detail(Some(offer_row("approved", "user-1")))),
            vec![OfferAction::Send, OfferAction::Withdraw]
        );
        assert_eq!(
            legal_offer_actions(&selected_detail(Some(offer_row("sent", "user-1")))),
            vec![
                OfferAction::Accept,
                OfferAction::Decline,
                OfferAction::Withdraw
            ]
        );
        assert!(
            legal_offer_actions(&selected_detail(Some(offer_row("accepted", "user-1")))).is_empty()
        );
        assert!(
            legal_offer_actions(&selected_detail(Some(offer_row("withdrawn", "user-1"))))
                .is_empty()
        );
        let mut read_only_offer = selected_detail(Some(offer_row("sent", "user-1")));
        read_only_offer.can_write = Some(false);
        assert!(legal_offer_actions(&read_only_offer).is_empty());
    }

    #[test]
    fn offer_inputs_follow_owner_bounds() {
        assert_eq!(amount_minor_of("45000.50"), Some(4500050));
        assert_eq!(amount_minor_of("45000"), Some(4500000));
        assert_eq!(amount_minor_of("45000.5"), Some(4500050));
        assert_eq!(amount_minor_of("0.05"), Some(5));
        assert_eq!(amount_minor_of("45.005"), None);
        assert_eq!(amount_minor_of("-1"), None);
        assert_eq!(amount_minor_of(""), None);
        assert_eq!(amount_minor_of("90000000000000.01"), None);
        assert_eq!(currency_of(" thb "), Some("THB".to_owned()));
        assert_eq!(currency_of("TH"), None);
        assert_eq!(currency_of("T1B"), None);
        assert!(date_ok("2028-02-29"));
        assert!(!date_ok("2026-02-29"));
        assert!(!date_ok("2026-13-01"));
        assert!(!date_ok("2026-1-01"));
        assert!(offer_draft_ok(
            "THB",
            "45000.50",
            "2026-11-25",
            "2026-12-01",
            "Twelve-month contract"
        ));
        assert!(!offer_draft_ok(
            "THB",
            "45000.50",
            "2026-12-01",
            "2026-11-25",
            "Twelve-month contract"
        ));
        assert!(!offer_draft_ok(
            "THB",
            "bad",
            "2026-11-25",
            "2026-12-01",
            "Twelve-month contract"
        ));
        assert!(!offer_draft_ok(
            "THB",
            "45000.50",
            "2026-11-25",
            "2026-12-01",
            "no"
        ));
        assert!(offer_change_ok(
            OfferAction::Accept,
            "Candidate accepted it",
            "Signed letter received"
        ));
        assert!(!offer_change_ok(
            OfferAction::Accept,
            "Candidate accepted it",
            ""
        ));
        assert!(!offer_change_ok(
            OfferAction::Accept,
            "no",
            "Signed letter received"
        ));
        assert!(offer_change_ok(
            OfferAction::Send,
            "Send the approved offer",
            ""
        ));
        assert_eq!(amount_label(4500050, "THB"), "THB 45000.50");
        assert_eq!(amount_label(5, "THB"), "THB 0.05");
        assert_eq!(offer_status_label("sent"), "Sent");
        assert_eq!(offer_action_label(OfferAction::Accept), "Accept offer");
        assert_eq!(offer_action_label(OfferAction::Approve), "Approve offer");
    }

    #[test]
    fn requisition_inputs_follow_owner_bounds() {
        assert_eq!(openings_of("1"), Some(1));
        assert_eq!(openings_of(" 1000 "), Some(1000));
        assert_eq!(openings_of("0"), None);
        assert_eq!(openings_of("1001"), None);
        assert_eq!(openings_of("two"), None);
        assert_eq!(openings_of("1.5"), None);
        assert!(requisition_draft_ok(
            "Service specialist",
            "2",
            "2026-11-01",
            "Serve customer cases."
        ));
        assert!(!requisition_draft_ok(
            "A",
            "2",
            "2026-11-01",
            "Serve customer cases."
        ));
        assert!(!requisition_draft_ok(
            "Service specialist",
            "0",
            "2026-11-01",
            "Serve customer cases."
        ));
        assert!(!requisition_draft_ok(
            "Service specialist",
            "2",
            "2026-02-29",
            "Serve customer cases."
        ));
        assert!(!requisition_draft_ok(
            "Service specialist",
            "2",
            "2026-11-01",
            "No"
        ));
        assert!(!requisition_draft_ok(
            "Bad\ttitle",
            "2",
            "2026-11-01",
            "Serve customer cases."
        ));
        assert_eq!(requisition_status_label("draft"), "Draft");
        assert_eq!(requisition_status_label("open"), "Open");
        assert_eq!(requisition_status_label("cancelled"), "Cancelled");
        let key = requisition_create_key().expect("requisition create key");
        assert!(key.starts_with("rec-requisition-"));
        assert!((8..=180).contains(&key.len()));
    }

    fn req(
        state: &str,
        approve: Option<bool>,
        open: Option<bool>,
        close: Option<bool>,
        cancel: Option<bool>,
    ) -> Requisition {
        Requisition {
            id: "req1".to_owned(),
            title: "Engineer".to_owned(),
            openings: 2,
            starts: "2027-01-15".to_owned(),
            state: state.to_owned(),
            version: 2,
            created_by: Some("user-1".to_owned()),
            can_approve: approve,
            can_reject: approve,
            can_open: open,
            can_close: close,
            can_cancel: cancel,
        }
    }

    #[test]
    fn requisition_actions_follow_status_and_server_flags() {
        assert_eq!(
            legal_requisition_actions(&req(
                "draft",
                Some(true),
                Some(false),
                Some(false),
                Some(true)
            )),
            vec![
                RequisitionAction::Approve,
                RequisitionAction::Reject,
                RequisitionAction::Cancel
            ]
        );
        assert_eq!(
            legal_requisition_actions(&req(
                "draft",
                Some(false),
                Some(false),
                Some(false),
                Some(true)
            )),
            vec![RequisitionAction::Cancel]
        );
        assert_eq!(
            legal_requisition_actions(&req(
                "approved",
                Some(false),
                Some(true),
                Some(false),
                Some(false)
            )),
            vec![RequisitionAction::Open]
        );
        assert_eq!(
            legal_requisition_actions(&req(
                "open",
                Some(false),
                Some(false),
                Some(true),
                Some(false)
            )),
            vec![RequisitionAction::Close]
        );
        for state in ["rejected", "closed", "cancelled"] {
            assert!(
                legal_requisition_actions(&req(
                    state,
                    Some(true),
                    Some(true),
                    Some(true),
                    Some(true)
                ))
                .is_empty(),
                "{state}"
            );
        }
        assert!(legal_requisition_actions(&req("draft", None, None, None, None)).is_empty());
        assert!(legal_requisition_actions(&req("approved", None, None, None, None)).is_empty());
        assert!(legal_requisition_actions(&req("open", None, None, None, None)).is_empty());
        assert_eq!(
            requisition_action_label(RequisitionAction::Approve),
            "Approve requisition"
        );
        assert_eq!(
            requisition_action_label(RequisitionAction::Cancel),
            "Cancel requisition"
        );
        let key = requisition_change_key().expect("requisition change key");
        assert!(key.starts_with("rec-requisition-change-"));
        assert!((8..=180).contains(&key.len()));
    }

    #[test]
    fn held_intents_lock_only_while_pending_or_uncertain() {
        use crate::port::RecruitError;
        let lost = RecruitError::Unavailable("lost".into());
        let denied = RecruitError::Unauthorized;
        let forbidden = RecruitError::Forbidden;
        let conflict = RecruitError::Conflict("moved".into());
        let invalid = RecruitError::Invalid("bad".into());
        assert!(super::held_locked(true, true, None));
        assert!(super::held_locked(true, false, Some(&lost)));
        assert!(super::held_locked(true, false, Some(&denied)));
        assert!(!super::held_locked(true, false, Some(&forbidden)));
        assert!(!super::held_locked(true, false, Some(&conflict)));
        assert!(!super::held_locked(true, false, Some(&invalid)));
        assert!(!super::held_locked(true, false, None));
        assert!(!super::held_locked(false, true, Some(&lost)));
        assert!(super::held_uncertain(true, Some(&lost)));
        assert!(!super::held_uncertain(true, Some(&forbidden)));
        assert!(!super::held_uncertain(true, Some(&conflict)));
        assert!(!super::held_uncertain(false, Some(&lost)));
    }

    #[test]
    fn document_held_pairs_each_draft_with_its_own_error() {
        use crate::port::RecruitError;
        let lost = RecruitError::Unavailable("confirmation could not be read".into());
        let expired = RecruitError::Unauthorized;
        let forbidden = RecruitError::Forbidden;
        let conflict = RecruitError::Conflict("moved".into());
        assert!(super::document_held(true, Some(&lost), false, None));
        assert!(super::document_held(false, None, true, Some(&lost)));
        assert!(super::document_held(true, None, true, Some(&lost)));
        assert!(super::document_held(true, Some(&lost), true, None));
        assert!(super::document_held(true, Some(&expired), false, None));
        assert!(super::document_held(false, None, true, Some(&expired)));
        assert!(!super::document_held(true, None, true, None));
        assert!(!super::document_held(true, Some(&forbidden), false, None));
        assert!(!super::document_held(false, None, true, Some(&forbidden)));
        assert!(!super::document_held(true, Some(&conflict), true, None));
        assert!(!super::document_held(false, Some(&lost), false, None));
        assert!(!super::document_held(false, None, false, Some(&lost)));
    }

    #[test]
    fn forbidden_error_reads_as_denied_but_is_not_retryable_or_held() {
        use crate::port::RecruitError;
        let forbidden = RecruitError::Forbidden;
        assert!(!super::retryable(&forbidden));
        assert!(!super::held_uncertain(true, Some(&forbidden)));
        assert!(!super::held_locked(true, false, Some(&forbidden)));
        let line = super::error_line(&forbidden);
        assert!(line.contains("Access denied"), "{line}");
        assert!(!line.contains("Sign-in required"), "{line}");
        assert_ne!(line, super::error_line(&RecruitError::Unauthorized));
        assert_eq!(forbidden.to_string(), "forbidden");
        assert!(super::retryable(&RecruitError::Unauthorized));
    }

    #[test]
    fn embedded_home_handoff_denial_hides_failure_but_dedicated_view_stays_denied() {
        use super::View;
        use crate::port::RecruitError;
        assert!(embedded_handoff_denied(Some(&RecruitError::Forbidden)));
        assert!(!embedded_handoff_denied(Some(&RecruitError::Unauthorized)));
        assert!(!embedded_handoff_denied(Some(&RecruitError::Unavailable(
            "lost".into()
        ))));
        assert!(!embedded_handoff_denied(Some(&RecruitError::Conflict(
            "moved".into()
        ))));
        assert!(!embedded_handoff_denied(Some(&RecruitError::Invalid(
            "bad".into()
        ))));
        assert!(!embedded_handoff_denied(None));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            hire_handoff_view(false, Some(&failed), Some("hand-1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
    }

    #[test]
    fn read_error_surfaces_home_failures_for_recovery_or_denial() {
        use crate::port::{RecruitError, RequisitionPage};
        let waiting: Option<Result<RequisitionPage, RecruitError>> = None;
        assert!(super::read_error(waiting.as_ref()).is_none());
        let ready: Option<Result<RequisitionPage, RecruitError>> =
            Some(Ok(RequisitionPage { items: Vec::new() }));
        assert!(super::read_error(ready.as_ref()).is_none());
        let expired: Option<Result<RequisitionPage, RecruitError>> =
            Some(Err(RecruitError::Unauthorized));
        let expired_error = super::read_error(expired.as_ref()).expect("failed read");
        assert!(super::retryable(&expired_error));
        let lost: Option<Result<RequisitionPage, RecruitError>> =
            Some(Err(RecruitError::Unavailable("lost".into())));
        let lost_error = super::read_error(lost.as_ref()).expect("failed read");
        assert!(super::retryable(&lost_error));
        let denied: Option<Result<RequisitionPage, RecruitError>> =
            Some(Err(RecruitError::Forbidden));
        let denied_error = super::read_error(denied.as_ref()).expect("failed read");
        assert!(!super::retryable(&denied_error));
        let line = super::error_line(&denied_error);
        assert!(line.contains("Access denied"), "{line}");
        assert!(!line.contains("Sign-in required"), "{line}");
    }

    #[test]
    fn home_entry_denial_blocks_workspace_and_unavailable_is_retryable() {
        use crate::port::{RecruitError, Workspace};
        let waiting: Option<Result<Workspace, RecruitError>> = None;
        assert!(super::entry_error(waiting.as_ref()).is_none());
        let opened: Option<Result<Workspace, RecruitError>> = Some(Ok(Workspace {
            requisitions: Vec::new(),
            candidates: Vec::new(),
            people: Vec::new(),
            can_write: None,
            purchases_present: false,
            candidate_new_work: false,
            application_new_work: false,
        }));
        assert!(super::entry_error(opened.as_ref()).is_none());
        let expired: Option<Result<Workspace, RecruitError>> =
            Some(Err(RecruitError::Unauthorized));
        let expired_error = super::entry_error(expired.as_ref()).expect("entry denied");
        assert!(super::retryable(&expired_error));
        let expired_line = super::error_line(&expired_error);
        assert!(expired_line.contains("Sign-in required"), "{expired_line}");
        assert!(!expired_line.contains("Access denied"), "{expired_line}");
        let denied: Option<Result<Workspace, RecruitError>> =
            Some(Err(RecruitError::Forbidden));
        let denied_error = super::entry_error(denied.as_ref()).expect("entry denied");
        assert!(!super::retryable(&denied_error));
        let denied_line = super::error_line(&denied_error);
        assert!(denied_line.contains("Access denied"), "{denied_line}");
        assert!(!denied_line.contains("Sign-in required"), "{denied_line}");
        let lost: Option<Result<Workspace, RecruitError>> =
            Some(Err(RecruitError::Unavailable("down".into())));
        let lost_error = super::entry_error(lost.as_ref()).expect("entry failed");
        assert!(super::retryable(&lost_error));
        assert_eq!(super::error_line(&lost_error), "down");
    }

    #[test]
    fn home_workspace_failure_blocks_home_on_any_entry_error() {
        use crate::port::{RecruitError, Workspace};
        assert!(!super::entry_blocked(None));
        let opened: Option<Result<Workspace, RecruitError>> = Some(Ok(Workspace {
            requisitions: Vec::new(),
            candidates: Vec::new(),
            people: Vec::new(),
            can_write: None,
            purchases_present: false,
            candidate_new_work: false,
            application_new_work: false,
        }));
        assert!(!super::entry_blocked(super::entry_error(opened.as_ref()).as_ref()));
        let expired = RecruitError::Unauthorized;
        assert!(super::entry_blocked(Some(&expired)));
        assert!(super::retryable(&expired));
        assert!(super::error_line(&expired).contains("Sign-in required"));
        let denied = RecruitError::Forbidden;
        assert!(super::entry_blocked(Some(&denied)));
        assert!(!super::retryable(&denied));
        assert!(super::error_line(&denied).contains("Access denied"));
        let lost = RecruitError::Unavailable("down".into());
        assert!(super::entry_blocked(Some(&lost)));
        assert!(super::retryable(&lost));
        let invalid = RecruitError::Invalid("bad".into());
        assert!(super::entry_blocked(Some(&invalid)));
        assert_eq!(super::error_line(&invalid), "bad");
        let missing = RecruitError::NotFound;
        assert!(super::entry_blocked(Some(&missing)));
        assert_eq!(super::error_line(&missing), "That record was not found.");
    }

    #[test]
    fn home_application_rows_mask_erased_candidates_and_label_stages() {
        use crate::port::{
            Application, ApplicationPage, Candidate, ERASED_CANDIDATE_LABEL as LABEL,
        };
        let page = ApplicationPage {
            items: vec![
                Application {
                    id: "app1".to_owned(),
                    title: "Engineer".to_owned(),
                    candidate: LABEL.to_owned(),
                    state: "interview".to_owned(),
                },
                Application {
                    id: "app2".to_owned(),
                    title: "Designer".to_owned(),
                    candidate: "Jane Doe".to_owned(),
                    state: "applied".to_owned(),
                },
                Application {
                    id: "app3".to_owned(),
                    title: "Engineer".to_owned(),
                    candidate: LABEL.to_owned(),
                    state: "rejected".to_owned(),
                },
            ],
        };
        let candidates = vec![
            Candidate {
                id: "cand1".to_owned(),
                name: "Jane Doe".to_owned(),
                email: "jane.doe@example.com".to_owned(),
                phone: None,
                retention_until: "2028-01-01".to_owned(),
                status: "erased".to_owned(),
                version: 3,
                updated_at: 5,
            },
            Candidate {
                id: "cand2".to_owned(),
                name: "John Smith".to_owned(),
                email: "john@example.test".to_owned(),
                phone: None,
                retention_until: "2028-01-01".to_owned(),
                status: "active".to_owned(),
                version: 1,
                updated_at: 5,
            },
        ];
        assert_eq!(super::candidate_rows(&candidates)[0].title, LABEL);
        let rows = super::home_application_rows(&page);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "app1");
        assert_eq!(rows[0].title, "Engineer");
        assert_eq!(rows[0].sub, LABEL);
        assert_eq!(rows[0].amount, "Interview");
        assert_eq!(rows[1].sub, "Jane Doe");
        assert_eq!(rows[1].amount, "Applied");
        assert_eq!(rows[2].sub, LABEL);
        assert_eq!(rows[2].amount, "Rejected");
        assert_eq!(super::home_application_candidate(&page.items[1]), "Jane Doe");
        assert_eq!(super::home_application_candidate(&page.items[2]), LABEL);
    }

    #[test]
    fn conflict_blocks_submit_until_refresh() {
        use crate::port::RecruitError;
        assert!(super::conflict_blocked(Some(&RecruitError::Conflict(
            "moved".into()
        ))));
        assert!(!super::conflict_blocked(Some(&RecruitError::Invalid(
            "bad".into()
        ))));
        assert!(!super::conflict_blocked(Some(&RecruitError::Forbidden)));
        assert!(!super::conflict_blocked(Some(&RecruitError::Unavailable(
            "lost".into()
        ))));
        assert!(!super::conflict_blocked(None));
    }

    #[test]
    fn held_without_error_blocks_a_second_submit() {
        use crate::port::RecruitError;
        assert!(super::held_without_error(true, None));
        assert!(!super::held_without_error(
            true,
            Some(&RecruitError::Conflict("moved".into()))
        ));
        assert!(!super::held_without_error(
            true,
            Some(&RecruitError::Invalid("bad".into()))
        ));
        assert!(!super::held_without_error(
            true,
            Some(&RecruitError::Unavailable("lost".into()))
        ));
        assert!(!super::held_without_error(false, None));
    }

    #[test]
    fn pending_hides_stale_result_until_settled() {
        use crate::port::RecruitError;
        let stale = Some(RecruitError::Forbidden);
        assert_eq!(super::hide_pending(true, stale.clone()), None);
        assert_eq!(super::hide_pending(false, stale.clone()), stale);
        let flight = super::hide_pending(true, Some(RecruitError::Forbidden));
        assert!(super::held_locked(true, true, flight.as_ref()));
        assert!(super::held_without_error(true, flight.as_ref()));
        let settled = super::hide_pending(false, Some(RecruitError::Forbidden));
        assert!(!super::held_locked(true, false, settled.as_ref()));
        let lost = super::hide_pending(false, Some(RecruitError::Unavailable("lost".into())));
        assert!(super::held_locked(true, false, lost.as_ref()));
        assert!(super::held_uncertain(true, lost.as_ref()));
    }

    #[test]
    fn reject_hidden_without_both_parties_present_and_unequal() {
        for (actor, created) in [
            (None, Some("user-1")),
            (Some("user-1"), None),
            (None, None),
            (Some(""), Some("user-1")),
            (Some("user-1"), Some("")),
            (Some("user-1"), Some("user-1")),
        ] {
            let mut seen = detail("applied", None, Some(true), actor, Some("user-1"));
            seen.created_by = created.map(str::to_owned);
            assert!(!can_reject(&seen), "actor: {actor:?} created: {created:?}");
            assert!(
                !legal_actions_for(&seen).contains(&ApplicationAction::Reject),
                "actor: {actor:?} created: {created:?}"
            );
        }
        let mut theirs = detail("applied", None, Some(true), Some("user-2"), Some("user-1"));
        theirs.created_by = Some("user-1".to_owned());
        assert!(can_reject(&theirs));
        assert!(legal_actions_for(&theirs).contains(&ApplicationAction::Reject));
    }

    #[test]
    fn change_submit_rechecks_write_legal_action_and_input() {
        let mut seen = detail("applied", None, Some(true), Some("user-2"), Some("user-1"));
        seen.created_by = Some("user-1".to_owned());
        seen.owners = vec![Owner {
            id: "user-2".to_owned(),
            name: "Recruiter".to_owned(),
        }];
        assert!(super::change_submit_ok(
            &seen,
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            "1800003600000",
            "1800007200000"
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Interview,
            "no",
            "",
            "1800003600000",
            "1800007200000"
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Select,
            "Ready to talk",
            "",
            "",
            ""
        ));
        let mut read_only = seen.clone();
        read_only.can_write = Some(false);
        assert!(!super::change_submit_ok(
            &read_only,
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            "1800003600000",
            "1800007200000"
        ));
        let mut unknown_write = seen.clone();
        unknown_write.can_write = None;
        assert!(!super::change_submit_ok(
            &unknown_write,
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            "1800003600000",
            "1800007200000"
        ));
        let mut ineligible = seen.clone();
        ineligible.owner_eligible = Some(false);
        assert!(super::change_submit_ok(
            &ineligible,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            "",
            ""
        ));
        assert!(!super::change_submit_ok(
            &ineligible,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-9",
            "",
            ""
        ));
        assert!(super::change_submit_ok(
            &seen,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            "",
            ""
        ));
    }

    fn handoff_detail(id: &str) -> HireHandoffDetail {
        HireHandoffDetail {
            id: id.to_owned(),
            company_id: "co1".to_owned(),
            branch_id: "br1".to_owned(),
            department_id: None,
            offer_id: "off1".to_owned(),
            offer_version: 2,
            offer_status: "accepted".to_owned(),
            source_offer_version: 2,
            application_id: "app1".to_owned(),
            candidate_id: "cand1".to_owned(),
            candidate_version: 3,
            candidate_status: "selected".to_owned(),
            retention_until: "2028-01-01".to_owned(),
            legal_name: "Jane Doe".to_owned(),
            email: "jane@example.com".to_owned(),
            phone: Some("0812345678".to_owned()),
            consent_evidence: "consent-1".to_owned(),
            accepted_evidence: None,
            currency: "THB".to_owned(),
            base_amount_minor: 100,
            start_date: "2027-01-04".to_owned(),
            job_title: "Engineer".to_owned(),
            status: "open".to_owned(),
            created_at: 1,
        }
    }

    #[test]
    fn hire_handoff_view_hides_pending_and_stale_detail() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(handoff_detail("hand-1")));
        let stale = Ok(Some(handoff_detail("hand-2")));
        assert!(matches!(
            hire_handoff_view(true, Some(&matching), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_handoff_view(true, Some(&Ok(None)), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_handoff_view(false, Some(&stale), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_handoff_view(false, Some(&matching), None),
            View::Wait
        ));
        match hire_handoff_view(false, Some(&matching), Some("hand-1")) {
            View::Ready(Some(detail)) => assert_eq!(detail.id, "hand-1"),
            View::Ready(None) => panic!("matching detail must be ready"),
            View::Wait => panic!("matching detail must not wait"),
            View::Fail(_) => panic!("matching detail must not fail"),
        }
        assert!(matches!(
            hire_handoff_view(false, Some(&Ok(None)), Some("hand-9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            hire_handoff_view(false, Some(&failed), Some("hand-1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            hire_handoff_view(false, None, Some("hand-1")),
            View::Wait
        ));
    }

    fn candidate_row_for(id: &str) -> Candidate {
        Candidate {
            id: id.to_owned(),
            name: "Jane Doe".to_owned(),
            email: "jane@example.com".to_owned(),
            phone: Some("0812345678".to_owned()),
            retention_until: "2028-01-01".to_owned(),
            status: "active".to_owned(),
            version: 3,
            updated_at: 5,
        }
    }

    #[test]
    fn candidate_record_section_ok_accepts_empty_and_overview_only() {
        assert!(super::candidate_record_section_ok(""));
        assert!(super::candidate_record_section_ok("overview"));
        assert!(!super::candidate_record_section_ok("history"));
        assert!(!super::candidate_record_section_ok("Overview"));
    }

    #[test]
    fn candidate_record_section_default_slot_is_index_overview_only() {
        assert!(super::candidate_record_section_is_index("overview"));
        assert!(super::candidate_record_section_is_index(""));
        assert!(!super::candidate_record_section_is_index("history"));
        assert!(!super::candidate_record_section_is_index("documents"));
        assert!(!super::candidate_record_section_is_index("Overview"));
    }

    #[test]
    fn candidate_view_hides_pending_and_stale_candidate() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(candidate_row_for("cand1")));
        let stale = Ok(Some(candidate_row_for("cand2")));
        assert!(matches!(
            candidate_view(true, Some(&matching), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(true, Some(&Ok(None)), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(false, Some(&stale), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(false, Some(&matching), None),
            View::Wait
        ));
        match candidate_view(false, Some(&matching), Some("cand1")) {
            View::Ready(Some(candidate)) => assert_eq!(candidate.id, "cand1"),
            View::Ready(None) => panic!("matching candidate must be ready"),
            View::Wait => panic!("matching candidate must not wait"),
            View::Fail(_) => panic!("matching candidate must not fail"),
        }
        assert!(matches!(
            candidate_view(false, Some(&Ok(None)), Some("cand9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            candidate_view(false, Some(&failed), Some("cand1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            candidate_view(false, None, Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(true, Some(&matching), None),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(false, Some(&failed), None),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            candidate_view(true, Some(&failed), Some("cand1")),
            View::Wait
        ));
    }

    #[test]
    fn requisition_view_hides_pending_and_stale_requisition() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(req("open", Some(true), Some(true), Some(true), Some(true))));
        let mut stale_req = req("open", Some(true), Some(true), Some(true), Some(true));
        stale_req.id = "req2".to_owned();
        let stale = Ok(Some(stale_req));
        assert!(matches!(
            requisition_view(true, Some(&matching), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(true, Some(&Ok(None)), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(false, Some(&stale), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(false, Some(&matching), None),
            View::Wait
        ));
        match requisition_view(false, Some(&matching), Some("req1")) {
            View::Ready(Some(req)) => assert_eq!(req.id, "req1"),
            View::Ready(None) => panic!("matching requisition must be ready"),
            View::Wait => panic!("matching requisition must not wait"),
            View::Fail(_) => panic!("matching requisition must not fail"),
        }
        assert!(matches!(
            requisition_view(false, Some(&Ok(None)), Some("req9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            requisition_view(false, Some(&failed), Some("req1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            requisition_view(false, None, Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(true, Some(&matching), None),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(false, Some(&failed), None),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            requisition_view(true, Some(&failed), Some("req1")),
            View::Wait
        ));
    }

    #[test]
    fn requisition_detail_view_hides_pending_and_stale_and_surfaces_denial() {
        use super::View;
        use crate::port::{RecruitError, RequisitionDetail};
        let detail = |id: &str| RequisitionDetail {
            requisition: Requisition {
                id: id.to_owned(),
                ..req("open", Some(true), Some(true), Some(true), Some(true))
            },
            events: Vec::new(),
        };
        let matching = Ok(Some(detail("req1")));
        let stale = Ok(Some(detail("req2")));
        assert!(matches!(
            super::requisition_detail_view(true, Some(&matching), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            super::requisition_detail_view(false, Some(&stale), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            super::requisition_detail_view(false, Some(&matching), None),
            View::Wait
        ));
        match super::requisition_detail_view(false, Some(&matching), Some("req1")) {
            View::Ready(Some(found)) => assert_eq!(found.requisition.id, "req1"),
            View::Ready(None) => panic!("matching requisition detail must be ready"),
            View::Wait => panic!("matching requisition detail must not wait"),
            View::Fail(_) => panic!("matching requisition detail must not fail"),
        }
        assert!(matches!(
            super::requisition_detail_view(false, Some(&Ok(None)), Some("req9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            super::requisition_detail_view(true, Some(&failed), Some("req1")),
            View::Wait
        ));
        match super::requisition_detail_view(false, Some(&failed), Some("req1")) {
            View::Fail(error) => {
                assert_eq!(*error, RecruitError::Forbidden);
                assert!(!super::retryable(error));
                let line = super::error_line(error);
                assert!(line.contains("Access denied"), "{line}");
                assert!(!line.contains("Sign-in required"), "{line}");
            }
            View::Ready(_) => panic!("denied requisition detail must fail"),
            View::Wait => panic!("denied requisition detail must not wait"),
        }
    }

    #[test]
    fn candidate_privacy_view_hides_pending_and_stale_privacy() {
        use super::View;
        use crate::port::RecruitError;
        let all = (Some(true), Some(true), Some(true), Some(true));
        let matching = Ok(Some(privacy("active", false, all, None)));
        let mut stale_privacy = privacy("active", false, all, None);
        stale_privacy.id = "cand2".to_owned();
        let stale = Ok(Some(stale_privacy));
        assert!(matches!(
            candidate_privacy_view(true, Some(&matching), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_privacy_view(true, Some(&matching), None),
            View::Wait
        ));
        assert!(matches!(
            candidate_privacy_view(false, Some(&stale), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_privacy_view(false, Some(&matching), None),
            View::Wait
        ));
        match candidate_privacy_view(false, Some(&matching), Some("cand1")) {
            View::Ready(Some(privacy)) => assert_eq!(privacy.id, "cand1"),
            View::Ready(None) => panic!("matching privacy must be ready"),
            View::Wait => panic!("matching privacy must not wait"),
            View::Fail(_) => panic!("matching privacy must not fail"),
        }
        assert!(matches!(
            candidate_privacy_view(false, Some(&Ok(None)), Some("cand9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            candidate_privacy_view(false, Some(&failed), None),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            candidate_privacy_view(true, Some(&failed), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_privacy_view(false, None, Some("cand1")),
            View::Wait
        ));
    }

    #[test]
    fn candidate_privacy_record_forbidden_fails_closed_without_retry() {
        use super::View;
        use crate::port::RecruitError;
        assert!(candidate_privacy_record_section_ok("overview"));
        assert!(candidate_privacy_record_section_ok(""));
        assert!(!candidate_privacy_record_section_ok("history"));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            candidate_privacy_view(true, Some(&failed), Some("cand1")),
            View::Wait
        ));
        match candidate_privacy_view(false, Some(&failed), Some("cand1")) {
            View::Fail(error) => {
                assert_eq!(*error, RecruitError::Forbidden);
                let line = super::error_line(error);
                assert!(line.contains("Access denied"), "{line}");
                assert!(!line.contains("Sign-in required"), "{line}");
                assert!(!super::retryable(error));
            }
            View::Ready(_) => panic!("forbidden privacy must not render record"),
            View::Wait => panic!("settled forbidden privacy must not wait"),
        }
    }

    #[test]
    fn application_view_hides_pending_and_stale_application() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(detail("applied", None, Some(true), None, None)));
        let mut stale_detail = detail("applied", None, Some(true), None, None);
        stale_detail.application.id = "a2".to_owned();
        let stale = Ok(Some(stale_detail));
        assert!(matches!(
            application_view(true, Some(&matching), Some("a1")),
            View::Wait
        ));
        assert!(matches!(
            application_view(false, Some(&stale), Some("a1")),
            View::Wait
        ));
        assert!(matches!(
            application_view(false, Some(&matching), None),
            View::Wait
        ));
        match application_view(false, Some(&matching), Some("a1")) {
            View::Ready(Some(found)) => assert_eq!(found.application.id, "a1"),
            View::Ready(None) => panic!("matching application must be ready"),
            View::Wait => panic!("matching application must not wait"),
            View::Fail(_) => panic!("matching application must not fail"),
        }
        assert!(matches!(
            application_view(false, Some(&Ok(None)), Some("a9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            application_view(false, Some(&failed), Some("a1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            application_view(true, Some(&matching), None),
            View::Wait
        ));
        assert!(matches!(
            application_view(false, Some(&failed), None),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            application_view(true, Some(&failed), Some("a1")),
            View::Wait
        ));
    }

    #[test]
    fn offer_state_scoped_to_current_selection() {
        let current = selected_detail(None);
        let mut stale = selected_detail(None);
        stale.application.id = "a2".to_owned();
        let draft = super::OfferCreateDraft {
            application_id: "a1".to_owned(),
            application_version: 4,
            currency: "THB".to_owned(),
            base_amount: "45000".to_owned(),
            start_date: "2027-01-04".to_owned(),
            expires_on: "2027-01-11".to_owned(),
            terms: "Twelve-month contract".to_owned(),
            key: "k1".to_owned(),
        };
        let receipt = super::OfferReceipt {
            id: "talent-offer-k1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            handoff_id: None,
        };
        assert_eq!(
            super::offer_saved_for(Some(&current), Some(&draft), &receipt),
            Some(receipt.clone())
        );
        assert_eq!(super::offer_saved_for(Some(&stale), Some(&draft), &receipt), None);
        assert_eq!(super::offer_saved_for(None, Some(&draft), &receipt), None);
        assert_eq!(
            super::offer_error_for(
                Some(&current),
                Some(&draft),
                &super::RecruitError::Forbidden
            ),
            Some(super::RecruitError::Forbidden)
        );
        assert_eq!(
            super::offer_error_for(
                Some(&stale),
                Some(&draft),
                &super::RecruitError::Forbidden
            ),
            None
        );
        assert_eq!(
            super::offer_error_for(None, Some(&draft), &super::RecruitError::Forbidden),
            None
        );
        let with_offer = selected_detail(Some(offer_row("draft", "user-1")));
        let mut other_offer = selected_detail(Some(offer_row("draft", "user-1")));
        other_offer.offer.as_mut().unwrap().id = "talent-offer-9".to_owned();
        let change = super::OfferChangeDraft {
            offer_id: "talent-offer-1".to_owned(),
            action: super::OfferAction::Approve,
            expected_version: 2,
            reason: "Ready".to_owned(),
            acceptance_evidence: None,
            key: "k2".to_owned(),
        };
        let change_receipt = super::OfferReceipt {
            id: "talent-offer-1".to_owned(),
            status: "approved".to_owned(),
            version: 3,
            handoff_id: None,
        };
        assert_eq!(
            super::offer_change_saved_for(Some(&with_offer), Some(&change), &change_receipt),
            Some(change_receipt.clone())
        );
        assert_eq!(
            super::offer_change_saved_for(Some(&other_offer), Some(&change), &change_receipt),
            None
        );
        assert_eq!(
            super::offer_change_saved_for(Some(&current), Some(&change), &change_receipt),
            None
        );
        assert_eq!(
            super::offer_change_error_for(
                Some(&with_offer),
                Some(&change),
                &super::RecruitError::Forbidden
            ),
            Some(super::RecruitError::Forbidden)
        );
        assert_eq!(
            super::offer_change_error_for(
                Some(&other_offer),
                Some(&change),
                &super::RecruitError::Forbidden
            ),
            None
        );
        assert_eq!(
            super::offer_change_error_for(
                None,
                Some(&change),
                &super::RecruitError::Forbidden
            ),
            None
        );
    }

    #[test]
    fn voluntary_reassign_needs_a_listed_owner() {
        let mut seen = detail("offered", None, Some(true), Some("user-2"), Some("user-1"));
        assert!(!legal_actions_for(&seen).contains(&ApplicationAction::Reassign));
        seen.owners = vec![Owner {
            id: "user-2".to_owned(),
            name: "Recruiter".to_owned(),
        }];
        assert!(legal_actions_for(&seen).contains(&ApplicationAction::Reassign));
        assert!(super::change_submit_ok(
            &seen,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            "",
            ""
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-9",
            "",
            ""
        ));
    }

    fn privacy(
        status: &str,
        hold: bool,
        flags: (Option<bool>, Option<bool>, Option<bool>, Option<bool>),
        purchase: Option<PrivacyPurchase>,
    ) -> CandidatePrivacy {
        CandidatePrivacy {
            id: "cand1".to_owned(),
            status: status.to_owned(),
            version: 3,
            retention_until: "2028-01-01".to_owned(),
            privacy_hold: hold,
            can_hold: flags.0,
            can_release: flags.1,
            can_withdraw: flags.2,
            can_erase: flags.3,
            history: Vec::new(),
            purchase,
        }
    }

    #[test]
    fn legal_privacy_actions_follow_role_state_and_package_gates() {
        use PrivacyAction::{Erase, Hold, Release, Withdraw};
        let all = (Some(true), Some(true), Some(true), Some(true));
        assert_eq!(
            legal_privacy_actions(&privacy("active", false, all, None)),
            vec![Hold, Withdraw]
        );
        assert_eq!(
            legal_privacy_actions(&privacy("active", true, all, None)),
            vec![Release, Withdraw]
        );
        assert_eq!(
            legal_privacy_actions(&privacy("withdrawn", false, all, None)),
            vec![Hold, Erase]
        );
        assert_eq!(
            legal_privacy_actions(&privacy("withdrawn", true, all, None)),
            vec![Release]
        );
        assert!(legal_privacy_actions(&privacy("erased", false, all, None)).is_empty());
        let none = (None, None, None, None);
        assert!(legal_privacy_actions(&privacy("active", false, none, None)).is_empty());
        let denied = (Some(false), Some(false), Some(false), Some(false));
        assert!(legal_privacy_actions(&privacy("active", false, denied, None)).is_empty());
        let settle_only = PrivacyPurchase {
            new_work: true,
            settle_existing: true,
            history: false,
            revision: "r1".to_owned(),
        };
        assert_eq!(
            legal_privacy_actions(&privacy("active", false, all, Some(settle_only))),
            vec![Withdraw]
        );
        let history_only = PrivacyPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
            revision: "r1".to_owned(),
        };
        assert_eq!(
            legal_privacy_actions(&privacy("active", false, all, Some(history_only))),
            vec![Hold]
        );
        let neither = PrivacyPurchase {
            new_work: true,
            settle_existing: false,
            history: false,
            revision: "r1".to_owned(),
        };
        assert!(legal_privacy_actions(&privacy("active", false, all, Some(neither))).is_empty());
    }

    #[test]
    fn privacy_labels_notes_and_reason_bounds() {
        use PrivacyAction::{Erase, Hold, Release, Withdraw};
        assert_eq!(privacy_status_label("active"), "Active");
        assert_eq!(privacy_status_label("withdrawn"), "Withdrawn");
        assert_eq!(privacy_status_label("erased"), "Erased");
        assert_eq!(privacy_status_label("custom"), "custom");
        assert_eq!(privacy_action_label(Hold), "Preserve candidate contact");
        assert_eq!(
            privacy_action_label(Release),
            "Release candidate preservation hold"
        );
        assert_eq!(privacy_action_label(Withdraw), "Withdraw recruitment processing");
        assert_eq!(
            privacy_action_label(Erase),
            "Independently erase withdrawn contact"
        );
        assert!(privacy_action_note(Erase).contains("erases recruitment contact"));
        assert!(privacy_action_note(Hold).contains("authorized obligation"));
        assert!(!privacy_ok("short"));
        assert!(!privacy_ok("1234567"));
        assert!(privacy_ok("12345678"));
        assert!(privacy_ok("  Independent privacy review  "));
        assert!(!privacy_ok(&"x".repeat(2001)));
        assert!(privacy_ok(&"x".repeat(2000)));
        let key = privacy_change_key().expect("privacy change key");
        assert!(key.starts_with("rec-privacy-change-"));
        assert!((8..=180).contains(&key.len()));
        let event = PrivacyEvent {
            id: "ev1".to_owned(),
            action: "hold".to_owned(),
            candidate_version: 2,
            created_at: 1760000000000,
        };
        assert_eq!(
            privacy_event_line(&event),
            "Revision 2 · Preserve candidate contact · 2025-10-09T08:53:20.000Z"
        );
        let unknown = PrivacyEvent {
            action: String::new(),
            ..event
        };
        assert!(privacy_event_line(&unknown).contains("Privacy decision"));
    }

    #[test]
    fn privacy_event_time_is_iso_utc_milliseconds() {
        assert_eq!(super::privacy_time_label(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            super::privacy_time_label(1_700_000_000_000),
            "2023-11-14T22:13:20.000Z"
        );
        assert_eq!(
            super::privacy_time_label(1_760_000_000_123),
            "2025-10-09T08:53:20.123Z"
        );
        assert_eq!(super::privacy_time_label(-1), "-1");
    }

    #[test]
    fn privacy_retry_shows_only_when_draft_held_and_error_retryable() {
        use crate::port::RecruitError;
        assert!(super::held_uncertain(
            true,
            Some(&RecruitError::Unavailable("down".to_owned()))
        ));
        assert!(super::held_uncertain(
            true,
            Some(&RecruitError::Unauthorized)
        ));
        assert!(!super::held_uncertain(
            true,
            Some(&RecruitError::Forbidden)
        ));
        assert!(!super::held_uncertain(
            true,
            Some(&RecruitError::Conflict("stale".to_owned()))
        ));
        assert!(!super::held_uncertain(
            false,
            Some(&RecruitError::Unavailable("down".to_owned()))
        ));
        assert!(!super::held_uncertain(true, None));
    }

    fn doc_context() -> ApplicationDocumentContext {
        ApplicationDocumentContext {
            candidate_id: Some("cand1".to_owned()),
            candidate_version: Some(3),
            can_read_documents: None,
            can_manage_documents: Some(true),
            offer_documents_editable: Some(true),
            candidate_settle_existing: None,
            offer_settle_existing: None,
        }
    }

    fn doc_link(state: &str, source: Option<&str>, preview: bool) -> DocumentLink {
        DocumentLink {
            id: "link1".to_owned(),
            filename: "cv.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Some(2048),
            source_state: source.map(str::to_owned),
            link_state: state.to_owned(),
            preview_available: preview,
            created_at: 1,
            expires_at: 2,
        }
    }

    fn doc_page(state: &str, source: &str) -> DocumentPage {
        DocumentPage {
            items: vec![DocumentSet {
                id: "set1".to_owned(),
                state: state.to_owned(),
                required_count: 0,
                expected_target_version: 3,
                links: vec![doc_link("draft", Some(source), true)],
            }],
        }
    }

    #[test]
    fn document_gates_follow_manage_facts_and_purchases() {
        let mut ctx = doc_context();
        assert!(can_read_candidate_documents(&ctx));
        assert!(can_manage_candidate_documents(&ctx));
        ctx.candidate_settle_existing = Some(false);
        assert!(can_read_candidate_documents(&ctx));
        assert!(!can_manage_candidate_documents(&ctx));
        ctx.candidate_settle_existing = Some(true);
        ctx.can_manage_documents = Some(false);
        assert!(!can_read_candidate_documents(&ctx));
        assert!(!can_manage_candidate_documents(&ctx));
        ctx.can_read_documents = Some(true);
        assert!(can_read_candidate_documents(&ctx));
        assert!(!can_manage_candidate_documents(&ctx));
        ctx.can_read_documents = Some(false);
        ctx.can_manage_documents = Some(true);
        assert!(!can_read_candidate_documents(&ctx));
        assert!(!can_manage_candidate_documents(&ctx));
        ctx.can_read_documents = None;
        ctx.can_manage_documents = None;
        assert!(!can_read_candidate_documents(&ctx));
        let mut ctx = doc_context();
        ctx.candidate_id = None;
        assert!(!can_read_candidate_documents(&ctx));
        ctx.candidate_id = Some("cand1".to_owned());
        ctx.candidate_version = Some(0);
        assert!(!can_read_candidate_documents(&ctx));
    }

    #[test]
    fn offer_document_gates_follow_editable_fact_and_offer() {
        let detail = selected_detail(Some(offer_row("accepted", "creator-1")));
        let mut ctx = doc_context();
        assert!(can_read_offer_documents(&ctx, &detail));
        assert!(can_manage_offer_documents(&ctx, &detail));
        ctx.offer_documents_editable = Some(false);
        assert!(can_read_offer_documents(&ctx, &detail));
        assert!(!can_manage_offer_documents(&ctx, &detail));
        ctx.offer_documents_editable = Some(true);
        ctx.offer_settle_existing = Some(false);
        assert!(!can_manage_offer_documents(&ctx, &detail));
        ctx.offer_settle_existing = None;
        ctx.can_manage_documents = Some(false);
        assert!(!can_read_offer_documents(&ctx, &detail));
        let empty = selected_detail(None);
        let ctx = doc_context();
        assert!(!can_read_offer_documents(&ctx, &empty));
    }

    fn hire_workspace_fixture(
        with_group: bool,
        can_create: bool,
        with_person: bool,
    ) -> HireWorkspace {
        HireWorkspace {
            company_id: "co1".to_owned(),
            handoff: HireWorkspaceHandoff {
                id: "hand-1".to_owned(),
                application_id: Some("app1".to_owned()),
                offer_version: 4,
                candidate_version: 3,
                legal_name: "Jane Doe".to_owned(),
                email: "jane.doe@example.com".to_owned(),
                job_title: "Engineer".to_owned(),
                currency: "THB".to_owned(),
                base_amount_minor: 6500000,
                start_date: "2027-03-01".to_owned(),
            },
            receipt: None,
            pay_groups: if with_group {
                vec![HirePayGroupOption {
                    id: "pg-1".to_owned(),
                    name: "Monthly".to_owned(),
                    currency: "THB".to_owned(),
                    frequency: "monthly".to_owned(),
                }]
            } else {
                Vec::new()
            },
            people: if with_person {
                vec![HirePersonMatch {
                    id: "person-1".to_owned(),
                    legal_name: "Jane Doe".to_owned(),
                    version: 2,
                    status: "active".to_owned(),
                    merged_into_id: None,
                }]
            } else {
                Vec::new()
            },
            can_consume: true,
            can_create_pay_group: Some(can_create),
            purchase: None,
        }
    }

    fn hire_pg_form() -> HirePayGroupForm {
        HirePayGroupForm {
            name: "Monthly salaries".to_owned(),
            country_code: "TH".to_owned(),
            currency: "THB".to_owned(),
            frequency: "monthly".to_owned(),
            timezone: String::new(),
            overtime_bps: String::new(),
            proration_method: String::new(),
        }
    }

    fn hire_consume_form() -> HireConsumeForm {
        HireConsumeForm {
            pay_group_id: "pg-1".to_owned(),
            country_code: "TH".to_owned(),
            reconcile_person_id: String::new(),
            evidence_ref: "signed offer and HR review".to_owned(),
        }
    }

    #[test]
    fn hire_workspace_gates_follow_receipt_purchase_and_groups() {
        let no_group = hire_workspace_fixture(false, true, false);
        assert!(can_create_hire_pay_group(&no_group));
        assert!(can_consume_hire_handoff(&no_group));
        let grouped = hire_workspace_fixture(true, true, false);
        assert!(!can_create_hire_pay_group(&grouped));
        assert!(can_consume_hire_handoff(&grouped));
        let mut consumed = hire_workspace_fixture(false, true, false);
        consumed.receipt = Some(HireReceipt {
            id: "r1".to_owned(),
            person_id: "p1".to_owned(),
            engagement_id: "e1".to_owned(),
            compensation_id: "c1".to_owned(),
            source_offer_version: 4,
            source_candidate_version: 3,
            created_at: 1,
        });
        assert!(!can_create_hire_pay_group(&consumed));
        assert!(!can_consume_hire_handoff(&consumed));
        let mut no_work = hire_workspace_fixture(false, true, false);
        no_work.purchase = Some(HirePurchase {
            new_work: false,
            settle_existing: true,
            history: true,
            revision: "r1".to_owned(),
        });
        assert!(!can_create_hire_pay_group(&no_work));
        assert!(!can_consume_hire_handoff(&no_work));
    }

    #[test]
    fn hire_workspace_view_hides_pending_and_stale_workspace() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(hire_workspace_fixture(false, true, false)));
        let mut stale_workspace = hire_workspace_fixture(false, true, false);
        stale_workspace.handoff.id = "hand-2".to_owned();
        let stale = Ok(Some(stale_workspace));
        assert!(matches!(
            hire_workspace_view(true, Some(&matching), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_workspace_view(true, Some(&Ok(None)), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_workspace_view(false, Some(&stale), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_workspace_view(false, Some(&matching), None),
            View::Wait
        ));
        match hire_workspace_view(false, Some(&matching), Some("hand-1")) {
            View::Ready(Some(workspace)) => assert_eq!(workspace.handoff.id, "hand-1"),
            View::Ready(None) => panic!("matching workspace must be ready"),
            View::Wait => panic!("matching workspace must not wait"),
            View::Fail(_) => panic!("matching workspace must not fail"),
        }
        assert!(matches!(
            hire_workspace_view(false, Some(&Ok(None)), Some("hand-9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            hire_workspace_view(false, Some(&failed), Some("hand-1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            hire_workspace_view(true, Some(&failed), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_workspace_view(false, None, Some("hand-1")),
            View::Wait
        ));
    }

    #[test]
    fn hire_pay_group_and_consume_plans_reuse_held_keys() {
        let no_group = hire_workspace_fixture(false, true, false);
        let form = hire_pg_form();
        let draft = plan_hire_pay_group_create(&None, &no_group, &form).expect("pg draft");
        assert!(draft.key.starts_with("rec-hire-pay-group-"));
        let again = plan_hire_pay_group_create(&Some(draft.clone()), &no_group, &form)
            .expect("pg held reuse");
        assert_eq!(again.key, draft.key);
        let mut changed = form.clone();
        changed.name = "Weekly salaries".to_owned();
        let reminted = plan_hire_pay_group_create(&Some(draft.clone()), &no_group, &changed)
            .expect("pg remint");
        assert_ne!(reminted.key, draft.key);
        let mut bad = form.clone();
        bad.frequency = "daily".to_owned();
        assert!(plan_hire_pay_group_create(&None, &no_group, &bad).is_none());
        let grouped = hire_workspace_fixture(true, true, false);
        assert!(plan_hire_pay_group_create(&None, &grouped, &form).is_none());
        let consume_form = hire_consume_form();
        assert!(plan_hire_consume(&None, &grouped, &consume_form).is_some());
        let draft = plan_hire_consume(&None, &grouped, &consume_form).expect("consume draft");
        assert!(draft.key.starts_with("rec-hire-consume-"));
        assert_eq!(draft.req.expected_offer_version, 4);
        assert_eq!(draft.req.expected_candidate_version, 3);
        let again = plan_hire_consume(&Some(draft.clone()), &grouped, &consume_form)
            .expect("consume held reuse");
        assert_eq!(again.key, draft.key);
        let with_person = hire_workspace_fixture(true, true, true);
        assert!(plan_hire_consume(&None, &with_person, &consume_form).is_none());
        let mut reconciled = consume_form.clone();
        reconciled.reconcile_person_id = "person-1".to_owned();
        let draft =
            plan_hire_consume(&None, &with_person, &reconciled).expect("reconciled draft");
        assert_eq!(draft.req.reconcile_person_id.as_deref(), Some("person-1"));
        assert_eq!(draft.req.expected_person_version, Some(2));
    }

    #[test]
    fn hire_delivery_notice_requires_accepted_locked_offer() {
        let detail = selected_detail(Some(offer_row("accepted", "creator-1")));
        let mut ctx = doc_context();
        ctx.offer_documents_editable = Some(false);
        assert!(hire_delivery_notice(&ctx, &detail).is_some());
        assert!(hire_delivery_notice(&ctx, &detail)
            .is_some_and(|note| note.contains("Offer files remain read only")));
        ctx.offer_documents_editable = Some(true);
        assert!(hire_delivery_notice(&ctx, &detail).is_none());
        ctx.offer_documents_editable = Some(false);
        let draft = selected_detail(Some(offer_row("draft", "creator-1")));
        assert!(hire_delivery_notice(&ctx, &draft).is_none());
    }

    #[test]
    fn document_descriptions_cover_every_purpose() {
        assert!(candidate_document_description("cv").contains("CV"));
        assert!(candidate_document_description("portfolio").contains("portfolio"));
        assert!(candidate_document_description("work_sample").contains("work sample"));
        assert!(candidate_document_description("background_document").contains("background"));
        assert!(candidate_document_visibility("background_document").contains("Restricted"));
        assert!(candidate_document_visibility("cv").is_empty());
        assert_eq!(candidate_document_description("unknown"), "");
    }

    #[test]
    fn candidate_rows_follow_candidate_facts() {
        let candidate = Candidate {
            id: "cand1".to_owned(),
            name: "Jane Doe".to_owned(),
            email: "jane.doe@example.com".to_owned(),
            phone: None,
            retention_until: "2028-01-01".to_owned(),
            status: "active".to_owned(),
            version: 3,
            updated_at: 5,
        };
        let row = candidate_row(&candidate);
        assert_eq!(row.id, "cand1");
        assert_eq!(row.title, "Jane Doe");
        assert_eq!(row.sub, "Active · jane.doe@example.com");
        assert_eq!(row.amount, "2028-01-01");
        let erased = Candidate {
            status: "erased".to_owned(),
            ..candidate
        };
        let row = candidate_row(&erased);
        assert_eq!(row.id, "cand1");
        assert_eq!(row.title, "Erased candidate");
        assert_eq!(row.sub, "Erased");
        assert_eq!(row.amount, "2028-01-01");
    }

    #[test]
    fn document_lines_and_open_gates_follow_link_states() {
        let ready = DocumentLink {
            link_state: "bound".to_owned(),
            ..doc_link("bound", Some("available"), true)
        };
        assert!(ready.ready());
        assert!(document_active(&ready));
        assert!(document_preview_ok(&ready));
        assert!(document_download_ok(&ready));
        let withdrawn = doc_link("withdrawn", Some("available"), true);
        assert!(!document_active(&withdrawn));
        assert!(!document_preview_ok(&withdrawn));
        assert!(!document_download_ok(&withdrawn));
        let scanning = doc_link("draft", Some("scan_pending"), false);
        assert!(document_active(&scanning));
        assert!(!document_preview_ok(&scanning));
        assert!(!document_download_ok(&scanning));
        let page = doc_page("draft", "available");
        let lines = document_lines(&page);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("cv.pdf"));
        assert!(lines[0].contains("application/pdf"));
        assert!(lines[0].contains("2 KB"));
        assert_eq!(size_text(None), "—");
        assert_eq!(size_text(Some(-1)), "—");
        assert_eq!(size_text(Some(512)), "512 B");
        assert!(size_text(Some(2 * 1024 * 1024)).contains("MB"));
    }

    #[test]
    fn document_bind_gate_requires_available_draft_links() {
        assert_eq!(
            can_bind_document_set(&doc_page("draft", "available")),
            Some("set1".to_owned())
        );
        assert_eq!(can_bind_document_set(&doc_page("draft", "scan_pending")), None);
        assert_eq!(can_bind_document_set(&doc_page("bound", "available")), None);
        let empty = DocumentPage {
            items: vec![DocumentSet {
                links: Vec::new(),
                ..doc_page("draft", "available").items.into_iter().next().unwrap()
            }],
        };
        assert_eq!(can_bind_document_set(&empty), None);
    }

    #[test]
    fn plan_document_add_and_bind_reuse_keys_for_same_input() {
        let file = UploadFile::new(
            "cv.pdf".to_owned(),
            "application/pdf".to_owned(),
            vec![1, 2, 3],
        )
        .expect("document file");
        let planned =
            plan_document_add(&None, "cand1", "cv", 3, &file).expect("valid document add");
        assert!(planned.key.starts_with("rec-document-add-"));
        let replayed =
            plan_document_add(&Some(planned.clone()), "cand1", "cv", 3, &file)
                .expect("replayed add");
        assert_eq!(replayed.key, planned.key);
        let other_purpose =
            plan_document_add(&Some(planned.clone()), "cand1", "portfolio", 3, &file)
                .expect("other purpose");
        assert_ne!(other_purpose.key, planned.key);
        assert!(plan_document_add(&None, "", "cv", 3, &file).is_none());
        assert!(plan_document_add(&None, "cand1", "cv", 0, &file).is_none());
        assert!(plan_document_add(&None, "cand1", "", 3, &file).is_none());
        let oversized = UploadFile {
            name: "cv.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: std::sync::Arc::new(vec![0u8; 10_485_761]),
        };
        assert!(plan_document_add(&None, "cand1", "cv", 3, &oversized).is_none());
        let page = doc_page("draft", "available");
        let bind = plan_document_bind(&None, &page, "cand1", "cv", 3).expect("valid bind");
        assert_eq!(bind.set_id, "set1");
        assert!(bind.key.starts_with("rec-document-bind-"));
        let replayed_bind =
            plan_document_bind(&Some(bind.clone()), &page, "cand1", "cv", 3).expect("replayed bind");
        assert_eq!(replayed_bind.key, bind.key);
        assert!(plan_document_bind(&None, &doc_page("draft", "scan_pending"), "cand1", "cv", 3).is_none());
        assert!(plan_document_bind(&None, &page, "cand1", "portfolio", 3).is_some());
        let add_key = document_add_key().expect("add key");
        let bind_key = document_bind_key().expect("bind key");
        assert!((8..=180).contains(&add_key.len()));
        assert!((8..=180).contains(&bind_key.len()));
        assert_eq!(candidate_document_label("cv"), "CV / résumé");
        assert_eq!(candidate_document_label("background_document"), "Background document");
        assert_eq!(candidate_document_label("unknown"), "Document");
    }
}
