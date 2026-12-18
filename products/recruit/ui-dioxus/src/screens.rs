use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Application, ApplicationAction, ApplicationDetail, ApplicationEvent, ApplicationPage,
    ApplicationReceipt, Candidate, CandidateReceipt, CandidatePrivacy, HireHandoff,
    HireHandoffDetail, HireHandoffQueueRow, OfferAction,
    OfferReceipt, Owner, PrivacyAction, PrivacyEvent, PrivacyReceipt, ProposalAction,
    ProposalReceipt, Recommendation, RecruitError, RecruitPort, Requisition, RequisitionAction,
    RequisitionDetail, RequisitionEvent, RequisitionPage, RequisitionReceipt, Workspace,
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

pub fn conflict_blocked(error: Option<&RecruitError>) -> bool {
    matches!(error, Some(RecruitError::Conflict(_)))
}

pub fn held_without_error(held: bool, error: Option<&RecruitError>) -> bool {
    held && error.is_none()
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
        ],
        "interview" => {
            let mut actions = Vec::new();
            if proposal_status == Some("accepted") {
                actions.push(ApplicationAction::Select);
            }
            actions.push(ApplicationAction::Withdraw);
            actions
        }
        "selected" => vec![ApplicationAction::Withdraw],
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

pub fn legal_actions_for(detail: &ApplicationDetail) -> Vec<ApplicationAction> {
    let allowed = can_reject(detail);
    legal_actions(
        &detail.application.state,
        detail.owner_eligible,
        detail.proposal_status.as_deref(),
    )
    .into_iter()
    .filter(|act| allowed || *act != ApplicationAction::Reject)
    .collect()
}

pub fn change_ok(
    action: ApplicationAction,
    reason: &str,
    owner_id: &str,
    owners: &[Owner],
) -> bool {
    if !(3..=3000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action == ApplicationAction::Reassign {
        let owner = owner_id.trim();
        !owner.is_empty() && owners.iter().any(|person| person.id == owner)
    } else {
        true
    }
}

pub fn change_submit_ok(
    detail: &ApplicationDetail,
    action: ApplicationAction,
    reason: &str,
    owner: &str,
) -> bool {
    detail.can_write == Some(true)
        && legal_actions_for(detail).contains(&action)
        && change_ok(action, reason, owner, &detail.owners)
}

pub fn score_of(text: &str) -> Option<i64> {
    let score = text.trim().parse::<i64>().ok()?;
    (0..=10_000).contains(&score).then_some(score)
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
    match offer.status.as_str() {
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
    }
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

pub fn privacy_event_line(event: &PrivacyEvent) -> String {
    let label = match privacy_action_of(&event.action) {
        Some(action) => privacy_action_label(action).to_owned(),
        None if event.action.is_empty() => "Privacy decision".to_owned(),
        None => event.action.clone(),
    };
    format!(
        "Revision {} · {} · {}",
        event.candidate_version, label, event.created_at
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
        title: row.legal_name.clone(),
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
        .filter(|cand| cand.status == "active")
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
    pub current_status: String,
    pub key: String,
}

pub struct ChangeHandlers {
    pub pick: Callback<ApplicationAction>,
    pub owner: Callback<String>,
    pub reason: Callback<String>,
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
            div { class: "rec-field", dt { "Candidate" } dd { "{candidate.name}" } }
            div { class: "rec-field", dt { "Email" } dd { "{candidate.email}" } }
            if let Some(phone) = &candidate.phone {
                div { class: "rec-field", dt { "Phone" } dd { "{phone}" } }
            }
            div { class: "rec-field", dt { "Status" } dd { "{privacy_status_label(&candidate.status)}" } }
            div { class: "rec-field", dt { "Retained until" } dd { "{candidate.retention_until}" } }
            div { class: "rec-field", dt { "Version" } dd { "{candidate.version}" } }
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
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Candidate" } dd { "{detail.legal_name}" } }
            div { class: "rec-field", dt { "Email" } dd { "{detail.email}" } }
            if let Some(phone) = &detail.phone {
                div { class: "rec-field", dt { "Phone" } dd { "{phone}" } }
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
        p { class: "rec-muted", "Company HR completes onboarding in People. Recruit does not change this handoff." }
    }
}

#[allow(clippy::too_many_arguments)]
fn privacy_change_view(
    view: &CandidatePrivacy,
    action: Option<PrivacyAction>,
    reason: &str,
    saving: bool,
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
                p { class: "rec-muted", "Company HR completes onboarding in People. Recruit does not change this handoff." }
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
    let ready_ok = action.is_some_and(|act| change_ok(act, reason, owner, &detail.owners));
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
                    div { class: "rec-filter",
                        label { class: "rec-label", r#for: "rec-change-reason", "Reason" }
                        input {
                            id: "rec-change-reason",
                            class: "rec-input",
                            r#type: "text",
                            placeholder: "Why is this change being made?",
                            value: "{reason}",
                            disabled: saving,
                            oninput: move |event| h.reason.call(event.value()),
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
    let ready_ok = action.is_some() && review_ok(reason);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Review proposal" }
            div { class: "rec-stages", role: "group", aria_label: "Proposal review",
                for act in [ProposalAction::Accept, ProposalAction::Reject] {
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
                    } else if let Some(act) = action {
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

#[allow(non_snake_case)]
pub fn RecruitHome(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let requisitions = use_resource(move || {
        let p = first.clone();
        async move { p.list_requisitions().await }
    });
    let second = port.clone();
    let applications = use_resource(move || {
        let p = second.clone();
        async move { p.list_applications().await }
    });
    let got_reqs = requisitions.read();
    let (req_value, req_caption) = tile(view((*got_reqs).as_ref()), |page: &RequisitionPage| {
        page.items.len()
    });
    let got_apps = applications.read();
    let (app_value, app_caption) = tile(view((*got_apps).as_ref()), |page: &ApplicationPage| {
        page.items.len()
    });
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
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionList(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_requisitions().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_requisition(&id).await,
                None => Ok(None),
            }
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
            let current = req_change_draft.read().clone();
            match current {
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
            }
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
            let current = req_draft.read().clone();
            match current {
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
            }
        }
    });
    let req_title_now = req_title.read().clone();
    let req_openings_now = req_openings.read().clone();
    let req_starts_now = req_starts.read().clone();
    let req_description_now = req_description.read().clone();
    let req_draft_now = req_draft.read().clone();
    let got_create = create.read();
    let create_saved = match view((*got_create).as_ref()) {
        View::Ready(Some(receipt)) => req_draft_now
            .as_ref()
            .filter(|draft| receipt.id == format!("talent-req-{}", draft.key))
            .map(|_| receipt.clone()),
        _ => None,
    };
    let create_error = match view((*got_create).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let create_saving = held_locked(
        req_draft_now.is_some(),
        (*got_create).is_none(),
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
    let req_now = match view((*got_record).as_ref()) {
        View::Ready(Some(req)) => Some(req.clone()),
        _ => None,
    };
    let req_change_draft_now = req_change_draft.read().clone();
    let got_req_change = req_change.read();
    let req_change_saved = match view((*got_req_change).as_ref()) {
        View::Ready(Some(receipt)) => req_change_draft_now
            .as_ref()
            .filter(|draft| receipt.id == draft.id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let req_change_error = match view((*got_req_change).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let req_change_saving = held_locked(
        req_change_draft_now.is_some(),
        (*got_req_change).is_none(),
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
                    match view((*got_record).as_ref()) {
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_requisition_detail(&want).await
            }
        }
    });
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
            let current = change_draft.read().clone();
            match current {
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
            }
        }
    });
    let req_now = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.requisition.clone()),
        _ => None,
    };
    let change_draft_now = change_draft.read().clone();
    let got_change = change.read();
    let change_saved = match view((*got_change).as_ref()) {
        View::Ready(Some(receipt)) => change_draft_now
            .as_ref()
            .filter(|draft| receipt.id == draft.id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let change_error = match view((*got_change).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let change_saving = held_locked(
        change_draft_now.is_some(),
        (*got_change).is_none(),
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
                match view((*got).as_ref()) {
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
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_applications().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut stage_pick = use_signal(|| None::<String>);
    let mut job_pick = use_signal(String::new);
    let mut query = use_signal(String::new);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_application_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let mut action_pick = use_signal(|| None::<ApplicationAction>);
    let mut owner_pick = use_signal(String::new);
    let mut reason_pick = use_signal(String::new);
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
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .change_application(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        want.owner_id.as_deref(),
                        &want.current_status,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let prop_port = port.clone();
    let prop_create = use_resource(move || {
        let p = prop_port.clone();
        async move {
            let current = prop_draft.read().clone();
            match current {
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
            }
        }
    });
    let review_port = port.clone();
    let prop_review = use_resource(move || {
        let p = review_port.clone();
        async move {
            let current = review_draft.read().clone();
            match current {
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
            }
        }
    });
    let offer_port = port.clone();
    let offer_create = use_resource(move || {
        let p = offer_port.clone();
        async move {
            let current = offer_draft.read().clone();
            match current {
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
            }
        }
    });
    let offer_change_port = port.clone();
    let offer_change = use_resource(move || {
        let p = offer_change_port.clone();
        async move {
            let current = offer_change_draft.read().clone();
            match current {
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
            }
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
        async move { p.get_workspace().await }
    });
    let cand_port = port.clone();
    let cand_create = use_resource(move || {
        let p = cand_port.clone();
        async move {
            let current = cand_draft.read().clone();
            match current {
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
            }
        }
    });
    let app_create_port = port.clone();
    let app_create = use_resource(move || {
        let p = app_create_port.clone();
        async move {
            let current = app_draft.read().clone();
            match current {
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
            }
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
    let got_record = record.read();
    let detail_now = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let got_change = change.read();
    let saved = match view((*got_change).as_ref()) {
        View::Ready(Some(receipt)) => detail_now
            .as_ref()
            .filter(|detail| detail.application.id == receipt.id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let change_error = match view((*got_change).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = held_locked(
        draft.read().is_some(),
        (*got_change).is_none(),
        change_error.as_ref(),
    );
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
    let recommendation_now = recommendation_pick.read().clone();
    let score_now = score_pick.read().clone();
    let evidence_now = evidence_pick.read().clone();
    let review_reason_now = review_reason_pick.read().clone();
    let prop_draft_now = prop_draft.read().clone();
    let review_draft_now = review_draft.read().clone();
    let got_proposal = prop_create.read();
    let proposal_saved = match view((*got_proposal).as_ref()) {
        View::Ready(Some(receipt)) => prop_draft_now
            .as_ref()
            .filter(|draft| receipt.id == format!("talent-proposal-{}", draft.key))
            .map(|_| receipt.clone()),
        _ => None,
    };
    let proposal_error = match view((*got_proposal).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let proposal_saving = held_locked(
        prop_draft_now.is_some(),
        (*got_proposal).is_none(),
        proposal_error.as_ref(),
    );
    let got_review = prop_review.read();
    let review_saved = match view((*got_review).as_ref()) {
        View::Ready(Some(receipt)) => review_draft_now
            .as_ref()
            .filter(|draft| receipt.id == draft.proposal_id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let review_error = match view((*got_review).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_saving = held_locked(
        review_draft_now.is_some(),
        (*got_review).is_none(),
        review_error.as_ref(),
    );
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
    let got_offer = offer_create.read();
    let offer_saved = match view((*got_offer).as_ref()) {
        View::Ready(Some(receipt)) => offer_draft_now
            .as_ref()
            .filter(|draft| receipt.id == format!("talent-offer-{}", draft.key))
            .map(|_| receipt.clone()),
        _ => None,
    };
    let offer_error = match view((*got_offer).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let offer_saving = held_locked(
        offer_draft_now.is_some(),
        (*got_offer).is_none(),
        offer_error.as_ref(),
    );
    let got_offer_change = offer_change.read();
    let offer_change_saved = match view((*got_offer_change).as_ref()) {
        View::Ready(Some(receipt)) => offer_change_draft_now
            .as_ref()
            .filter(|draft| receipt.id == draft.offer_id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let offer_change_error = match view((*got_offer_change).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let offer_change_saving = held_locked(
        offer_change_draft_now.is_some(),
        (*got_offer_change).is_none(),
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
            if !change_submit_ok(detail, act, &reason, &owner) {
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
                current_status: detail.application.state.clone(),
                key,
            }));
        })
    };
    let change_handlers = ChangeHandlers {
        pick: Callback::new(move |act: ApplicationAction| action_pick.set(Some(act))),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        reason: Callback::new(move |value: String| reason_pick.set(value)),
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
    let got_cand_create = cand_create.read();
    let cand_saved = match view((*got_cand_create).as_ref()) {
        View::Ready(Some(receipt)) => cand_draft_now
            .as_ref()
            .filter(|draft| receipt.id == format!("talent-candidate-{}", draft.key))
            .map(|_| receipt.clone()),
        _ => None,
    };
    let cand_error = match view((*got_cand_create).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cand_saving = held_locked(
        cand_draft_now.is_some(),
        (*got_cand_create).is_none(),
        cand_error.as_ref(),
    );
    let cand_name_now = cand_name.read().clone();
    let cand_email_now = cand_email.read().clone();
    let cand_phone_now = cand_phone.read().clone();
    let cand_consent_now = cand_consent.read().clone();
    let cand_retention_now = cand_retention.read().clone();
    let app_draft_now = app_draft.read().clone();
    let got_app_create = app_create.read();
    let app_saved = match view((*got_app_create).as_ref()) {
        View::Ready(Some(receipt)) => app_draft_now
            .as_ref()
            .filter(|draft| receipt.id == format!("talent-application-{}", draft.key))
            .map(|_| receipt.clone()),
        _ => None,
    };
    let app_error = match view((*got_app_create).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let app_saving = held_locked(
        app_draft_now.is_some(),
        (*got_app_create).is_none(),
        app_error.as_ref(),
    );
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
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {application_detail_full(detail)}
                            {application_change_view(detail, action_now, &reason_now, &owner_now, saving, saved.as_ref(), change_error.as_ref(), change_handlers)}
                        {proposal_view(detail, recommendation_now, &score_now, &evidence_now, proposal_saving, proposal_saved.as_ref(), proposal_error.as_ref(), proposal_handlers)}
                        {review_view(detail, review_action_now, &review_reason_now, review_saving, review_saved.as_ref(), review_error.as_ref(), review_handlers)}
                        {offer_view(detail, &offer_currency_now, &offer_amount_now, &offer_start_now, &offer_expires_now, &offer_terms_now, offer_saving, offer_saved.as_ref(), offer_error.as_ref(), offer_handlers)}
                        {offer_change_view(detail, offer_action_now, &offer_reason_now, &offer_evidence_now, offer_change_saving, offer_change_saved.as_ref(), offer_change_error.as_ref(), offer_change_handlers)}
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_application_detail(&want).await
            }
        }
    });
    let mut action_pick = use_signal(|| None::<ApplicationAction>);
    let mut owner_pick = use_signal(String::new);
    let mut reason_pick = use_signal(String::new);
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
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .change_application(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        want.owner_id.as_deref(),
                        &want.current_status,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let prop_port = port.clone();
    let prop_create = use_resource(move || {
        let p = prop_port.clone();
        async move {
            let current = prop_draft.read().clone();
            match current {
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
            }
        }
    });
    let review_port = port.clone();
    let prop_review = use_resource(move || {
        let p = review_port.clone();
        async move {
            let current = review_draft.read().clone();
            match current {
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
            }
        }
    });
    let offer_port = port.clone();
    let offer_create = use_resource(move || {
        let p = offer_port.clone();
        async move {
            let current = offer_draft.read().clone();
            match current {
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
            }
        }
    });
    let offer_change_port = port.clone();
    let offer_change = use_resource(move || {
        let p = offer_change_port.clone();
        async move {
            let current = offer_change_draft.read().clone();
            match current {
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
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let detail_now = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let got_change = change.read();
    let saved = match view((*got_change).as_ref()) {
        View::Ready(Some(receipt)) => detail_now
            .as_ref()
            .filter(|detail| detail.application.id == receipt.id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let change_error = match view((*got_change).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = held_locked(
        draft.read().is_some(),
        (*got_change).is_none(),
        change_error.as_ref(),
    );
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
    let recommendation_now = recommendation_pick.read().clone();
    let score_now = score_pick.read().clone();
    let evidence_now = evidence_pick.read().clone();
    let review_reason_now = review_reason_pick.read().clone();
    let prop_draft_now = prop_draft.read().clone();
    let review_draft_now = review_draft.read().clone();
    let got_proposal = prop_create.read();
    let proposal_saved = match view((*got_proposal).as_ref()) {
        View::Ready(Some(receipt)) => prop_draft_now
            .as_ref()
            .filter(|draft| receipt.id == format!("talent-proposal-{}", draft.key))
            .map(|_| receipt.clone()),
        _ => None,
    };
    let proposal_error = match view((*got_proposal).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let proposal_saving = held_locked(
        prop_draft_now.is_some(),
        (*got_proposal).is_none(),
        proposal_error.as_ref(),
    );
    let got_review = prop_review.read();
    let review_saved = match view((*got_review).as_ref()) {
        View::Ready(Some(receipt)) => review_draft_now
            .as_ref()
            .filter(|draft| receipt.id == draft.proposal_id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let review_error = match view((*got_review).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_saving = held_locked(
        review_draft_now.is_some(),
        (*got_review).is_none(),
        review_error.as_ref(),
    );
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
    let got_offer = offer_create.read();
    let offer_saved = match view((*got_offer).as_ref()) {
        View::Ready(Some(receipt)) => offer_draft_now
            .as_ref()
            .filter(|draft| receipt.id == format!("talent-offer-{}", draft.key))
            .map(|_| receipt.clone()),
        _ => None,
    };
    let offer_error = match view((*got_offer).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let offer_saving = held_locked(
        offer_draft_now.is_some(),
        (*got_offer).is_none(),
        offer_error.as_ref(),
    );
    let got_offer_change = offer_change.read();
    let offer_change_saved = match view((*got_offer_change).as_ref()) {
        View::Ready(Some(receipt)) => offer_change_draft_now
            .as_ref()
            .filter(|draft| receipt.id == draft.offer_id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let offer_change_error = match view((*got_offer_change).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let offer_change_saving = held_locked(
        offer_change_draft_now.is_some(),
        (*got_offer_change).is_none(),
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
            if !change_submit_ok(detail, act, &reason, &owner) {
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
                current_status: detail.application.state.clone(),
                key,
            }));
        })
    };
    let change_handlers = ChangeHandlers {
        pick: Callback::new(move |act: ApplicationAction| action_pick.set(Some(act))),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        reason: Callback::new(move |value: String| reason_pick.set(value)),
        submit: submit_change,
        retry: retry_change,
        refresh: refresh_change,
    };
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Application", &holding_slug)}
            section { class: "rec-card", aria_label: "Application record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {application_detail_full(detail)}
                        {application_change_view(detail, action_now, &reason_now, &owner_now, saving, saved.as_ref(), change_error.as_ref(), change_handlers)}
                        {proposal_view(detail, recommendation_now, &score_now, &evidence_now, proposal_saving, proposal_saved.as_ref(), proposal_error.as_ref(), proposal_handlers)}
                        {review_view(detail, review_action_now, &review_reason_now, review_saving, review_saved.as_ref(), review_error.as_ref(), review_handlers)}
                        {offer_view(detail, &offer_currency_now, &offer_amount_now, &offer_start_now, &offer_expires_now, &offer_terms_now, offer_saving, offer_saved.as_ref(), offer_error.as_ref(), offer_handlers)}
                        {offer_change_view(detail, offer_action_now, &offer_reason_now, &offer_evidence_now, offer_change_saving, offer_change_saved.as_ref(), offer_change_error.as_ref(), offer_change_handlers)}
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_candidate(&want).await
            }
        }
    });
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
                match view((*got).as_ref()) {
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
    let first = port.clone();
    let want = candidate_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_candidate_privacy(&want).await
            }
        }
    });
    let mut action_pick = use_signal(|| None::<PrivacyAction>);
    let mut reason_pick = use_signal(String::new);
    let mut draft = use_signal(|| None::<PrivacyChangeDraft>);
    let change_port = port.clone();
    let change = use_resource(move || {
        let p = change_port.clone();
        async move {
            let current = draft.read().clone();
            match current {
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
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let view_now = match view((*got).as_ref()) {
        View::Ready(Some(privacy)) => Some(privacy.clone()),
        _ => None,
    };
    let draft_now = draft.read().clone();
    let got_change = change.read();
    let saved = match view((*got_change).as_ref()) {
        View::Ready(Some(receipt)) => draft_now
            .as_ref()
            .filter(|draft| receipt.id == draft.id)
            .map(|_| receipt.clone()),
        _ => None,
    };
    let change_error = match view((*got_change).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = held_locked(
        draft_now.is_some(),
        (*got_change).is_none(),
        change_error.as_ref(),
    );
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
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(privacy)) => rsx! {
                        {candidate_privacy_detail(privacy)}
                        {privacy_change_view(privacy, action_now, &reason_now, saving, saved.as_ref(), change_error.as_ref(), change_handlers)}
                    },
                    View::Ready(None) => not_found("Candidate not found"),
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

#[allow(non_snake_case)]
pub fn HireHandoffQueue(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_hire_handoffs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_hire_handoff(&id).await,
                None => Ok(None),
            }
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
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            { hire_handoff_detail_view(detail) }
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_hire_handoff(&want).await
            }
        }
    });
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
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        { hire_handoff_detail_view(detail) }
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
        can_draft_offer, can_reject,
        can_review_proposal, can_submit_proposal, change_ok, currency_of, date_ok,
        candidate_privacy_record_section_ok, filter_applications, handoff_line,
        handoff_status_label, hire_handoff_consumed_label, hire_handoff_record_section_ok,
        hire_handoff_row, hire_handoff_rows, legal_actions,
        legal_actions_for, legal_offer_actions,
        legal_privacy_actions, legal_requisition_actions, next_step, offer_action_label,
        offer_change_ok, offer_draft_ok, privacy_action_label, privacy_action_note,
        privacy_change_key, privacy_event_line, privacy_ok, privacy_status_label,
        offer_status_label, openings_of, pipeline_jobs, proposal_ok, recommendation_label,
        recommendation_of, requisition_action_label, requisition_change_key, requisition_create_key,
        requisition_draft_ok, requisition_status_label, review_ok, score_label, score_of,
        stage_counts, stage_label,
    };
    use crate::port::{
        Application, ApplicationAction, ApplicationDetail, ApplicationEvent, ApplicationPage,
        CandidatePrivacy, HireHandoff, HireHandoffQueueRow, Offer, OfferAction, Owner,
        PrivacyAction, PrivacyEvent,
        PrivacyPurchase, Proposal, Recommendation, Requisition, RequisitionAction,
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
        use ApplicationAction::{Interview, Reassign, Reject, Select, Withdraw};
        assert_eq!(
            legal_actions("applied", Some(true), None),
            vec![Interview, Reject, Withdraw]
        );
        assert_eq!(
            legal_actions("interview", Some(true), Some("accepted")),
            vec![Select, Withdraw]
        );
        assert_eq!(
            legal_actions("interview", Some(true), Some("submitted")),
            vec![Withdraw]
        );
        assert_eq!(legal_actions("selected", Some(true), None), vec![Withdraw]);
        assert!(legal_actions("accepted", Some(true), None).is_empty());
        assert!(legal_actions("rejected", Some(true), None).is_empty());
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
            &owners
        ));
        assert!(!change_ok(ApplicationAction::Interview, "no", "", &owners));
        assert!(change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            &owners
        ));
        assert!(!change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-9",
            &owners
        ));
        assert!(!change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "",
            &owners
        ));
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
    fn forbidden_is_definite_denial_not_retryable_or_held() {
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
            ""
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Interview,
            "no",
            ""
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Select,
            "Ready to talk",
            ""
        ));
        let mut read_only = seen.clone();
        read_only.can_write = Some(false);
        assert!(!super::change_submit_ok(
            &read_only,
            ApplicationAction::Interview,
            "Ready to talk",
            ""
        ));
        let mut unknown_write = seen.clone();
        unknown_write.can_write = None;
        assert!(!super::change_submit_ok(
            &unknown_write,
            ApplicationAction::Interview,
            "Ready to talk",
            ""
        ));
        let mut ineligible = seen.clone();
        ineligible.owner_eligible = Some(false);
        assert!(super::change_submit_ok(
            &ineligible,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2"
        ));
        assert!(!super::change_submit_ok(
            &ineligible,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-9"
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2"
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
            "Revision 2 · Preserve candidate contact · 1760000000000"
        );
        let unknown = PrivacyEvent {
            action: String::new(),
            ..event
        };
        assert!(privacy_event_line(&unknown).contains("Privacy decision"));
    }
}
