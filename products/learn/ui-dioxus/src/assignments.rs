use std::sync::{Arc};
use dioxus::prelude::*;
use crate::port::{ASSIGNMENT_QUEUE_DEFAULT_LIMIT, Assignment, AssignmentAction, AssignmentChange, AssignmentDetail, AssignmentPage, AssignmentQueueCursor, AssignmentQueueQuery, AssignmentRequest, BenefitConsumption, BenefitReceipt, CAP_ASSIGNMENTS, CAP_CERTIFICATES, CAP_COURSES, CAP_LEARNER_REF, CAP_RESULTS, CertificateRevocation, Course, EligibilityCertificate, EligibilityFacts, EligibilityQuery, LearnError, LearnPort, Person, PurchaseControls, PurchasePurpose, UploadFile, WorkspaceAccess, purchased, upload_media_type};
use crate::courses::{assign_course_of, published_courses, record_section};
use crate::documents::{DocRetry, DocumentAddDraft, DocumentBindDraft, DocumentManageHandlers, DocumentManageView, can_bind_document_set, can_manage_certificate_documents, can_manage_course_documents, can_read_certificate_documents, can_read_certificate_documents_purchased, can_read_course_documents, can_read_course_documents_purchased, certificate_doc_target_at, course_doc_target_at, doc_add_resumable, doc_bind_resumable, doc_retry_action, doc_target_version, documents_block, plan_document_add, plan_document_bind};
use crate::metrics::{purchases_state};
use crate::shared::{CSS, LearnGuard, PACKAGE_TEXT, Row, View, dash, fail_block, fail_plain, head, held_stale_block, join_bits, learn_scope, learn_sync_guard, not_found, pick_blocked, replay_held, scoped_view, score_text, settle_scope, submit_busy};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnAssignmentDraft {
    pub action: AssignmentAction,
    pub attendance: String,
    pub score: String,
    pub evidence: String,
    pub reason: String,
    pub attach: String,
    pub cert_from: String,
    pub cert_until: String,
    pub revoke_reason: String,
    pub benefit_date: String,
    pub benefit_election: String,
    pub doc_picked: bool,
    pub course_doc_picked: bool,
}

impl Default for LearnAssignmentDraft {
    fn default() -> Self {
        Self {
            action: AssignmentAction::Start,
            attendance: "attended".to_owned(),
            score: String::new(),
            evidence: String::new(),
            reason: String::new(),
            attach: String::new(),
            cert_from: String::new(),
            cert_until: String::new(),
            revoke_reason: String::new(),
            benefit_date: String::new(),
            benefit_election: String::new(),
            doc_picked: false,
            course_doc_picked: false,
        }
    }
}

pub fn learn_assignment_dirty(
    draft: &LearnAssignmentDraft,
    baseline: &LearnAssignmentDraft,
    held: bool,
) -> bool {
    held || draft != baseline
}

pub fn assignment_row(assignment: &Assignment) -> Row {
    Row {
        id: assignment.id.clone(),
        title: assignment.course_title.clone(),
        sub: join_bits(&[&assignment.learner_name, &assignment.state]),
        amount: score_text(assignment.score_bps),
    }
}

pub fn assignment_rows(page: &AssignmentPage) -> Vec<Row> {
    page.items.iter().map(assignment_row).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub total: usize,
    pub assigned: usize,
    pub in_progress: usize,
    pub completed: usize,
    pub waived: usize,
    pub cancelled: usize,
    pub finished: usize,
    pub pct: u32,
    pub avg_bps: Option<i64>,
}

pub fn progress_of(items: &[Assignment]) -> Progress {
    let mut progress = Progress {
        total: items.len(),
        assigned: 0,
        in_progress: 0,
        completed: 0,
        waived: 0,
        cancelled: 0,
        finished: 0,
        pct: 0,
        avg_bps: None,
    };
    let mut score_sum: i64 = 0;
    let mut scored: i64 = 0;
    for item in items {
        match item.state.as_str() {
            "assigned" => progress.assigned += 1,
            "in_progress" => progress.in_progress += 1,
            "completed" => progress.completed += 1,
            "waived" => progress.waived += 1,
            "cancelled" => progress.cancelled += 1,
            _ => {}
        }
        if let Some(bps) = item.score_bps {
            score_sum = score_sum.saturating_add(bps);
            scored += 1;
        }
    }
    progress.finished = progress.completed + progress.waived;
    if progress.total > 0 {
        progress.pct = (progress.finished * 100 / progress.total) as u32;
    }
    if scored > 0 {
        progress.avg_bps = Some(score_sum / scored);
    }
    progress
}

pub fn progress_text(progress: &Progress) -> String {
    format!(
        "{} of {} finished ({}%)",
        progress.finished, progress.total, progress.pct
    )
}

pub fn state_label(state: &str) -> String {
    match state {
        "assigned" => "Assigned".to_owned(),
        "in_progress" => "In progress".to_owned(),
        "completed" => "Completed".to_owned(),
        "waived" => "Waived".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        other => other.replace('_', " "),
    }
}

pub fn states_of(items: &[Assignment]) -> Vec<String> {
    let mut states: Vec<String> = Vec::new();
    for item in items {
        if !states.iter().any(|seen| seen == &item.state) {
            states.push(item.state.clone());
        }
    }
    states
}

pub fn filter_assignments(items: &[Assignment], state: Option<&str>) -> Vec<Assignment> {
    match state {
        None => items.to_vec(),
        Some(want) => items
            .iter()
            .filter(|item| item.state == want)
            .cloned()
            .collect(),
    }
}

pub fn assignment_matches(assignment: &Assignment, term: &str) -> bool {
    let term = term.trim().to_lowercase();
    term.is_empty()
        || assignment.course_title.to_lowercase().contains(&term)
        || assignment.learner_name.to_lowercase().contains(&term)
}

pub fn search_assignments(items: &[Assignment], term: &str) -> Vec<Assignment> {
    items
        .iter()
        .filter(|item| assignment_matches(item, term))
        .cloned()
        .collect()
}

pub fn assignment_queue_query_of(
    search: &str,
    status: Option<String>,
    cursor: Option<AssignmentQueueCursor>,
    personal: bool,
) -> AssignmentQueueQuery {
    let term = search.trim().to_owned();
    AssignmentQueueQuery {
        personal,
        search: if term.is_empty() { None } else { Some(term) },
        status,
        limit: ASSIGNMENT_QUEUE_DEFAULT_LIMIT,
        cursor,
    }
}

pub fn assignment_queue_merge(seen: &[Assignment], page: &[Assignment]) -> Vec<Assignment> {
    let mut out = seen.to_vec();
    for item in page {
        if let Some(row) = out.iter_mut().find(|row| row.id == item.id) {
            *row = item.clone();
        } else {
            out.push(item.clone());
        }
    }
    out
}

pub fn course_assignments(items: &[Assignment], course_id: &str) -> Vec<Assignment> {
    items
        .iter()
        .filter(|item| item.course_id == course_id)
        .cloned()
        .collect()
}

pub fn course_progress(items: &[Assignment], course_id: &str) -> Progress {
    progress_of(&course_assignments(items, course_id))
}

pub fn next_up(items: &[Assignment]) -> Vec<Assignment> {
    fn rank(state: &str) -> Option<u8> {
        match state {
            "in_progress" => Some(0),
            "assigned" => Some(1),
            _ => None,
        }
    }
    let mut out: Vec<Assignment> = items
        .iter()
        .filter(|item| rank(&item.state).is_some())
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        rank(&a.state)
            .cmp(&rank(&b.state))
            .then_with(|| a.due_date.is_empty().cmp(&b.due_date.is_empty()))
            .then_with(|| a.due_date.cmp(&b.due_date))
            .then_with(|| a.course_title.cmp(&b.course_title))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

fn assign_settle(controls: Option<&PurchaseControls>) -> bool {
    purchased(controls, CAP_ASSIGNMENTS, PurchasePurpose::SettleExisting)
}

fn result_settle(detail: &AssignmentDetail, controls: Option<&PurchaseControls>) -> bool {
    assign_settle(controls)
        && purchased(controls, CAP_RESULTS, PurchasePurpose::SettleExisting)
        && (detail.required_for.trim().is_empty()
            || purchased(controls, CAP_CERTIFICATES, PurchasePurpose::SettleExisting))
}

fn assign_new(controls: Option<&PurchaseControls>) -> bool {
    purchased(controls, CAP_ASSIGNMENTS, PurchasePurpose::NewWork)
        && purchased(controls, CAP_COURSES, PurchasePurpose::NewWork)
        && purchased(controls, CAP_LEARNER_REF, PurchasePurpose::NewWork)
}

pub fn actions_for(detail: &AssignmentDetail) -> Vec<AssignmentAction> {
    actions_for_purchased(detail, None)
}

pub fn actions_for_purchased(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
) -> Vec<AssignmentAction> {
    if !detail.can_write || detail.version < 1 {
        return Vec::new();
    }
    let state = detail.assignment.state.as_str();
    let own = !detail.actor_id.is_empty()
        && detail.learner_id == detail.actor_id
        && detail.learner_eligible;
    let mut out = Vec::new();
    if own && assign_settle(controls) && AssignmentAction::Start.allows(state) {
        out.push(AssignmentAction::Start);
    }
    if own && result_settle(detail, controls) && AssignmentAction::Complete.allows(state) {
        out.push(AssignmentAction::Complete);
    }
    if detail.can_review
        && result_settle(detail, controls)
        && AssignmentAction::Waive.allows(state)
    {
        out.push(AssignmentAction::Waive);
    }
    if detail.can_review && assign_settle(controls) && AssignmentAction::Cancel.allows(state) {
        out.push(AssignmentAction::Cancel);
    }
    out
}

pub fn effective_pick(detail: &AssignmentDetail, pick: AssignmentAction) -> AssignmentAction {
    effective_pick_purchased(detail, None, pick)
}

pub fn effective_pick_purchased(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    pick: AssignmentAction,
) -> AssignmentAction {
    let allowed = actions_for_purchased(detail, controls);
    if allowed.contains(&pick) {
        pick
    } else {
        allowed.first().copied().unwrap_or(pick)
    }
}

pub fn score_bps_of(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (text, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || frac.len() > 2
        || !frac.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let mut bps = whole.checked_mul(100)?;
    if !frac.is_empty() {
        let f: i64 = frac.parse().ok()?;
        bps += if frac.len() == 1 { f * 10 } else { f };
    }
    if (0..=10_000).contains(&bps) {
        Some(bps)
    } else {
        None
    }
}

pub fn attachment_ids_of(text: &str) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for token in text.split(|ch: char| ch == ',' || ch == ';' || ch.is_whitespace()) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        if token.encode_utf16().count() > 200 || token.chars().any(char::is_control) {
            return None;
        }
        out.push(token.to_owned());
    }
    if out.len() > 20 {
        return None;
    }
    Some(out)
}

fn cert_date_of(text: &str) -> Option<Option<String>> {
    let text = text.trim();
    if text.is_empty() {
        return Some(None);
    }
    if due_ok(text) {
        return Some(Some(text.to_owned()));
    }
    None
}

pub fn change_ok(
    action: AssignmentAction,
    attendance: &str,
    score: &str,
    evidence: &str,
    reason: &str,
    attachments: &str,
    valid_from: &str,
    expires_on: &str,
) -> bool {
    if !(3..=3000).contains(&reason.trim().chars().count()) {
        return false;
    }
    match action {
        AssignmentAction::Complete => {
            matches!(attendance, "attended" | "absent")
                && score_bps_of(score).is_some()
                && (3..=3000).contains(&evidence.trim().chars().count())
                && attachment_ids_of(attachments).is_some()
                && cert_date_of(valid_from).is_some()
                && cert_date_of(expires_on).is_some()
                && match (cert_date_of(valid_from), cert_date_of(expires_on)) {
                    (Some(Some(from)), Some(Some(until))) => until >= from,
                    _ => true,
                }
        }
        AssignmentAction::Waive => attachment_ids_of(attachments).is_some(),
        AssignmentAction::Start | AssignmentAction::Cancel => true,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeDraft {
    pub id: String,
    pub change: AssignmentChange,
    pub key: String,
}

pub(crate) fn mint_nonce_key(id: &str, version: i64, tag: &str) -> Option<String> {
    if id.is_empty() {
        return None;
    }
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let version = version.to_string();
    let key = erpx_client::wire::command_key("learn", &[id, &version, tag, &nonce]);
    if !erpx_client::wire::valid_command_key(&key) {
        return None;
    }
    Some(key)
}

fn mint_key(id: &str, version: i64, action: AssignmentAction) -> Option<String> {
    mint_nonce_key(id, version, action.wire())
}

#[allow(clippy::too_many_arguments)]
pub fn plan_draft(
    current: &Option<ChangeDraft>,
    detail: &AssignmentDetail,
    action: AssignmentAction,
    attendance: &str,
    score: &str,
    evidence: &str,
    reason: &str,
    attachments: &str,
    valid_from: &str,
    expires_on: &str,
) -> Option<ChangeDraft> {
    if !change_ok(
        action,
        attendance,
        score,
        evidence,
        reason,
        attachments,
        valid_from,
        expires_on,
    ) || !actions_for(detail).contains(&action)
    {
        return None;
    }
    let bound = matches!(action, AssignmentAction::Complete | AssignmentAction::Waive);
    let change = AssignmentChange {
        action,
        expected_version: detail.version,
        reason: reason.trim().to_owned(),
        attendance: if action == AssignmentAction::Complete {
            Some(attendance.trim().to_owned())
        } else {
            None
        },
        score_bps: if action == AssignmentAction::Complete {
            score_bps_of(score)
        } else {
            None
        },
        evidence: if action == AssignmentAction::Complete {
            Some(evidence.trim().to_owned())
        } else {
            None
        },
        attachment_set_ids: if bound {
            attachment_ids_of(attachments)?
        } else {
            Vec::new()
        },
        certificate_valid_from: if action == AssignmentAction::Complete {
            cert_date_of(valid_from)?
        } else {
            None
        },
        certificate_expires_on: if action == AssignmentAction::Complete {
            cert_date_of(expires_on)?
        } else {
            None
        },
    };
    if let Some(held) = current {
        if held.id == detail.assignment.id && held.change == change && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let key = mint_key(&detail.assignment.id, detail.version, action)?;
    Some(ChangeDraft {
        id: detail.assignment.id.clone(),
        change,
        key,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn plan_draft_purchased(
    current: &Option<ChangeDraft>,
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    action: AssignmentAction,
    attendance: &str,
    score: &str,
    evidence: &str,
    reason: &str,
    attachments: &str,
    valid_from: &str,
    expires_on: &str,
) -> Option<ChangeDraft> {
    if !actions_for_purchased(detail, controls).contains(&action) {
        return None;
    }
    plan_draft(
        current,
        detail,
        action,
        attendance,
        score,
        evidence,
        reason,
        attachments,
        valid_from,
        expires_on,
    )
}

pub fn can_revoke(detail: &AssignmentDetail) -> bool {
    if !detail.can_write || !detail.can_review || detail.version < 1 {
        return false;
    }
    match &detail.certificate {
        Some(cert) => {
            !cert.id.is_empty()
                && cert.revocation_id.is_empty()
                && cert.source_assignment_version >= 1
                && cert.source_assignment_version <= detail.version
        }
        None => false,
    }
}

pub fn can_revoke_purchased(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
) -> bool {
    can_revoke(detail)
        && purchased(controls, CAP_CERTIFICATES, PurchasePurpose::SettleExisting)
}

pub fn revoke_ok(reason: &str) -> bool {
    (8..=2000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokeDraft {
    pub id: String,
    pub certificate_id: String,
    pub revocation: CertificateRevocation,
    pub key: String,
}

pub fn plan_revoke(
    current: &Option<RevokeDraft>,
    detail: &AssignmentDetail,
    reason: &str,
) -> Option<RevokeDraft> {
    if !revoke_ok(reason) || !can_revoke(detail) {
        return None;
    }
    let cert = detail.certificate.as_ref()?;
    let revocation = CertificateRevocation {
        expected_assignment_version: cert.source_assignment_version,
        reason: reason.trim().to_owned(),
    };
    if let Some(held) = current {
        if held.id == detail.assignment.id
            && held.certificate_id == cert.id
            && held.revocation == revocation
            && !held.key.is_empty()
        {
            return Some(held.clone());
        }
    }
    let key = mint_nonce_key(&detail.assignment.id, cert.source_assignment_version, "revoke")?;
    Some(RevokeDraft {
        id: detail.assignment.id.clone(),
        certificate_id: cert.id.clone(),
        revocation,
        key,
    })
}

pub fn plan_revoke_purchased(
    current: &Option<RevokeDraft>,
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    reason: &str,
) -> Option<RevokeDraft> {
    if !can_revoke_purchased(detail, controls) {
        return None;
    }
    plan_revoke(current, detail, reason)
}

pub fn benefit_code_of(detail: &AssignmentDetail) -> Option<String> {
    detail
        .benefit_code
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub fn benefit_continuation_href(
    holding_slug: &str,
    detail: &AssignmentDetail,
) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 128
        || !slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
    {
        return None;
    }
    if detail.handoff.is_none() {
        return None;
    }
    benefit_code_of(detail)?;
    Some(format!(
        "/holdings/{slug}/people-organization/benefits/enrollments"
    ))
}

pub fn can_check_eligibility(detail: &AssignmentDetail) -> bool {
    detail.version >= 1
        && !detail.learner_id.trim().is_empty()
        && benefit_code_of(detail).is_some()
}

pub fn can_check_eligibility_purchased(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
) -> bool {
    can_check_eligibility(detail)
        && purchased(controls, CAP_CERTIFICATES, PurchasePurpose::History)
}

pub fn eligibility_ok(date: &str) -> bool {
    due_ok(date)
}

pub fn plan_eligibility(
    current: &Option<EligibilityQuery>,
    detail: &AssignmentDetail,
    effective_date: &str,
) -> Option<EligibilityQuery> {
    if !can_check_eligibility(detail) || !due_ok(effective_date) {
        return None;
    }
    let query = EligibilityQuery {
        person_id: detail.learner_id.trim().to_owned(),
        eligibility_code: benefit_code_of(detail)?,
        effective_date: effective_date.trim().to_owned(),
    };
    if let Some(held) = current {
        if held == &query {
            return Some(held.clone());
        }
    }
    Some(query)
}

pub fn plan_eligibility_purchased(
    current: &Option<EligibilityQuery>,
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    effective_date: &str,
) -> Option<EligibilityQuery> {
    if !can_check_eligibility_purchased(detail, controls) {
        return None;
    }
    plan_eligibility(current, detail, effective_date)
}

pub fn election_ok(election_id: &str) -> bool {
    let trimmed = election_id.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 256
        && !trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

pub fn can_consume(
    detail: &AssignmentDetail,
    facts: Option<&EligibilityFacts>,
    effective_date: &str,
    election_id: &str,
) -> bool {
    if !detail.can_write
        || detail.version < 1
        || !election_ok(election_id)
        || !due_ok(effective_date)
    {
        return false;
    }
    let Some(facts) = facts else {
        return false;
    };
    facts.eligible
        && facts.person_id == detail.learner_id.trim()
        && facts.effective_date == effective_date.trim()
        && benefit_code_of(detail).is_some_and(|code| code == facts.eligibility_code)
}

pub fn can_consume_purchased(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    facts: Option<&EligibilityFacts>,
    effective_date: &str,
    election_id: &str,
) -> bool {
    can_consume(detail, facts, effective_date, election_id)
        && purchased(controls, CAP_CERTIFICATES, PurchasePurpose::SettleExisting)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsumeDraft {
    pub request: BenefitConsumption,
    pub key: String,
}

pub fn plan_consume(
    current: &Option<ConsumeDraft>,
    detail: &AssignmentDetail,
    facts: Option<&EligibilityFacts>,
    election_id: &str,
    effective_date: &str,
) -> Option<ConsumeDraft> {
    if !can_consume(detail, facts, effective_date, election_id) {
        return None;
    }
    let request = BenefitConsumption {
        person_id: detail.learner_id.trim().to_owned(),
        required_code: benefit_code_of(detail)?,
        effective_date: effective_date.trim().to_owned(),
        election_id: election_id.trim().to_owned(),
    };
    if let Some(held) = current {
        if held.request == request && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let source_version = detail
        .certificate
        .as_ref()
        .filter(|certificate| certificate.source_assignment_version >= 1)
        .map(|certificate| certificate.source_assignment_version)
        .unwrap_or(detail.version);
    let key = mint_nonce_key(&request.election_id, source_version, "benefit-consume")?;
    Some(ConsumeDraft { request, key })
}

pub fn plan_consume_purchased(
    current: &Option<ConsumeDraft>,
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    facts: Option<&EligibilityFacts>,
    election_id: &str,
    effective_date: &str,
) -> Option<ConsumeDraft> {
    if !can_consume_purchased(detail, controls, facts, effective_date, election_id) {
        return None;
    }
    plan_consume(current, detail, facts, election_id, effective_date)
}

pub fn change_resumable(
    held: &Option<ChangeDraft>,
    error: Option<&LearnError>,
    detail: Option<&AssignmentDetail>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            detail.is_some_and(|detail| {
                draft.id == detail.assignment.id
                    && draft.change.expected_version == detail.version
                    && !draft.key.is_empty()
                    && actions_for_purchased(detail, controls).contains(&draft.change.action)
            })
        })
}

pub fn change_stale(
    held: &Option<ChangeDraft>,
    error: Option<&LearnError>,
    detail: Option<&AssignmentDetail>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error) && !change_resumable(held, error, detail, controls)
}

pub fn revoke_resumable(
    held: &Option<RevokeDraft>,
    error: Option<&LearnError>,
    detail: Option<&AssignmentDetail>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            detail.is_some_and(|detail| {
                draft.id == detail.assignment.id
                    && !draft.key.is_empty()
                    && revoke_ok(&draft.revocation.reason)
                    && can_revoke_purchased(detail, controls)
                    && detail.certificate.as_ref().is_some_and(|cert| {
                        draft.certificate_id == cert.id
                            && draft.revocation.expected_assignment_version
                                == cert.source_assignment_version
                    })
            })
        })
}

pub fn revoke_stale(
    held: &Option<RevokeDraft>,
    error: Option<&LearnError>,
    detail: Option<&AssignmentDetail>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error) && !revoke_resumable(held, error, detail, controls)
}

pub fn consume_resumable(
    held: &Option<ConsumeDraft>,
    error: Option<&LearnError>,
    detail: Option<&AssignmentDetail>,
    controls: Option<&PurchaseControls>,
    facts: Option<&EligibilityFacts>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            detail.is_some_and(|detail| {
                !draft.key.is_empty()
                    && draft.request.person_id == detail.learner_id.trim()
                    && benefit_code_of(detail)
                        .is_some_and(|code| code == draft.request.required_code)
                    && can_consume_purchased(
                        detail,
                        controls,
                        facts,
                        &draft.request.effective_date,
                        &draft.request.election_id,
                    )
            })
        })
}

pub fn consume_stale(
    held: &Option<ConsumeDraft>,
    error: Option<&LearnError>,
    detail: Option<&AssignmentDetail>,
    controls: Option<&PurchaseControls>,
    facts: Option<&EligibilityFacts>,
) -> bool {
    replay_held(held, error) && !consume_resumable(held, error, detail, controls, facts)
}

pub fn enroll_resumable(
    held: &Option<EnrollDraft>,
    error: Option<&LearnError>,
    course: Option<&Course>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && course.is_some_and(|course| {
                    access.is_some_and(|access| {
                        draft.course_id == course.id
                            && draft.request.course_id == course.id
                            && draft.request.course_version == course.version
                            && can_enroll_purchased(course, access, controls)
                            && enroll_ok(
                                &draft.request.learner_id,
                                &draft.request.due_date,
                                &draft.request.reason,
                                &access.people,
                            )
                    })
                })
        })
}

pub fn enroll_stale(
    held: &Option<EnrollDraft>,
    error: Option<&LearnError>,
    course: Option<&Course>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error) && !enroll_resumable(held, error, course, access, controls)
}

pub fn due_ok(text: &str) -> bool {
    let text = text.trim();
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let Ok(year) = text[0..4].parse::<i64>() else {
        return false;
    };
    let Ok(month) = text[5..7].parse::<i64>() else {
        return false;
    };
    let Ok(day) = text[8..10].parse::<i64>() else {
        return false;
    };
    if !(1900..=2200).contains(&year) || !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 28,
    };
    (1..=max_day).contains(&day)
}

pub fn day_ms(text: &str) -> Option<i64> {
    if !due_ok(text) {
        return None;
    }
    let text = text.trim();
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    let adjusted_year = if month <= 2 { year - 1 } else { year };
    let era = if adjusted_year >= 0 {
        adjusted_year
    } else {
        adjusted_year - 399
    } / 400;
    let year_of_era = adjusted_year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146097 + day_of_era - 719468;
    days.checked_mul(86_400_000)
}

pub fn can_enroll(course: &Course, access: &WorkspaceAccess) -> bool {
    can_enroll_purchased(course, access, None)
}

pub fn can_enroll_purchased(
    course: &Course,
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
) -> bool {
    access.can_write
        && access.can_review
        && assign_new(controls)
        && !course.id.is_empty()
        && course.version >= 1
        && course.state == "published"
}

pub fn enroll_ok(learner_id: &str, due: &str, reason: &str, people: &[Person]) -> bool {
    let learner_id = learner_id.trim();
    !learner_id.is_empty()
        && people.iter().any(|person| person.id == learner_id)
        && due_ok(due)
        && (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnrollDraft {
    pub course_id: String,
    pub request: AssignmentRequest,
    pub key: String,
}

pub fn plan_enroll(
    current: &Option<EnrollDraft>,
    course: &Course,
    access: &WorkspaceAccess,
    learner_id: &str,
    due: &str,
    reason: &str,
) -> Option<EnrollDraft> {
    if !can_enroll(course, access) || !enroll_ok(learner_id, due, reason, &access.people) {
        return None;
    }
    let request = AssignmentRequest {
        course_id: course.id.clone(),
        course_version: course.version,
        learner_id: learner_id.trim().to_owned(),
        due_date: due.trim().to_owned(),
        reason: reason.trim().to_owned(),
    };
    if let Some(held) = current {
        if held.course_id == course.id && held.request == request && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let key = mint_nonce_key(&course.id, course.version, "enroll")?;
    Some(EnrollDraft {
        course_id: course.id.clone(),
        request,
        key,
    })
}

pub fn plan_enroll_purchased(
    current: &Option<EnrollDraft>,
    course: &Course,
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
    learner_id: &str,
    due: &str,
    reason: &str,
) -> Option<EnrollDraft> {
    if !can_enroll_purchased(course, access, controls) {
        return None;
    }
    plan_enroll(current, course, access, learner_id, due, reason)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AssignmentRead {
    Detail(AssignmentDetail),
    Summary(Assignment),
}

async fn read_assignment(
    port: &dyn LearnPort,
    id: &str,
) -> Result<Option<AssignmentRead>, LearnError> {
    match port.get_assignment_detail(id).await {
        Ok(detail) => Ok(detail.map(AssignmentRead::Detail)),
        Err(error @ LearnError::Unavailable(_)) => {
            match port.get_assignment(id).await {
                Ok(Some(item)) if item.id == id => Ok(Some(AssignmentRead::Summary(item))),
                _ => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

fn assignment_summary(item: &Assignment) -> Element {
    let score = match item.score_bps {
        Some(_) => score_text(item.score_bps),
        None => "—".to_owned(),
    };
    let state = state_label(&item.state);
    rsx! {
        div {
            dl { class: "lrn-fields",
                div { class: "lrn-field", dt { "Course" } dd { "{item.course_title}" } }
                div { class: "lrn-field", dt { "Learner" } dd { "{item.learner_name}" } }
                div { class: "lrn-field", dt { "Due date" } dd { "{dash(&item.due_date)}" } }
                div { class: "lrn-field", dt { "State" } dd { "{state}" } }
                div { class: "lrn-field", dt { "Score" } dd { "{score}" } }
            }
            p { class: "lrn-muted", "Summary only — full enrollment details are unavailable in this workspace." }
        }
    }
}

pub(crate) fn progress_bar(progress: &Progress) -> Element {
    let pct = progress.pct;
    let text = progress_text(progress);
    rsx! {
        div { class: "lrn-progress",
            div { class: "lrn-bar", role: "progressbar", aria_label: "Course progress", aria_valuenow: "{pct}", aria_valuemin: "0", aria_valuemax: "100",
                div { class: "lrn-bar-fill", style: "width: {pct}%;" }
            }
            p { class: "lrn-muted lrn-progress-text", "{text}" }
        }
    }
}

fn enrollment_detail(detail: &AssignmentDetail, holding_slug: &str) -> Element {
    let assignment = &detail.assignment;
    let score = match assignment.score_bps {
        Some(_) => score_text(assignment.score_bps),
        None => "—".to_owned(),
    };
    let state = state_label(&assignment.state);
    let attendance = dash(&detail.attendance);
    let evidence = dash(&detail.result_evidence);
    let reason = dash(&detail.completion_reason);
    let required_for = dash(&detail.required_for);
    let version_text = if detail.version > 0 {
        detail.version.to_string()
    } else {
        "-".to_owned()
    };
    rsx! {
        div {
            dl { class: "lrn-fields",
                div { class: "lrn-field", dt { "Course" } dd { "{assignment.course_title}" } }
                div { class: "lrn-field", dt { "Learner" } dd { "{assignment.learner_name}" } }
                div { class: "lrn-field", dt { "Due date" } dd { "{assignment.due_date}" } }
                div { class: "lrn-field", dt { "State" } dd { "{state}" } }
                div { class: "lrn-field", dt { "Version" } dd { "{version_text}" } }
                div { class: "lrn-field", dt { "Score" } dd { "{score}" } }
                div { class: "lrn-field", dt { "Attendance" } dd { "{attendance}" } }
                div { class: "lrn-field", dt { "Result evidence" } dd { "{evidence}" } }
                div { class: "lrn-field", dt { "Completion reason" } dd { "{reason}" } }
                div { class: "lrn-field", dt { "Required for" } dd { "{required_for}" } }
            }
            h3 { class: "lrn-h3", "Progress history" }
            if detail.history.is_empty() {
                p { class: "lrn-muted", "No progress events recorded yet." }
            }
            if !detail.history.is_empty() {
                ol { class: "lrn-timeline",
                    for event in detail.history.clone() {
                        li { key: "{event.id}", class: "lrn-event",
                            span { class: "lrn-event-head", "{event.action} · {event.state}" }
                            span { class: "lrn-event-sub", "{event.reason}" }
                            span { class: "lrn-event-sub", "{event.actor_id} · {event.created_at}" }
                        }
                    }
                }
            }
            h3 { class: "lrn-h3", "Certificate" }
            if let Some(certificate) = &detail.certificate {
                dl { class: "lrn-fields",
                    div { class: "lrn-field", dt { "Kind" } dd { "{certificate.completion_kind}" } }
                    div { class: "lrn-field", dt { "Eligibility" } dd { "{certificate.eligibility_code}" } }
                    div { class: "lrn-field", dt { "Valid from" } dd { "{certificate.valid_from}" } }
                    div { class: "lrn-field", dt { "Expires" } dd { "{dash(&certificate.expires_on)}" } }
                    div { class: "lrn-field", dt { "Evidence" } dd { "{certificate.evidence_ref}" } }
                }
                if !certificate.revocation_id.is_empty() {
                    p { class: "lrn-error", role: "alert", "This certificate has been revoked." }
                }
            }
            if detail.certificate.is_none() {
                p { class: "lrn-muted", "No certificate issued for this enrollment yet." }
            }
            if let Some(handoff) = &detail.handoff {
                p { class: "lrn-muted", "Benefit handoff {handoff.status} · {handoff.eligibility_code} · source version {handoff.source_assignment_version}" }
            }
            if let Some(code) = &detail.benefit_code {
                p { class: "lrn-muted", "Benefit continuation available · {code}" }
            }
            if let Some(href) = benefit_continuation_href(holding_slug, detail) {
                a { class: "lrn-btn lrn-btn-ghost", href: "{href}", "Review your Benefits eligibility" }
                p { class: "lrn-muted", "Benefits checks the current employee, enrollment window and retained certificate before creating coverage." }
            }
        }
    }
}

pub struct ActionHandlers {
    pub pick: Callback<AssignmentAction>,
    pub attendance: Callback<String>,
    pub score: Callback<String>,
    pub evidence: Callback<String>,
    pub reason: Callback<String>,
    pub attachments: Callback<String>,
    pub valid_from: Callback<String>,
    pub expires_on: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn empty_text(detail: &AssignmentDetail) -> String {
    if !detail.can_write {
        "You do not have write access in this workspace, so no action can be recorded here. You can still view this enrollment.".to_owned()
    } else if detail.version < 1 {
        "Refresh this enrollment before recording an action.".to_owned()
    } else {
        format!(
            "No actions are available while this enrollment is {}.",
            state_label(&detail.assignment.state)
        )
    }
}

fn empty_text_for(detail: &AssignmentDetail, controls: Option<&PurchaseControls>) -> String {
    if !actions_for(detail).is_empty() && actions_for_purchased(detail, controls).is_empty() {
        return PACKAGE_TEXT.to_owned();
    }
    empty_text(detail)
}

#[allow(clippy::too_many_arguments)]

#[allow(clippy::too_many_arguments)]
fn enrollment_actions(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    pick: AssignmentAction,
    attendance: &str,
    score: &str,
    evidence: &str,
    reason: &str,
    attachments: &str,
    valid_from: &str,
    expires_on: &str,
    saving: bool,
    locked: bool,
    stale: bool,
    saved: Option<&AssignmentDetail>,
    error: Option<&LearnError>,
    h: ActionHandlers,
) -> Element {
    let actions = actions_for_purchased(detail, controls);
    let empty = empty_text_for(detail, controls);
    let ready_ok = change_ok(
        pick,
        attendance,
        score,
        evidence,
        reason,
        attachments,
        valid_from,
        expires_on,
    ) && actions.contains(&pick);
    let score_bad = pick == AssignmentAction::Complete && score_bps_of(score).is_none();
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "Record progress" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Saved" }
                    p { class: "lrn-muted", "{state_label(&done.assignment.state)} · version {done.version}" }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh enrollment" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if saved.is_none() {
                if actions.is_empty() {
                    p { class: "lrn-muted", "{empty}" }
                }
                if !actions.is_empty() {
                    div { class: "lrn-controls", role: "group", aria_label: "Enrollment action",
                        for act in actions.clone() {
                            button {
                                key: "{act.wire()}",
                                class: if act == pick { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                                aria_pressed: if act == pick { "true" } else { "false" },
                                disabled: saving || locked,
                                onclick: move |_| h.pick.call(act),
                                "{act.label()}"
                            }
                        }
                    }
                    if pick == AssignmentAction::Complete {
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-attendance", "Attendance" }
                                select {
                                    id: "lrn-attendance",
                                    class: "lrn-input",
                                    value: "{attendance}",
                                    disabled: saving || locked,
                                    onchange: move |event| h.attendance.call(event.value()),
                                    option { value: "attended", "Attended" }
                                    option { value: "absent", "Absent" }
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-score", "Score (%)" }
                                input {
                                    id: "lrn-score",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "90.5",
                                    value: "{score}",
                                    disabled: saving || locked,
                                    aria_invalid: if score_bad { "true" } else { "false" },
                                    aria_describedby: if score_bad { "lrn-score-error" } else { "" },
                                    oninput: move |event| h.score.call(event.value()),
                                }
                                if score_bad {
                                    p { id: "lrn-score-error", class: "lrn-error", role: "alert", "Enter a score from 0 to 100 with up to two decimals." }
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-evidence", "Result evidence" }
                                input {
                                    id: "lrn-evidence",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "What evidence supports this result?",
                                    value: "{evidence}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.evidence.call(event.value()),
                                }
                            }
                        }
                    }
                    if pick == AssignmentAction::Complete || pick == AssignmentAction::Waive {
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-attachments", "Evidence file sets (optional)" }
                                input {
                                    id: "lrn-attachments",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "file-set id, another id",
                                    value: "{attachments}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.attachments.call(event.value()),
                                }
                            }
                        }
                    }
                    if pick == AssignmentAction::Complete {
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-valid-from", "Certificate valid from (optional)" }
                                input {
                                    id: "lrn-valid-from",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "YYYY-MM-DD",
                                    value: "{valid_from}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.valid_from.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-expires-on", "Certificate expires on (optional)" }
                                input {
                                    id: "lrn-expires-on",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "YYYY-MM-DD",
                                    value: "{expires_on}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.expires_on.call(event.value()),
                                }
                            }
                        }
                    }
                    div { class: "lrn-form",
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-reason", "Reason" }
                            input {
                                id: "lrn-reason",
                                class: "lrn-input",
                                r#type: "text",
                                placeholder: "Why is this change being made?",
                                value: "{reason}",
                                disabled: saving || locked,
                                oninput: move |event| h.reason.call(event.value()),
                            }
                        }
                    }
                    div { class: "lrn-actions",
                        button {
                            class: "lrn-btn",
                            disabled: saving || stale || !ready_ok,
                            onclick: move |_| h.submit.call(()),
                            if saving { "Saving…" } else { "{pick.label()}" }
                        }
                        if saving {
                            span { class: "lrn-muted", role: "status", "Saving…" }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if locked {
                    {fail_block(error, h.retry)}
                }
                if stale {
                    {fail_plain(error)}
                    {held_stale_block(h.dismiss)}
                }
                if !locked && !stale {
                    {fail_plain(error)}
                }
            }
        }
    }
}

pub struct RevokeHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn certificate_revoke_block(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    reason: &str,
    saving: bool,
    locked: bool,
    stale: bool,
    saved: Option<&AssignmentDetail>,
    error: Option<&LearnError>,
    h: RevokeHandlers,
) -> Element {
    let show = match &detail.certificate {
        Some(cert) => cert.revocation_id.is_empty() || saved.is_some(),
        None => false,
    };
    let ready = revoke_ok(reason) && can_revoke_purchased(detail, controls);
    let revocable = can_revoke_purchased(detail, controls);
    let blocked_text = if can_revoke(detail) {
        PACKAGE_TEXT
    } else {
        "Only a reviewer with write access can revoke this certificate."
    };
    rsx! {
        if show {
            div { class: "lrn-actions-block",
                h3 { class: "lrn-h3", "Certificate revocation" }
                if let Some(done) = saved {
                    div { class: "lrn-notice", role: "status",
                        p { class: "lrn-notice-title", "Certificate revoked" }
                        p { class: "lrn-muted", "Enrollment version {done.version} · refresh to see the updated certificate." }
                        div { class: "lrn-actions",
                            button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh enrollment" }
                            button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                        }
                    }
                }
                if saved.is_none() {
                    if revocable {
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-revoke-reason", "Revocation reason" }
                                input {
                                    id: "lrn-revoke-reason",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Why is this certificate being revoked?",
                                    value: "{reason}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.reason.call(event.value()),
                                }
                            }
                        }
                        div { class: "lrn-actions",
                            button {
                                class: "lrn-btn",
                                disabled: saving || stale || !ready,
                                onclick: move |_| h.submit.call(()),
                                if saving { "Revoking…" } else { "Revoke certificate" }
                            }
                            if saving {
                                span { class: "lrn-muted", role: "status", "Revoking…" }
                            }
                        }
                    }
                    if !revocable {
                        p { class: "lrn-muted", "{blocked_text}" }
                    }
                }
                if let Some(error) = error {
                    if locked {
                        {fail_block(error, h.retry)}
                    }
                    if stale {
                        {fail_plain(error)}
                        {held_stale_block(h.dismiss)}
                    }
                    if !locked && !stale {
                        {fail_plain(error)}
                    }
                }
            }
        }
    }
}

pub struct BenefitHandlers {
    pub date: Callback<String>,
    pub election: Callback<String>,
    pub check: Callback<()>,
    pub consume: Callback<()>,
    pub refresh: Callback<()>,
    pub retry_check: Callback<()>,
    pub retry_consume: Callback<()>,
    pub dismiss: Callback<()>,
}

fn eligibility_cert_row(cert: &EligibilityCertificate) -> Element {
    let stamp = if cert.current {
        "Current"
    } else {
        "Not current"
    };
    let span_text = format!(
        "Valid {} – {} · certificate {}",
        cert.valid_from,
        dash(&cert.expires_on),
        cert.id
    );
    rsx! {
        li { class: "lrn-event",
            span { class: "lrn-event-head", "{cert.completion_kind} · {stamp}" }
            span { class: "lrn-event-sub", "{span_text}" }
            for use_row in cert.consumptions.clone() {
                span { key: "{use_row.id}", class: "lrn-event-sub", "Recorded for election {use_row.election_id}" }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn benefit_block(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    date: &str,
    election: &str,
    checking: bool,
    facts: Option<&EligibilityFacts>,
    missing: bool,
    consuming: bool,
    locked: bool,
    stale: bool,
    saved: Option<&BenefitReceipt>,
    check_error: Option<&LearnError>,
    consume_error: Option<&LearnError>,
    h: BenefitHandlers,
) -> Element {
    let code = benefit_code_of(detail).unwrap_or_default();
    let base_checkable = can_check_eligibility(detail);
    let checkable = can_check_eligibility_purchased(detail, controls);
    let ready = checkable && eligibility_ok(date);
    let eligible = facts.is_some_and(|value| value.eligible);
    let consumable = can_consume_purchased(detail, controls, facts, date, election);
    let settle = purchased(controls, CAP_CERTIFICATES, PurchasePurpose::SettleExisting);
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "Benefits continuation" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Benefit continuation recorded" }
                    p { class: "lrn-muted", "{done.eligibility_code} · election {done.election_id} · certificate {done.certificate_id}" }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh enrollment" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if saved.is_none() {
                if !checkable {
                    if base_checkable {
                        p { class: "lrn-muted", "{PACKAGE_TEXT}" }
                    }
                    if !base_checkable && code.is_empty() {
                        p { class: "lrn-muted", "No benefit continuation code is available for this enrollment yet." }
                    }
                    if !base_checkable && !code.is_empty() {
                        p { class: "lrn-muted", "Refresh this enrollment before checking eligibility." }
                    }
                }
                if checkable {
                    p { class: "lrn-muted", "Required code {code}" }
                    div { class: "lrn-form",
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-benefit-date", "Benefit start date" }
                            input {
                                id: "lrn-benefit-date",
                                class: "lrn-input",
                                r#type: "text",
                                placeholder: "2026-01-15",
                                value: "{date}",
                                disabled: checking || consuming || locked,
                                oninput: move |event| h.date.call(event.value()),
                            }
                        }
                    }
                    div { class: "lrn-actions",
                        button {
                            class: "lrn-btn",
                            disabled: checking || consuming || !ready,
                            onclick: move |_| h.check.call(()),
                            if checking { "Checking…" } else { "Check eligibility" }
                        }
                        if checking {
                            span { class: "lrn-muted", role: "status", "Checking…" }
                        }
                    }
                }
                if let Some(error) = check_error {
                    {fail_block(error, h.retry_check)}
                }
                if missing {
                    p { class: "lrn-muted", "No eligibility handoff was found for this learner and code." }
                }
                if let Some(value) = facts {
                    if value.eligible {
                        div { class: "lrn-notice", role: "status",
                            p { class: "lrn-notice-title", "Eligible on {value.effective_date}" }
                            p { class: "lrn-muted", "A current certificate covers this benefit start date." }
                        }
                    }
                    if !value.eligible {
                        p { class: "lrn-muted", "Not eligible on {value.effective_date} — no current certificate covers this date." }
                    }
                    ol { class: "lrn-timeline",
                        for cert in value.certificates.clone() {
                            {eligibility_cert_row(&cert)}
                        }
                    }
                }
                if eligible {
                    if detail.can_write && settle {
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-benefit-election", "Benefits election ID" }
                                input {
                                    id: "lrn-benefit-election",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Election ID from Benefits",
                                    value: "{election}",
                                    disabled: consuming || locked,
                                    oninput: move |event| h.election.call(event.value()),
                                }
                            }
                        }
                        div { class: "lrn-actions",
                            button {
                                class: "lrn-btn",
                                disabled: consuming || checking || stale || !consumable,
                                onclick: move |_| h.consume.call(()),
                                if consuming { "Recording…" } else { "Record benefit continuation" }
                            }
                            if consuming {
                                span { class: "lrn-muted", role: "status", "Recording…" }
                            }
                        }
                    }
                    if !detail.can_write {
                        p { class: "lrn-muted", "Only a user with write access can record a benefit continuation." }
                    }
                    if detail.can_write && !settle {
                        p { class: "lrn-muted", "{PACKAGE_TEXT}" }
                    }
                }
                if facts.is_some() && !eligible {
                    p { class: "lrn-muted", "Recording unlocks after a check shows this learner is eligible on the entered date." }
                }
                if let Some(error) = consume_error {
                    if locked && consumable {
                        {fail_block(error, h.retry_consume)}
                    }
                    if stale {
                        {fail_plain(error)}
                        {held_stale_block(h.dismiss)}
                    }
                    if !(locked && consumable) && !stale {
                        {fail_plain(error)}
                    }
                }
            }
        }
    }
}

pub struct EnrollHandlers {
    pub learner: Callback<String>,
    pub due: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

pub(crate) fn enroll_block(
    course: &Course,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
    learner: &str,
    due: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    stale: bool,
    saved: Option<&Assignment>,
    error: Option<&LearnError>,
    h: EnrollHandlers,
) -> Element {
    let enrollable = match access {
        Some(value) => can_enroll_purchased(course, value, controls),
        None => false,
    };
    let ready = match access {
        Some(value) => enroll_ok(learner, due, reason, &value.people),
        None => false,
    } && enrollable;
    let people: Vec<Person> = match access {
        Some(value) => value.people.clone(),
        None => Vec::new(),
    };
    let blocked_text = if course.state != "published" {
        "Enrollments open when this course is published."
    } else if access.is_some_and(|value| can_enroll(course, value)) && !assign_new(controls) {
        PACKAGE_TEXT
    } else {
        "Only a reviewer with write access can enroll learners."
    };
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "Enroll a learner" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Enrollment created" }
                    p { class: "lrn-muted", "{done.learner_name} · due {done.due_date} · {state_label(&done.state)}" }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh course" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if saved.is_none() {
                if access.is_none() {
                    p { class: "lrn-muted", "Loading enrollment options…" }
                }
                if let Some(value) = access {
                    if !enrollable {
                        p { class: "lrn-muted", "{blocked_text}" }
                    }
                    if enrollable {
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-enroll-learner", "Learner" }
                                select {
                                    id: "lrn-enroll-learner",
                                    class: "lrn-input",
                                    value: "{learner}",
                                    disabled: saving || locked,
                                    onchange: move |event| h.learner.call(event.value()),
                                    option { value: "", "Choose learner" }
                                    for person in people.clone() {
                                        option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                    }
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-enroll-due", "Due date" }
                                input {
                                    id: "lrn-enroll-due",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "2026-01-15",
                                    value: "{due}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.due.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-enroll-reason", "Reason" }
                                input {
                                    id: "lrn-enroll-reason",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Why is this learner being enrolled?",
                                    value: "{reason}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.reason.call(event.value()),
                                }
                            }
                        }
                        if value.people.is_empty() {
                            p { class: "lrn-muted", "No learners are available in this workspace yet." }
                        }
                        div { class: "lrn-actions",
                            button {
                                class: "lrn-btn",
                                disabled: saving || stale || !ready,
                                onclick: move |_| h.submit.call(()),
                                if saving { "Enrolling…" } else { "Enroll learner" }
                            }
                            if saving {
                                span { class: "lrn-muted", role: "status", "Enrolling…" }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if locked {
                    {fail_block(error, h.retry)}
                }
                if stale {
                    {fail_plain(error)}
                    {held_stale_block(h.dismiss)}
                }
                if !locked && !stale {
                    {fail_plain(error)}
                }
            }
        }
    }
}

pub struct AssignHandlers {
    pub course: Callback<String>,
    pub learner: Callback<String>,
    pub due: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn assign_block(
    courses: &[Course],
    selected: Option<&Course>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
    course_pick: &str,
    learner: &str,
    due: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    stale: bool,
    saved: Option<&Assignment>,
    error: Option<&LearnError>,
    h: AssignHandlers,
) -> Element {
    let published = published_courses(courses);
    let enrollable = match (selected, access) {
        (Some(course), Some(value)) => can_enroll_purchased(course, value, controls),
        _ => false,
    };
    let ready = match access {
        Some(value) => enroll_ok(learner, due, reason, &value.people),
        None => false,
    } && enrollable;
    let people: Vec<Person> = match access {
        Some(value) => value.people.clone(),
        None => Vec::new(),
    };
    let package_blocked = match (selected, access) {
        (Some(course), Some(value)) => can_enroll(course, value) && !assign_new(controls),
        _ => false,
    };
    let blocked_text = if published.is_empty() {
        "No published courses are available to assign yet.".to_owned()
    } else if selected.is_none() {
        "Choose a published course to assign.".to_owned()
    } else if package_blocked {
        PACKAGE_TEXT.to_owned()
    } else {
        "Only a reviewer with write access can assign courses.".to_owned()
    };
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "Assign course" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Enrollment created" }
                    p { class: "lrn-muted", "{done.course_title} · {done.learner_name} · due {done.due_date} · {state_label(&done.state)}" }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh assignments" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if saved.is_none() {
                if access.is_none() {
                    p { class: "lrn-muted", "Loading enrollment options…" }
                }
                if let Some(value) = access {
                    if !enrollable {
                        p { class: "lrn-muted", "{blocked_text}" }
                    }
                    div { class: "lrn-form",
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-assign-course", "Course" }
                            select {
                                id: "lrn-assign-course",
                                class: "lrn-input",
                                value: "{course_pick}",
                                disabled: saving || locked,
                                onchange: move |event| h.course.call(event.value()),
                                option { value: "", "Choose course" }
                                for course in published.clone() {
                                    option { key: "{course.id}", value: "{course.id}", "{course.title}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-assign-learner", "Learner" }
                            select {
                                id: "lrn-assign-learner",
                                class: "lrn-input",
                                value: "{learner}",
                                disabled: saving || locked || selected.is_none(),
                                onchange: move |event| h.learner.call(event.value()),
                                option { value: "", "Choose learner" }
                                for person in people.clone() {
                                    option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-assign-due", "Due date" }
                            input {
                                id: "lrn-assign-due",
                                class: "lrn-input",
                                r#type: "text",
                                placeholder: "2026-01-15",
                                value: "{due}",
                                disabled: saving || locked || selected.is_none(),
                                oninput: move |event| h.due.call(event.value()),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-assign-reason", "Reason" }
                            input {
                                id: "lrn-assign-reason",
                                class: "lrn-input",
                                r#type: "text",
                                placeholder: "Why is this learner being enrolled?",
                                value: "{reason}",
                                disabled: saving || locked || selected.is_none(),
                                oninput: move |event| h.reason.call(event.value()),
                            }
                        }
                    }
                    if enrollable && value.people.is_empty() {
                        p { class: "lrn-muted", "No learners are available in this workspace yet." }
                    }
                    div { class: "lrn-actions",
                        button {
                            class: "lrn-btn",
                            disabled: saving || stale || !ready,
                            onclick: move |_| h.submit.call(()),
                            if saving { "Enrolling…" } else { "Assign course" }
                        }
                        if saving {
                            span { class: "lrn-muted", role: "status", "Enrolling…" }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if locked {
                    {fail_block(error, h.retry)}
                }
                if stale {
                    {fail_plain(error)}
                    {held_stale_block(h.dismiss)}
                }
                if !locked && !stale {
                    {fail_plain(error)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentList(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let mut scope_sig = use_signal(|| learn_scope(&port, &holding_slug, ""));
    let scope_now = learn_scope(&port, &holding_slug, "");
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_assignments().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut filter = use_signal(|| None::<String>);
    let mut search = use_signal(String::new);
    let mut queue_cursor = use_signal(|| None::<AssignmentQueueCursor>);
    let mut queue_seen = use_signal(Vec::<Assignment>::new);
    let mut queue_seen_key = use_signal(String::new);
    let twelfth = port.clone();
    let queue = use_resource(move || {
        let p = twelfth.clone();
        let mut seen = queue_seen;
        let mut seen_key = queue_seen_key;
        async move {
            let fetched = scope_sig.read().clone();
            let query = assignment_queue_query_of(
                &search.read().clone(),
                filter.read().clone(),
                queue_cursor.read().clone(),
                false,
            );
            let key = format!(
                "{}|{}|{}",
                fetched,
                query.search.as_deref().unwrap_or(""),
                query.status.as_deref().unwrap_or("")
            );
            let out = { p.list_assignment_queue(&query).await };
            let settled = settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await;
            if let Ok(page) = &settled.1 {
                let base = if seen_key.peek().as_str() == key.as_str() {
                    seen.read().clone()
                } else {
                    Vec::new()
                };
                seen.set(assignment_queue_merge(&base, &page.items));
                seen_key.set(key);
            }
            settled
        }
    });
    let mut action_pick = use_signal(|| AssignmentAction::Start);
    let mut attendance = use_signal(|| "attended".to_owned());
    let mut score_text_in = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut attach_text = use_signal(String::new);
    let mut cert_from_text = use_signal(String::new);
    let mut cert_until_text = use_signal(String::new);
    let mut draft = use_signal(|| None::<ChangeDraft>);
    let mut revoke_reason = use_signal(String::new);
    let mut revoke_draft = use_signal(|| None::<RevokeDraft>);
    let mut benefit_date = use_signal(String::new);
    let mut benefit_election = use_signal(String::new);
    let mut eligibility_draft = use_signal(|| None::<EligibilityQuery>);
    let mut benefit_draft = use_signal(|| None::<ConsumeDraft>);
    let mut assign_pick = use_signal(String::new);
    let mut assign_learner = use_signal(String::new);
    let mut assign_due = use_signal(String::new);
    let mut assign_reason = use_signal(String::new);
    let mut assign_draft = use_signal(|| None::<EnrollDraft>);
    let fourth = port.clone();
    let write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .change_assignment(&want.id, &want.change, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let revoke_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = revoke_draft.read().clone();
            match current {
                Some(want) => p
                    .revoke_certificate(
                        &want.id,
                        &want.certificate_id,
                        &want.revocation,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_assignment_detail(&id).await,
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let sixth = port.clone();
    let eligibility_read = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = eligibility_draft.read().clone();
            match current {
                Some(want) => p.get_eligibility_facts(&want).await,
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let seventh = port.clone();
    let benefit_write = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = benefit_draft.read().clone();
            match current {
                Some(want) => p.consume_benefit(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let eighth = port.clone();
    let purchases = use_resource(move || {
        let p = eighth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_purchase_controls().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let ninth = port.clone();
    let course_options = use_resource(move || {
        let p = ninth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_courses().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let tenth = port.clone();
    let access = use_resource(move || {
        let p = tenth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_workspace_access().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let eleventh = port.clone();
    let assign_write = use_resource(move || {
        let p = eleventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = assign_draft.read().clone();
            match current {
                Some(want) => p.create_assignment(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        picked.set(None);
        queue_cursor.set(None);
        draft.set(None);
        revoke_draft.set(None);
        eligibility_draft.set(None);
        benefit_draft.set(None);
        assign_draft.set(None);
    }
    let got = list.read();
    let (items, list_error) = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let (denied, gate_pending) = {
        let got_access_check = access.read();
        let access_pending = matches!(scoped_view((*got_access_check).as_ref(), &scope_now), View::Wait);
        let access_check = match scoped_view((*got_access_check).as_ref(), &scope_now) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let got_purchases_check = purchases.read();
        let purchases_pending = matches!(scoped_view((*got_purchases_check).as_ref(), &scope_now), View::Wait);
        let purchases_check = match scoped_view((*got_purchases_check).as_ref(), &scope_now) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        (
            matches!(
                access_check,
                Some(LearnError::Unauthorized | LearnError::Forbidden)
            ) || matches!(
                purchases_check,
                Some(LearnError::Unauthorized | LearnError::Forbidden)
            ),
            access_pending || purchases_pending,
        )
    };
    let active_filter = filter.read().clone();
    let search_now = search.read().clone();
    let states = states_of(&items);
    let got_queue = queue.read();
    let (queue_items, queue_error, queue_ready, queue_next) = match scoped_view((*got_queue).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None, true, page.next.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), true, None),
        View::Wait => (Vec::new(), None, false, None),
    };
    let queue_key_now = format!(
        "{}|{}|{}",
        scope_now,
        search_now.trim(),
        active_filter.as_deref().unwrap_or("")
    );
    let queue_items = if queue_seen_key.read().as_str() == queue_key_now.as_str()
        && !queue_seen.read().is_empty()
    {
        queue_seen.read().clone()
    } else {
        queue_items
    };
    let rows = queue_items.iter().map(assignment_row).collect::<Vec<Row>>();
    let rows = if denied || gate_pending || !queue_ready { Vec::new() } else { rows };
    let want = picked.read().clone();
    let want = if denied || gate_pending { None } else { want };
    let got_record = record.read();
    let got_write = write.read();
    let saved_detail = match scoped_view((*got_write).as_ref(), &scope_now) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let write_error = match scoped_view((*got_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && write.pending();
    let got_revoke = revoke_write.read();
    let revoke_saved = match scoped_view((*got_revoke).as_ref(), &scope_now) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let revoke_error = match scoped_view((*got_revoke).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let revoke_saving = revoke_draft.read().is_some() && revoke_write.pending();
    let revoke_reason_now = revoke_reason.read().clone();
    let shown_detail = match scoped_view((*got_record).as_ref(), &scope_now) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let got_purchases = purchases.read();
    let (shown_purchases, _) = purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let purchases_error = match scoped_view((*got_purchases).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let act_now = match &shown_detail {
        Some(detail) => effective_pick_purchased(detail, shown_purchases.as_ref(), action_pick.read().clone()),
        None => action_pick.read().clone(),
    };
    let attendance_now = attendance.read().clone();
    let score_now = score_text_in.read().clone();
    let evidence_now = evidence_text.read().clone();
    let reason_now = reason.read().clone();
    let attach_now = attach_text.read().clone();
    let cert_from_now = cert_from_text.read().clone();
    let cert_until_now = cert_until_text.read().clone();
    let refresh_both = Callback::new(move |_: ()| {
        queue_cursor.set(None);
        queue_seen.set(Vec::<Assignment>::new());
        queue_seen_key.set(String::new());
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        let mut q = queue;
        q.restart();
        draft.set(None);
        reason.set(String::new());
        score_text_in.set(String::new());
        evidence_text.set(String::new());
        attach_text.set(String::new());
        cert_from_text.set(String::new());
        cert_until_text.set(String::new());
        revoke_draft.set(None);
        revoke_reason.set(String::new());
        benefit_draft.set(None);
        benefit_election.set(String::new());
        benefit_date.set(String::new());
        eligibility_draft.set(None);
        let mut bw = benefit_write;
        bw.restart();
        let mut er = eligibility_read;
        er.restart();
        let mut w = write;
        w.restart();
        let mut rw = revoke_write;
        rw.restart();
    });
    let retry_write = {
        let shown_for_retry = shown_detail.clone();
        let purchases_for_retry = shown_purchases.clone();
        let error_for_retry = write_error.clone();
        let draft_for_retry = draft;
        Callback::new(move |_: ()| {
            if submit_busy(write.pending()) {
                return;
            }
            if !change_resumable(
                &draft_for_retry.read().clone(),
                error_for_retry.as_ref(),
                shown_for_retry.as_ref(),
                purchases_for_retry.as_ref(),
            ) {
                return;
            }
            let mut r = write;
            r.restart();
        })
    };
    let handlers = ActionHandlers {
        pick: Callback::new(move |act: AssignmentAction| action_pick.set(act)),
        attendance: Callback::new(move |value: String| attendance.set(value)),
        score: Callback::new(move |value: String| score_text_in.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        attachments: Callback::new(move |value: String| attach_text.set(value)),
        valid_from: Callback::new(move |value: String| cert_from_text.set(value)),
        expires_on: Callback::new(move |value: String| cert_until_text.set(value)),
        submit: {
            let shown_for_submit = shown_detail.clone();
            let purchases_for_submit = shown_purchases.clone();
            let att_for_submit = attendance_now.clone();
            let score_for_submit = score_now.clone();
            let evidence_for_submit = evidence_now.clone();
            let reason_for_submit = reason_now.clone();
            let attach_for_submit = attach_now.clone();
            let from_for_submit = cert_from_now.clone();
            let until_for_submit = cert_until_now.clone();
            let error_for_submit = write_error.clone();
            let write_for_submit = write;
            let mut draft_for_submit = draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_submit.pending()) {
                    return;
                }
                if change_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    shown_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_draft_purchased(
                    &draft_for_submit.read().clone(),
                    &detail,
                    purchases_for_submit.as_ref(),
                    act_now,
                    &att_for_submit,
                    &score_for_submit,
                    &evidence_for_submit,
                    &reason_for_submit,
                    &attach_for_submit,
                    &from_for_submit,
                    &until_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: refresh_both,
        retry: retry_write,
        dismiss: {
            let write_for_dismiss = write;
            let record_for_dismiss = record;
            let list_for_dismiss = list;
            let queue_for_dismiss = queue;
            Callback::new(move |_: ()| {
                draft.set(None);
                reason.set(String::new());
                score_text_in.set(String::new());
                evidence_text.set(String::new());
                attach_text.set(String::new());
                cert_from_text.set(String::new());
                cert_until_text.set(String::new());
                queue_cursor.set(None);
                queue_seen.set(Vec::<Assignment>::new());
                queue_seen_key.set(String::new());
                let mut r = record_for_dismiss;
                r.restart();
                let mut l = list_for_dismiss;
                l.restart();
                let mut q = queue_for_dismiss;
                q.restart();
                let mut w = write_for_dismiss;
                w.restart();
            })
        },
    };
    let revoke_refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        let mut q = queue;
        q.restart();
        draft.set(None);
        reason.set(String::new());
        score_text_in.set(String::new());
        evidence_text.set(String::new());
        attach_text.set(String::new());
        cert_from_text.set(String::new());
        cert_until_text.set(String::new());
        revoke_draft.set(None);
        revoke_reason.set(String::new());
        benefit_draft.set(None);
        benefit_election.set(String::new());
        benefit_date.set(String::new());
        eligibility_draft.set(None);
        let mut bw = benefit_write;
        bw.restart();
        let mut er = eligibility_read;
        er.restart();
        let mut w = write;
        w.restart();
        let mut rw = revoke_write;
        rw.restart();
    });
    let revoke_handlers = RevokeHandlers {
        reason: Callback::new(move |value: String| revoke_reason.set(value)),
        submit: {
            let shown_for_revoke = shown_detail.clone();
            let purchases_for_revoke = shown_purchases.clone();
            let reason_for_revoke = revoke_reason_now.clone();
            let error_for_revoke = revoke_error.clone();
            let revoke_write_for_submit = revoke_write;
            let mut revoke_draft_for_submit = revoke_draft;
            Callback::new(move |_: ()| {
                if revoke_resumable(
                    &revoke_draft_for_submit.read().clone(),
                    error_for_revoke.as_ref(),
                    shown_for_revoke.as_ref(),
                    purchases_for_revoke.as_ref(),
                ) {
                    let mut r = revoke_write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_revoke.clone() else {
                    return;
                };
                if replay_held(&revoke_draft_for_submit.read().clone(), error_for_revoke.as_ref()) {
                    return;
                }
                let Some(planned) = plan_revoke_purchased(
                    &revoke_draft_for_submit.read().clone(),
                    &detail,
                    purchases_for_revoke.as_ref(),
                    &reason_for_revoke,
                ) else {
                    return;
                };
                revoke_draft_for_submit.set(Some(planned));
                let mut r = revoke_write_for_submit;
                r.restart();
            })
        },
        refresh: revoke_refresh,
        retry: {
            let shown_for_retry = shown_detail.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = revoke_error.clone();
            let revoke_write_for_retry = revoke_write;
            let revoke_draft_for_retry = revoke_draft;
            Callback::new(move |_: ()| {
                if !revoke_resumable(
                    &revoke_draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    shown_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = revoke_write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let revoke_write_for_dismiss = revoke_write;
            Callback::new(move |_: ()| {
                revoke_draft.set(None);
                revoke_reason.set(String::new());
                let mut r = revoke_write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_eligibility = eligibility_read.read();
    let shown_facts = match scoped_view((*got_eligibility).as_ref(), &scope_now) {
        View::Ready(Some(facts)) => Some(facts.clone()),
        _ => None,
    };
    let facts_missing = matches!(scoped_view((*got_eligibility).as_ref(), &scope_now), View::Ready(None))
        && eligibility_draft.read().is_some();
    let check_error = match scoped_view((*got_eligibility).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let checking = eligibility_draft.read().is_some() && eligibility_read.pending();
    let got_benefit = benefit_write.read();
    let saved_receipt = match scoped_view((*got_benefit).as_ref(), &scope_now) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let benefit_error = match scoped_view((*got_benefit).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let consuming = benefit_draft.read().is_some() && benefit_write.pending();
    let benefit_date_now = benefit_date.read().clone();
    let benefit_election_now = benefit_election.read().clone();
    let benefit_handlers = BenefitHandlers {
        date: Callback::new(move |value: String| benefit_date.set(value)),
        election: Callback::new(move |value: String| benefit_election.set(value)),
        check: {
            let shown_for_check = shown_detail.clone();
            let purchases_for_check = shown_purchases.clone();
            let date_for_check = benefit_date_now.clone();
            let read_for_check = eligibility_read;
            let mut draft_for_check = eligibility_draft;
            Callback::new(move |_: ()| {
                let Some(detail) = shown_for_check.clone() else {
                    return;
                };
                let Some(planned) = plan_eligibility_purchased(
                    &draft_for_check.read().clone(),
                    &detail,
                    purchases_for_check.as_ref(),
                    &date_for_check,
                ) else {
                    return;
                };
                draft_for_check.set(Some(planned));
                let mut r = read_for_check;
                r.restart();
            })
        },
        consume: {
            let shown_for_consume = shown_detail.clone();
            let purchases_for_consume = shown_purchases.clone();
            let facts_for_consume = shown_facts.clone();
            let election_for_consume = benefit_election_now.clone();
            let date_for_consume = benefit_date_now.clone();
            let error_for_consume = benefit_error.clone();
            let write_for_consume = benefit_write;
            let mut draft_for_consume = benefit_draft;
            Callback::new(move |_: ()| {
                if consume_resumable(
                    &draft_for_consume.read().clone(),
                    error_for_consume.as_ref(),
                    shown_for_consume.as_ref(),
                    purchases_for_consume.as_ref(),
                    facts_for_consume.as_ref(),
                ) {
                    let mut r = write_for_consume;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_consume.clone() else {
                    return;
                };
                if replay_held(&draft_for_consume.read().clone(), error_for_consume.as_ref()) {
                    return;
                }
                let Some(planned) = plan_consume_purchased(
                    &draft_for_consume.read().clone(),
                    &detail,
                    purchases_for_consume.as_ref(),
                    facts_for_consume.as_ref(),
                    &election_for_consume,
                    &date_for_consume,
                ) else {
                    return;
                };
                draft_for_consume.set(Some(planned));
                let mut r = write_for_consume;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            let mut r = record;
            r.restart();
            let mut l = list;
            l.restart();
            let mut q = queue;
            q.restart();
            benefit_draft.set(None);
            benefit_election.set(String::new());
            let mut w = benefit_write;
            w.restart();
            let mut e = eligibility_read;
            e.restart();
        }),
        retry_check: {
            let read_for_retry = eligibility_read;
            Callback::new(move |_: ()| {
                let mut r = read_for_retry;
                r.restart();
            })
        },
        retry_consume: {
            let shown_for_retry = shown_detail.clone();
            let purchases_for_retry = shown_purchases.clone();
            let facts_for_retry = shown_facts.clone();
            let error_for_retry = benefit_error.clone();
            let write_for_retry = benefit_write;
            let draft_for_retry = benefit_draft;
            Callback::new(move |_: ()| {
                if !consume_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    shown_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                    facts_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = benefit_write;
            Callback::new(move |_: ()| {
                benefit_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_assign_courses = course_options.read();
    let (shown_courses, courses_error) = match scoped_view((*got_assign_courses).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let got_access = access.read();
    let shown_access = match scoped_view((*got_access).as_ref(), &scope_now) {
        View::Ready(value) => Some(value.clone()),
        _ => None,
    };
    let access_error = match scoped_view((*got_access).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let denied_error = if matches!(access_error, Some(LearnError::Unauthorized | LearnError::Forbidden)) {
        access_error.clone()
    } else {
        purchases_error.clone()
    };
    let got_assign_write = assign_write.read();
    let saved_assign = match scoped_view((*got_assign_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let assign_fail = match scoped_view((*got_assign_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let assign_saving = assign_draft.read().is_some() && assign_write.pending();
    let assign_pick_now = assign_pick.read().clone();
    let assign_course_now = assign_course_of(&shown_courses, &assign_pick_now);
    let assign_learner_now = assign_learner.read().clone();
    let assign_due_now = assign_due.read().clone();
    let assign_reason_now = assign_reason.read().clone();
    let assign_handlers = AssignHandlers {
        course: Callback::new(move |value: String| assign_pick.set(value)),
        learner: Callback::new(move |value: String| assign_learner.set(value)),
        due: Callback::new(move |value: String| assign_due.set(value)),
        reason: Callback::new(move |value: String| assign_reason.set(value)),
        submit: {
            let course_for_submit = assign_course_now.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let learner_for_submit = assign_learner_now.clone();
            let due_for_submit = assign_due_now.clone();
            let reason_for_submit = assign_reason_now.clone();
            let error_for_submit = assign_fail.clone();
            let write_for_submit = assign_write;
            let mut draft_for_submit = assign_draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_submit.pending()) {
                    return;
                }
                if enroll_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    course_for_submit.as_ref(),
                    access_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(course) = course_for_submit.clone() else {
                    return;
                };
                let Some(value) = access_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_enroll_purchased(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
                    purchases_for_submit.as_ref(),
                    &learner_for_submit,
                    &due_for_submit,
                    &reason_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            let mut l = list;
            l.restart();
            let mut q = queue;
            q.restart();
            let mut c = course_options;
            c.restart();
            let mut a = access;
            a.restart();
            assign_draft.set(None);
            assign_pick.set(String::new());
            assign_learner.set(String::new());
            assign_due.set(String::new());
            assign_reason.set(String::new());
            let mut w = assign_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = assign_course_now.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = assign_fail.clone();
            let write_for_retry = assign_write;
            let draft_for_retry = assign_draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_retry.pending()) {
                    return;
                }
                if !enroll_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    course_for_retry.as_ref(),
                    access_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = assign_write;
            Callback::new(move |_: ()| {
                assign_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let retry_assign_courses = Callback::new(move |_: ()| {
        let mut r = course_options;
        r.restart();
    });
    let retry_access = Callback::new(move |_: ()| {
        let mut r = access;
        r.restart();
    });
    let retry_denied = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut q = queue;
        q.restart();
        let mut a = access;
        a.restart();
        let mut p = purchases;
        p.restart();
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut q = queue;
        q.restart();
    });
    let retry_queue = Callback::new(move |_: ()| {
        let mut q = queue;
        q.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let change_pick_held = replay_held(&draft.read().clone(), write_error.as_ref());
    let revoke_pick_held = replay_held(&revoke_draft.read().clone(), revoke_error.as_ref());
    let benefit_pick_held = replay_held(&benefit_draft.read().clone(), benefit_error.as_ref());
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Assignments", &holding_slug)}
            section { class: "lrn-card", aria_label: "Assignments",
                h2 { class: "lrn-h2", "Assignments" }
                if (waiting || gate_pending) && !denied && list_error.is_none() {
                    p { class: "lrn-muted", "Loading…" }
                }
                if !denied {
                    if let Some(error) = &list_error {
                        {fail_block(error, retry_list)}
                    }
                    if let Some(error) = &queue_error {
                        {fail_block(error, retry_queue)}
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !items.is_empty() {
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-assignment-search", "Search assignments" }
                        input {
                            id: "lrn-assignment-search",
                            class: "lrn-input",
                            r#type: "text",
                            maxlength: "120",
                            placeholder: "Search this view",
                            value: "{search_now}",
                            oninput: move |event| {
                                search.set(event.value());
                                queue_cursor.set(None);
                                let mut q = queue;
                                q.restart();
                            },
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !states.is_empty() {
                    div { class: "lrn-controls", role: "group", aria_label: "Filter by state",
                        button {
                            class: if active_filter.is_none() { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                            aria_pressed: if active_filter.is_none() { "true" } else { "false" },
                            onclick: move |_| {
                                filter.set(None);
                                queue_cursor.set(None);
                                let mut q = queue;
                                q.restart();
                            },
                            "All"
                        }
                        for state in states.clone() {
                            {
                                let label = state_label(&state);
                                let active = active_filter.as_deref() == Some(state.as_str());
                                let value = state.clone();
                                rsx! {
                                    button {
                                        key: "{state}",
                                        class: if active { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                                        aria_pressed: if active { "true" } else { "false" },
                                        onclick: move |_| {
                                            filter.set(Some(value.clone()));
                                            queue_cursor.set(None);
                                            let mut q = queue;
                                            q.restart();
                                        },
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && items.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No assignments yet" }
                        p { class: "lrn-muted", "New assignments will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !items.is_empty() && rows.is_empty() && queue_ready && !search_now.trim().is_empty() {
                    p { class: "lrn-muted", "No assignments match your search." }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !items.is_empty() && rows.is_empty() && queue_ready && search_now.trim().is_empty() {
                    p { class: "lrn-muted", "No enrollments in this state." }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                if pick_blocked(&[change_pick_held, revoke_pick_held, benefit_pick_held]) {
                                    return;
                                }
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                reason.set(String::new());
                                score_text_in.set(String::new());
                                evidence_text.set(String::new());
                                attach_text.set(String::new());
                                cert_from_text.set(String::new());
                                cert_until_text.set(String::new());
                                revoke_draft.set(None);
                                revoke_reason.set(String::new());
                                benefit_draft.set(None);
                                benefit_election.set(String::new());
                                benefit_date.set(String::new());
                                eligibility_draft.set(None);
                                let mut bw = benefit_write;
                                bw.restart();
                                let mut er = eligibility_read;
                                er.restart();
                                let mut w = write;
                                w.restart();
                                let mut rw = revoke_write;
                                rw.restart();
                            },
                            span {
                                span { class: "lrn-row-title", "{row.title}" }
                                span { class: "lrn-row-sub", "{row.sub}" }
                            }
                            span { class: "lrn-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && queue_error.is_none() && queue_next.is_some() {
                    div { class: "lrn-actions",
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            disabled: queue.pending(),
                            onclick: move |_| {
                                queue_cursor.set(queue_next.clone());
                                let mut q = queue;
                                q.restart();
                            },
                            "Load more assignments"
                        }
                    }
                }
                if denied {
                    if let Some(error) = &denied_error {
                        {fail_block(error, retry_denied)}
                    }
                }
                if !denied {
                    if let Some(error) = &courses_error {
                        {fail_block(error, retry_assign_courses)}
                    }
                    if let Some(error) = &access_error {
                        {fail_block(error, retry_access)}
                    }
                }
                if !denied && !gate_pending {
                    {assign_block(&shown_courses, assign_course_now.as_ref(), shown_access.as_ref(), shown_purchases.as_ref(), &assign_pick_now, &assign_learner_now, &assign_due_now, &assign_reason_now, assign_saving, enroll_resumable(&assign_draft.read().clone(), assign_fail.as_ref(), assign_course_now.as_ref(), shown_access.as_ref(), shown_purchases.as_ref()), enroll_stale(&assign_draft.read().clone(), assign_fail.as_ref(), assign_course_now.as_ref(), shown_access.as_ref(), shown_purchases.as_ref()), saved_assign.as_ref(), assign_fail.as_ref(), assign_handlers)}
                }
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Assignment record",
                    h2 { class: "lrn-h2", "Assignment {id}" }
                    match scoped_view((*got_record).as_ref(), &scope_now) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! { {enrollment_detail(detail, &holding_slug)} {enrollment_actions(detail, shown_purchases.as_ref(), act_now, &attendance_now, &score_now, &evidence_now, &reason_now, &attach_now, &cert_from_now, &cert_until_now, saving, change_resumable(&draft.read().clone(), write_error.as_ref(), Some(detail), shown_purchases.as_ref()), change_stale(&draft.read().clone(), write_error.as_ref(), Some(detail), shown_purchases.as_ref()), saved_detail.as_ref(), write_error.as_ref(), handlers)} {certificate_revoke_block(detail, shown_purchases.as_ref(), &revoke_reason_now, revoke_saving, revoke_resumable(&revoke_draft.read().clone(), revoke_error.as_ref(), Some(detail), shown_purchases.as_ref()), revoke_stale(&revoke_draft.read().clone(), revoke_error.as_ref(), Some(detail), shown_purchases.as_ref()), revoke_saved.as_ref(), revoke_error.as_ref(), revoke_handlers)} {benefit_block(detail, shown_purchases.as_ref(), &benefit_date_now, &benefit_election_now, checking, shown_facts.as_ref(), facts_missing, consuming, consume_resumable(&benefit_draft.read().clone(), benefit_error.as_ref(), Some(detail), shown_purchases.as_ref(), shown_facts.as_ref()), consume_stale(&benefit_draft.read().clone(), benefit_error.as_ref(), Some(detail), shown_purchases.as_ref(), shown_facts.as_ref()), saved_receipt.as_ref(), check_error.as_ref(), benefit_error.as_ref(), benefit_handlers)} },
                        View::Ready(None) => not_found("Assignment not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentRecord(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut scope_sig = use_signal(|| learn_scope(&port, &holding_slug, &id));
    let mut want_sig = use_signal(|| id.clone());
    let scope_now = learn_scope(&port, &holding_slug, &id);
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let want = want_sig.read().clone();
            let out = { read_assignment(p.as_ref(), &want).await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut action_pick = use_signal(|| AssignmentAction::Start);
    let mut attendance = use_signal(|| "attended".to_owned());
    let mut score_text_in = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut attach_text = use_signal(String::new);
    let mut cert_from_text = use_signal(String::new);
    let mut cert_until_text = use_signal(String::new);
    let mut draft = use_signal(|| None::<ChangeDraft>);
    let mut revoke_reason = use_signal(String::new);
    let mut revoke_draft = use_signal(|| None::<RevokeDraft>);
    let mut benefit_date = use_signal(String::new);
    let mut benefit_election = use_signal(String::new);
    let mut eligibility_draft = use_signal(|| None::<EligibilityQuery>);
    let mut benefit_draft = use_signal(|| None::<ConsumeDraft>);
    let mut assignment_baseline = use_signal(|| None::<LearnAssignmentDraft>);
    let guard_ctx = try_consume_context::<LearnGuard>();
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .change_assignment(&want.id, &want.change, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let third = port.clone();
    let revoke_write = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = revoke_draft.read().clone();
            match current {
                Some(want) => p
                    .revoke_certificate(
                        &want.id,
                        &want.certificate_id,
                        &want.revocation,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fourth = port.clone();
    let eligibility_read = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = eligibility_draft.read().clone();
            match current {
                Some(want) => p.get_eligibility_facts(&want).await,
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let benefit_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = benefit_draft.read().clone();
            match current {
                Some(want) => p.consume_benefit(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let seventh = port.clone();
    let purchases = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_purchase_controls().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut doc_target = use_signal(|| None::<(String, i64)>);
    let sixth = port.clone();
    let docs = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            match doc_target.read().clone() {
                Some((doc_id, doc_version)) => {
                    p.list_certificate_documents(&doc_id, doc_version)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut doc_picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut doc_add_draft = use_signal(|| None::<DocumentAddDraft>);
    let mut doc_bind_draft = use_signal(|| None::<DocumentBindDraft>);
    let doc_port_a = port.clone();
    let doc_available = use_resource(move || {
        let p = doc_port_a.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.document_upload_available().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let doc_pick_read = use_resource(move || {
        let picked = doc_picked;
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type) if (1..=10_485_760u64).contains(&size) => {
                            match data.read_bytes().await {
                                Ok(bytes) => {
                                    match UploadFile::new(name, media_type, bytes.to_vec()) {
                                        Some(file) => Ok(Some(file)),
                                        None => Err(
                                            "Select a PDF or image between 1 byte and 10 MB."
                                                .to_owned(),
                                        ),
                                    }
                                }
                                Err(_) => Err("The selected file could not be read.".to_owned()),
                            }
                        }
                        _ => Err("Select a PDF or image between 1 byte and 10 MB.".to_owned()),
                    }
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let doc_port_b = port.clone();
    let doc_write = use_resource(move || {
        let p = doc_port_b.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = doc_add_draft.read().clone();
            match current {
                Some(want) => {
                    p.add_certificate_document(
                        &want.file,
                        &want.target_id,
                        want.expected_version,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let doc_port_c = port.clone();
    let doc_bind_write = use_resource(move || {
        let p = doc_port_c.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = doc_bind_draft.read().clone();
            match current {
                Some(want) => {
                    p.bind_certificate_documents(
                        &want.set_id,
                        &want.target_id,
                        want.expected_version,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    use_effect(move || {
        let effect_scope = scope_sig.read().clone();
        let got_purchases = purchases.read();
        let (controls, ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &effect_scope));
        let got_record = record.read();
        let shown = match scoped_view((*got_record).as_ref(), &effect_scope) {
            View::Ready(Some(AssignmentRead::Detail(detail))) => Some(detail.clone()),
            _ => None,
        };
        let got_docs = docs.read();
        let read_page = match scoped_view((*got_docs).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let got_write = doc_write.read();
        let write_page = match scoped_view((*got_write).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let got_bind = doc_bind_write.read();
        let bind_page = match scoped_view((*got_bind).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let effective = bind_page.or(write_page).or(read_page);
        let want = shown.as_ref().and_then(|detail| {
            certificate_doc_target_at(
                detail,
                controls.as_ref(),
                ready,
                doc_target_version(effective.as_ref(), detail.version),
            )
        });
        if doc_target.read().clone() != want {
            doc_target.set(want);
            let mut d = docs;
            d.restart();
        }
    });
    let mut course_want = use_signal(|| None::<String>);
    let course_port = port.clone();
    let course_read = use_resource(move || {
        let p = course_port.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            match course_want.read().clone() {
                Some(course_id) => p.get_course(&course_id).await,
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    use_effect(move || {
        let effect_scope = scope_sig.read().clone();
        let want = match &*record.read() {
            Some((tag, Ok(Some(AssignmentRead::Detail(detail))))) if *tag == effect_scope => {
                Some(detail.assignment.course_id.clone())
            }
            _ => None,
        };
        if course_want.read().clone() != want {
            course_want.set(want);
            let mut r = course_read;
            r.restart();
        }
    });
    let cdoc_access_port = port.clone();
    let cdoc_access = use_resource(move || {
        let p = cdoc_access_port.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_workspace_access().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut cdoc_target = use_signal(|| None::<(String, i64)>);
    let cdoc_port_a = port.clone();
    let cdocs = use_resource(move || {
        let p = cdoc_port_a.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            match cdoc_target.read().clone() {
                Some((doc_id, doc_version)) => {
                    p.list_course_documents(&doc_id, doc_version).await.map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut cdoc_picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut cdoc_add_draft = use_signal(|| None::<DocumentAddDraft>);
    let mut cdoc_bind_draft = use_signal(|| None::<DocumentBindDraft>);
    let cdoc_pick_read = use_resource(move || {
        let picked = cdoc_picked;
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type) if (1..=10_485_760u64).contains(&size) => {
                            match data.read_bytes().await {
                                Ok(bytes) => {
                                    match UploadFile::new(name, media_type, bytes.to_vec()) {
                                        Some(file) => Ok(Some(file)),
                                        None => Err(
                                            "Select a PDF or image between 1 byte and 10 MB."
                                                .to_owned(),
                                        ),
                                    }
                                }
                                Err(_) => Err("The selected file could not be read.".to_owned()),
                            }
                        }
                        _ => Err("Select a PDF or image between 1 byte and 10 MB.".to_owned()),
                    }
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let cdoc_port_b = port.clone();
    let cdoc_write = use_resource(move || {
        let p = cdoc_port_b.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = cdoc_add_draft.read().clone();
            match current {
                Some(want) => {
                    p.add_course_document(
                        &want.file,
                        &want.target_id,
                        want.expected_version,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let cdoc_port_c = port.clone();
    let cdoc_bind_write = use_resource(move || {
        let p = cdoc_port_c.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = cdoc_bind_draft.read().clone();
            match current {
                Some(want) => {
                    p.bind_course_documents(
                        &want.set_id,
                        &want.target_id,
                        want.expected_version,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    use_effect(move || {
        let effect_scope = scope_sig.read().clone();
        let got_purchases = purchases.read();
        let (controls, ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &effect_scope));
        let got_course = course_read.read();
        let shown = match scoped_view((*got_course).as_ref(), &effect_scope) {
            View::Ready(Some(course)) => Some(course.clone()),
            _ => None,
        };
        let got_docs = cdocs.read();
        let read_page = match scoped_view((*got_docs).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let got_write = cdoc_write.read();
        let write_page = match scoped_view((*got_write).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let got_bind = cdoc_bind_write.read();
        let bind_page = match scoped_view((*got_bind).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let effective = bind_page.or(write_page).or(read_page);
        let want = shown.as_ref().and_then(|course| {
            course_doc_target_at(
                shown.as_ref(),
                controls.as_ref(),
                ready,
                doc_target_version(effective.as_ref(), course.version),
            )
        });
        if cdoc_target.read().clone() != want {
            cdoc_target.set(want);
            let mut d = cdocs;
            d.restart();
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        draft.set(None);
        revoke_draft.set(None);
        eligibility_draft.set(None);
        benefit_draft.set(None);
        doc_target.set(None);
        doc_picked.set(None);
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        course_want.set(None);
        cdoc_target.set(None);
        cdoc_picked.set(None);
        cdoc_add_draft.set(None);
        cdoc_bind_draft.set(None);
        assignment_baseline.set(None);
    }
    if *want_sig.peek() != id {
        want_sig.set(id.clone());
    }
    let got = record.read();
    let got_write = write.read();
    let saved_detail = match scoped_view((*got_write).as_ref(), &scope_now) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let write_error = match scoped_view((*got_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && write.pending();
    let got_revoke = revoke_write.read();
    let revoke_saved = match scoped_view((*got_revoke).as_ref(), &scope_now) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let revoke_error = match scoped_view((*got_revoke).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let revoke_saving = revoke_draft.read().is_some() && revoke_write.pending();
    let revoke_reason_now = revoke_reason.read().clone();
    let shown_detail = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(Some(AssignmentRead::Detail(detail))) => Some(detail.clone()),
        _ => None,
    };
    let got_purchases = purchases.read();
    let (shown_purchases, purchases_ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let act_now = match &shown_detail {
        Some(detail) => effective_pick_purchased(detail, shown_purchases.as_ref(), action_pick.read().clone()),
        None => action_pick.read().clone(),
    };
    let attendance_now = attendance.read().clone();
    let score_now = score_text_in.read().clone();
    let evidence_now = evidence_text.read().clone();
    let reason_now = reason.read().clone();
    let attach_now = attach_text.read().clone();
    let cert_from_now = cert_from_text.read().clone();
    let cert_until_now = cert_until_text.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        draft.set(None);
        reason.set(String::new());
        score_text_in.set(String::new());
        evidence_text.set(String::new());
        attach_text.set(String::new());
        cert_from_text.set(String::new());
        cert_until_text.set(String::new());
        revoke_draft.set(None);
        revoke_reason.set(String::new());
        benefit_draft.set(None);
        benefit_election.set(String::new());
        benefit_date.set(String::new());
        eligibility_draft.set(None);
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        cdoc_add_draft.set(None);
        cdoc_bind_draft.set(None);
        let mut bw = benefit_write;
        bw.restart();
        let mut er = eligibility_read;
        er.restart();
        let mut w = write;
        w.restart();
        let mut rw = revoke_write;
        rw.restart();
        let mut dw = doc_write;
        dw.restart();
        let mut db = doc_bind_write;
        db.restart();
        let mut d = docs;
        d.restart();
        let mut cw = cdoc_write;
        cw.restart();
        let mut cb = cdoc_bind_write;
        cb.restart();
        let mut cd = cdocs;
        cd.restart();
        let mut cr = course_read;
        cr.restart();
    });
    let retry_write = {
        let shown_for_retry = shown_detail.clone();
        let purchases_for_retry = shown_purchases.clone();
        let error_for_retry = write_error.clone();
        let draft_for_retry = draft;
        Callback::new(move |_: ()| {
            if submit_busy(write.pending()) {
                return;
            }
            if !change_resumable(
                &draft_for_retry.read().clone(),
                error_for_retry.as_ref(),
                shown_for_retry.as_ref(),
                purchases_for_retry.as_ref(),
            ) {
                return;
            }
            let mut r = write;
            r.restart();
        })
    };
    let handlers = ActionHandlers {
        pick: Callback::new(move |act: AssignmentAction| action_pick.set(act)),
        attendance: Callback::new(move |value: String| attendance.set(value)),
        score: Callback::new(move |value: String| score_text_in.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        attachments: Callback::new(move |value: String| attach_text.set(value)),
        valid_from: Callback::new(move |value: String| cert_from_text.set(value)),
        expires_on: Callback::new(move |value: String| cert_until_text.set(value)),
        submit: {
            let shown_for_submit = shown_detail.clone();
            let purchases_for_submit = shown_purchases.clone();
            let att_for_submit = attendance_now.clone();
            let score_for_submit = score_now.clone();
            let evidence_for_submit = evidence_now.clone();
            let reason_for_submit = reason_now.clone();
            let attach_for_submit = attach_now.clone();
            let from_for_submit = cert_from_now.clone();
            let until_for_submit = cert_until_now.clone();
            let error_for_submit = write_error.clone();
            let write_for_submit = write;
            let mut draft_for_submit = draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_submit.pending()) {
                    return;
                }
                if change_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    shown_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_draft_purchased(
                    &draft_for_submit.read().clone(),
                    &detail,
                    purchases_for_submit.as_ref(),
                    act_now,
                    &att_for_submit,
                    &score_for_submit,
                    &evidence_for_submit,
                    &reason_for_submit,
                    &attach_for_submit,
                    &from_for_submit,
                    &until_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: refresh_record,
        retry: retry_write,
        dismiss: {
            let write_for_dismiss = write;
            Callback::new(move |_: ()| {
                draft.set(None);
                reason.set(String::new());
                score_text_in.set(String::new());
                evidence_text.set(String::new());
                attach_text.set(String::new());
                cert_from_text.set(String::new());
                cert_until_text.set(String::new());
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let revoke_refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        draft.set(None);
        reason.set(String::new());
        score_text_in.set(String::new());
        evidence_text.set(String::new());
        attach_text.set(String::new());
        cert_from_text.set(String::new());
        cert_until_text.set(String::new());
        revoke_draft.set(None);
        revoke_reason.set(String::new());
        benefit_draft.set(None);
        benefit_election.set(String::new());
        benefit_date.set(String::new());
        eligibility_draft.set(None);
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        let mut bw = benefit_write;
        bw.restart();
        let mut er = eligibility_read;
        er.restart();
        let mut w = write;
        w.restart();
        let mut rw = revoke_write;
        rw.restart();
        let mut dw = doc_write;
        dw.restart();
        let mut db = doc_bind_write;
        db.restart();
    });
    let revoke_handlers = RevokeHandlers {
        reason: Callback::new(move |value: String| revoke_reason.set(value)),
        submit: {
            let shown_for_revoke = shown_detail.clone();
            let purchases_for_revoke = shown_purchases.clone();
            let reason_for_revoke = revoke_reason_now.clone();
            let error_for_revoke = revoke_error.clone();
            let revoke_write_for_submit = revoke_write;
            let mut revoke_draft_for_submit = revoke_draft;
            Callback::new(move |_: ()| {
                if revoke_resumable(
                    &revoke_draft_for_submit.read().clone(),
                    error_for_revoke.as_ref(),
                    shown_for_revoke.as_ref(),
                    purchases_for_revoke.as_ref(),
                ) {
                    let mut r = revoke_write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_revoke.clone() else {
                    return;
                };
                if replay_held(&revoke_draft_for_submit.read().clone(), error_for_revoke.as_ref()) {
                    return;
                }
                let Some(planned) = plan_revoke_purchased(
                    &revoke_draft_for_submit.read().clone(),
                    &detail,
                    purchases_for_revoke.as_ref(),
                    &reason_for_revoke,
                ) else {
                    return;
                };
                revoke_draft_for_submit.set(Some(planned));
                let mut r = revoke_write_for_submit;
                r.restart();
            })
        },
        refresh: revoke_refresh,
        retry: {
            let shown_for_retry = shown_detail.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = revoke_error.clone();
            let revoke_write_for_retry = revoke_write;
            let revoke_draft_for_retry = revoke_draft;
            Callback::new(move |_: ()| {
                if !revoke_resumable(
                    &revoke_draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    shown_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = revoke_write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let revoke_write_for_dismiss = revoke_write;
            Callback::new(move |_: ()| {
                revoke_draft.set(None);
                revoke_reason.set(String::new());
                let mut r = revoke_write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_eligibility = eligibility_read.read();
    let shown_facts = match scoped_view((*got_eligibility).as_ref(), &scope_now) {
        View::Ready(Some(facts)) => Some(facts.clone()),
        _ => None,
    };
    let facts_missing = matches!(scoped_view((*got_eligibility).as_ref(), &scope_now), View::Ready(None))
        && eligibility_draft.read().is_some();
    let check_error = match scoped_view((*got_eligibility).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let checking = eligibility_draft.read().is_some() && eligibility_read.pending();
    let got_benefit = benefit_write.read();
    let saved_receipt = match scoped_view((*got_benefit).as_ref(), &scope_now) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let benefit_error = match scoped_view((*got_benefit).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let consuming = benefit_draft.read().is_some() && benefit_write.pending();
    let benefit_date_now = benefit_date.read().clone();
    let benefit_election_now = benefit_election.read().clone();
    let benefit_handlers = BenefitHandlers {
        date: Callback::new(move |value: String| benefit_date.set(value)),
        election: Callback::new(move |value: String| benefit_election.set(value)),
        check: {
            let shown_for_check = shown_detail.clone();
            let purchases_for_check = shown_purchases.clone();
            let date_for_check = benefit_date_now.clone();
            let read_for_check = eligibility_read;
            let mut draft_for_check = eligibility_draft;
            Callback::new(move |_: ()| {
                let Some(detail) = shown_for_check.clone() else {
                    return;
                };
                let Some(planned) = plan_eligibility_purchased(
                    &draft_for_check.read().clone(),
                    &detail,
                    purchases_for_check.as_ref(),
                    &date_for_check,
                ) else {
                    return;
                };
                draft_for_check.set(Some(planned));
                let mut r = read_for_check;
                r.restart();
            })
        },
        consume: {
            let shown_for_consume = shown_detail.clone();
            let purchases_for_consume = shown_purchases.clone();
            let facts_for_consume = shown_facts.clone();
            let election_for_consume = benefit_election_now.clone();
            let date_for_consume = benefit_date_now.clone();
            let error_for_consume = benefit_error.clone();
            let write_for_consume = benefit_write;
            let mut draft_for_consume = benefit_draft;
            Callback::new(move |_: ()| {
                if consume_resumable(
                    &draft_for_consume.read().clone(),
                    error_for_consume.as_ref(),
                    shown_for_consume.as_ref(),
                    purchases_for_consume.as_ref(),
                    facts_for_consume.as_ref(),
                ) {
                    let mut r = write_for_consume;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_consume.clone() else {
                    return;
                };
                if replay_held(&draft_for_consume.read().clone(), error_for_consume.as_ref()) {
                    return;
                }
                let Some(planned) = plan_consume_purchased(
                    &draft_for_consume.read().clone(),
                    &detail,
                    purchases_for_consume.as_ref(),
                    facts_for_consume.as_ref(),
                    &election_for_consume,
                    &date_for_consume,
                ) else {
                    return;
                };
                draft_for_consume.set(Some(planned));
                let mut r = write_for_consume;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            let mut r = record;
            r.restart();
            benefit_draft.set(None);
            benefit_election.set(String::new());
            let mut w = benefit_write;
            w.restart();
            let mut e = eligibility_read;
            e.restart();
        }),
        retry_check: {
            let read_for_retry = eligibility_read;
            Callback::new(move |_: ()| {
                let mut r = read_for_retry;
                r.restart();
            })
        },
        retry_consume: {
            let shown_for_retry = shown_detail.clone();
            let purchases_for_retry = shown_purchases.clone();
            let facts_for_retry = shown_facts.clone();
            let error_for_retry = benefit_error.clone();
            let write_for_retry = benefit_write;
            let draft_for_retry = benefit_draft;
            Callback::new(move |_: ()| {
                if !consume_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    shown_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                    facts_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = benefit_write;
            Callback::new(move |_: ()| {
                benefit_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_docs = docs.read();
    let docs_page = match scoped_view((*got_docs).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let docs_error = match scoped_view((*got_docs).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let docs_blocked = purchases_ready
        && shown_detail.as_ref().is_some_and(|detail| {
            can_read_certificate_documents(detail)
                && !can_read_certificate_documents_purchased(detail, shown_purchases.as_ref())
        });
    let docs_waiting = ((*got_docs).is_none() && doc_target.read().is_some())
        || (shown_detail
            .as_ref()
            .is_some_and(can_read_certificate_documents)
            && !purchases_ready);
    let retry_docs = Callback::new(move |_: ()| {
        let mut d = docs;
        d.restart();
    });
    let got_doc_available = doc_available.read();
    let doc_upload_ok = matches!(scoped_view((*got_doc_available).as_ref(), &scope_now), View::Ready(true));
    let doc_ready_file = match &*doc_pick_read.read() {
        Some((tag, Ok(Some(file)))) if *tag == scope_now => Some(file.clone()),
        _ => None,
    };
    let doc_pick_error = match &*doc_pick_read.read() {
        Some((tag, Err(message))) if *tag == scope_now => Some(message.clone()),
        _ => None,
    };
    let got_doc_write = doc_write.read();
    let doc_saved = match scoped_view((*got_doc_write).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let doc_fail = match scoped_view((*got_doc_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_doc_bind = doc_bind_write.read();
    let doc_bind_saved = match scoped_view((*got_doc_bind).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let doc_bind_fail = match scoped_view((*got_doc_bind).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let doc_effective_page = doc_bind_saved
        .clone()
        .or_else(|| doc_saved.clone())
        .or_else(|| docs_page.clone());
    let doc_version = shown_detail
        .as_ref()
        .map(|detail| doc_target_version(doc_effective_page.as_ref(), detail.version));
    let doc_add_held = revoke_saved.is_none()
        && shown_detail.as_ref().is_some_and(|detail| {
            doc_add_resumable(
                &doc_add_draft.read().clone(),
                &detail.assignment.id,
                doc_version.unwrap_or(detail.version),
                doc_fail.as_ref(),
            )
        });
    let doc_bind_held = revoke_saved.is_none()
        && shown_detail.as_ref().is_some_and(|detail| {
            doc_effective_page
                .as_ref()
                .and_then(can_bind_document_set)
                .is_some_and(|set_id| {
                    doc_bind_resumable(
                        &doc_bind_draft.read().clone(),
                        &set_id,
                        &detail.assignment.id,
                        doc_version.unwrap_or(detail.version),
                        doc_bind_fail.as_ref(),
                    )
                })
        });
    let doc_held = doc_add_held || doc_bind_held;
    let doc_busy = (doc_add_draft.read().is_some() && doc_write.pending())
        || (doc_bind_draft.read().is_some() && doc_bind_write.pending());
    let doc_manageable = purchases_ready
        && revoke_saved.is_none()
        && shown_detail.as_ref().is_some_and(|detail| {
            can_manage_certificate_documents(detail, shown_purchases.as_ref())
        });
    let doc_handlers = DocumentManageHandlers {
        pick: {
            let pick_read = doc_pick_read;
            Callback::new(move |data: dioxus::html::FileData| {
                doc_picked.set(Some(data));
                let mut r = pick_read;
                r.restart();
            })
        },
        submit: {
            let detail_for_submit = shown_detail.clone();
            let purchases_for_submit = shown_purchases.clone();
            let ready_for_submit = purchases_ready && revoke_saved.is_none();
            let version_for_submit = doc_version;
            let file_for_submit = doc_ready_file.clone();
            let error_for_submit = doc_fail.clone();
            let write_for_submit = doc_write;
            let mut draft_for_submit = doc_add_draft;
            Callback::new(move |_: ()| {
                let Some(detail) = detail_for_submit.clone() else {
                    return;
                };
                if !ready_for_submit
                    || !can_manage_certificate_documents(
                        &detail,
                        purchases_for_submit.as_ref(),
                    )
                {
                    return;
                }
                if doc_add_resumable(
                    &draft_for_submit.read().clone(),
                    &detail.assignment.id,
                    version_for_submit.unwrap_or(detail.version),
                    error_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(file) = file_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_document_add(
                    &draft_for_submit.read().clone(),
                    &detail.assignment.id,
                    version_for_submit.unwrap_or(detail.version),
                    &file,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        bind: {
            let detail_for_bind = shown_detail.clone();
            let version_for_bind = doc_version;
            let purchases_for_bind = shown_purchases.clone();
            let ready_for_bind = purchases_ready && revoke_saved.is_none();
            let page_for_bind = doc_effective_page.clone();
            let error_for_bind = doc_bind_fail.clone();
            let write_for_bind = doc_bind_write;
            let mut draft_for_bind = doc_bind_draft;
            Callback::new(move |set_id: String| {
                let Some(detail) = detail_for_bind.clone() else {
                    return;
                };
                if !ready_for_bind
                    || !can_manage_certificate_documents(&detail, purchases_for_bind.as_ref())
                {
                    return;
                }
                if doc_bind_resumable(
                    &draft_for_bind.read().clone(),
                    &set_id,
                    &detail.assignment.id,
                    version_for_bind.unwrap_or(detail.version),
                    error_for_bind.as_ref(),
                ) {
                    let mut r = write_for_bind;
                    r.restart();
                    return;
                }
                let Some(page) = page_for_bind.clone() else {
                    return;
                };
                if replay_held(&draft_for_bind.read().clone(), error_for_bind.as_ref()) {
                    return;
                }
                let Some(planned) = plan_document_bind(
                    &draft_for_bind.read().clone(),
                    &page,
                    &detail.assignment.id,
                    version_for_bind.unwrap_or(detail.version),
                ) else {
                    return;
                };
                draft_for_bind.set(Some(planned));
                let mut r = write_for_bind;
                r.restart();
            })
        },
        retry: {
            let write_for_retry = doc_write;
            let bind_for_retry = doc_bind_write;
            let docs_for_retry = docs;
            let add_held = doc_add_held && doc_manageable;
            let bind_held = doc_bind_held && doc_manageable;
            let add_stale = replay_held(&doc_add_draft.read().clone(), doc_fail.as_ref())
                && !doc_add_held;
            let bind_stale =
                replay_held(&doc_bind_draft.read().clone(), doc_bind_fail.as_ref())
                    && !doc_bind_held;
            let mut add_for_retry = doc_add_draft;
            let mut bind_draft_for_retry = doc_bind_draft;
            Callback::new(move |_: ()| {
                match doc_retry_action(add_held, bind_held, add_stale, bind_stale) {
                    DocRetry::Bind => {
                        let mut r = bind_for_retry;
                        r.restart();
                        return;
                    }
                    DocRetry::Add => {
                        let mut r = write_for_retry;
                        r.restart();
                        return;
                    }
                    DocRetry::RefreshOnly => {
                        let mut d = docs_for_retry;
                        d.restart();
                        return;
                    }
                    DocRetry::Fresh => {}
                }
                add_for_retry.set(None);
                bind_draft_for_retry.set(None);
                let mut w = write_for_retry;
                w.restart();
                let mut b = bind_for_retry;
                b.restart();
                let mut d = docs_for_retry;
                d.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = doc_write;
            let bind_for_dismiss = doc_bind_write;
            Callback::new(move |_: ()| {
                doc_add_draft.set(None);
                doc_bind_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
                let mut b = bind_for_dismiss;
                b.restart();
            })
        },
    };
    let doc_manage = if doc_manageable {
        Some(DocumentManageView {
            input_id: "lrn-certificate-documents-file".to_owned(),
            available: doc_upload_ok,
            file_name: doc_ready_file.as_ref().map(|file| {
                format!("{} · {} bytes", file.name.trim(), file.bytes.len())
            }),
            pick_error: doc_pick_error,
            busy: doc_busy,
            held: doc_held,
            stale: (replay_held(&doc_add_draft.read().clone(), doc_fail.as_ref()) && !doc_add_held) || (replay_held(&doc_bind_draft.read().clone(), doc_bind_fail.as_ref()) && !doc_bind_held),
            saved: (doc_saved.is_some() || doc_bind_saved.is_some()) && !doc_held,
            bindable_set: doc_effective_page.as_ref().and_then(can_bind_document_set),
            error: doc_bind_fail.clone().or_else(|| doc_fail.clone()),
            handlers: doc_handlers,
        })
    } else {
        None
    };
    let got_course = course_read.read();
    let shown_course = match scoped_view((*got_course).as_ref(), &scope_now) {
        View::Ready(Some(course)) => Some(course.clone()),
        _ => None,
    };
    let got_cdoc_access = cdoc_access.read();
    let shown_cdoc_access = match scoped_view((*got_cdoc_access).as_ref(), &scope_now) {
        View::Ready(access) => Some(access.clone()),
        _ => None,
    };
    let got_cdocs = cdocs.read();
    let cdocs_page = match scoped_view((*got_cdocs).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let cdocs_error = match scoped_view((*got_cdocs).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cdocs_blocked = purchases_ready
        && shown_course.as_ref().is_some_and(|course| {
            can_read_course_documents(course)
                && !can_read_course_documents_purchased(course, shown_purchases.as_ref())
        });
    let cdocs_waiting = ((*got_cdocs).is_none() && cdoc_target.read().is_some())
        || (shown_course
            .as_ref()
            .is_some_and(can_read_course_documents)
            && !purchases_ready);
    let retry_cdocs = Callback::new(move |_: ()| {
        let mut d = cdocs;
        d.restart();
    });
    let cdoc_ready_file = match &*cdoc_pick_read.read() {
        Some((tag, Ok(Some(file)))) if *tag == scope_now => Some(file.clone()),
        _ => None,
    };
    let cdoc_pick_error = match &*cdoc_pick_read.read() {
        Some((tag, Err(message))) if *tag == scope_now => Some(message.clone()),
        _ => None,
    };
    let got_cdoc_write = cdoc_write.read();
    let cdoc_saved = match scoped_view((*got_cdoc_write).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let cdoc_fail = match scoped_view((*got_cdoc_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_cdoc_bind = cdoc_bind_write.read();
    let cdoc_bind_saved = match scoped_view((*got_cdoc_bind).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let cdoc_bind_fail = match scoped_view((*got_cdoc_bind).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cdoc_effective_page = cdoc_bind_saved
        .clone()
        .or_else(|| cdoc_saved.clone())
        .or_else(|| cdocs_page.clone());
    let cdoc_version = shown_course
        .as_ref()
        .map(|course| doc_target_version(cdoc_effective_page.as_ref(), course.version));
    let cdoc_add_held = shown_course.as_ref().is_some_and(|course| {
        doc_add_resumable(
            &cdoc_add_draft.read().clone(),
            &course.id,
            cdoc_version.unwrap_or(course.version),
            cdoc_fail.as_ref(),
        )
    });
    let cdoc_bind_held = shown_course.as_ref().is_some_and(|course| {
        cdoc_effective_page
            .as_ref()
            .and_then(can_bind_document_set)
            .is_some_and(|set_id| {
                doc_bind_resumable(
                    &cdoc_bind_draft.read().clone(),
                    &set_id,
                    &course.id,
                    cdoc_version.unwrap_or(course.version),
                    cdoc_bind_fail.as_ref(),
                )
            })
    });
    let cdoc_held = cdoc_add_held || cdoc_bind_held;
    let cdoc_busy = (cdoc_add_draft.read().is_some() && cdoc_write.pending())
        || (cdoc_bind_draft.read().is_some() && cdoc_bind_write.pending());
    let assignment_draft_now = LearnAssignmentDraft {
        action: action_pick.read().clone(),
        attendance: attendance_now.clone(),
        score: score_now.clone(),
        evidence: evidence_now.clone(),
        reason: reason_now.clone(),
        attach: attach_now.clone(),
        cert_from: cert_from_now.clone(),
        cert_until: cert_until_now.clone(),
        revoke_reason: revoke_reason_now.clone(),
        benefit_date: benefit_date_now.clone(),
        benefit_election: benefit_election_now.clone(),
        doc_picked: doc_picked.read().is_some(),
        course_doc_picked: cdoc_picked.read().is_some(),
    };
    if assignment_baseline.peek().is_none() {
        assignment_baseline.set(Some(assignment_draft_now.clone()));
    }
    if saved_detail.is_some()
        || revoke_saved.is_some()
        || saved_receipt.is_some()
        || doc_saved.is_some()
        || doc_bind_saved.is_some()
        || cdoc_saved.is_some()
        || cdoc_bind_saved.is_some()
    {
        if !matches!(&*assignment_baseline.peek(), Some(base) if base == &assignment_draft_now) {
            assignment_baseline.set(Some(assignment_draft_now.clone()));
        }
    }
    let assignment_held = change_resumable(
        &draft.read().clone(),
        write_error.as_ref(),
        shown_detail.as_ref(),
        shown_purchases.as_ref(),
    ) || revoke_resumable(
        &revoke_draft.read().clone(),
        revoke_error.as_ref(),
        shown_detail.as_ref(),
        shown_purchases.as_ref(),
    ) || consume_resumable(
        &benefit_draft.read().clone(),
        benefit_error.as_ref(),
        shown_detail.as_ref(),
        shown_purchases.as_ref(),
        shown_facts.as_ref(),
    ) || doc_held
        || cdoc_held;
    let assignment_dirty = matches!(&*assignment_baseline.peek(), Some(base) if learn_assignment_dirty(&assignment_draft_now, base, assignment_held));
    learn_sync_guard(&guard_ctx, assignment_dirty);
    let cdoc_manageable = purchases_ready
        && shown_course.as_ref().is_some_and(|course| {
            can_manage_course_documents(
                course,
                shown_cdoc_access.as_ref(),
                shown_purchases.as_ref(),
            )
        });
    let cdoc_handlers = DocumentManageHandlers {
        pick: {
            let pick_read = cdoc_pick_read;
            Callback::new(move |data: dioxus::html::FileData| {
                cdoc_picked.set(Some(data));
                let mut r = pick_read;
                r.restart();
            })
        },
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_cdoc_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let ready_for_submit = purchases_ready;
            let version_for_submit = cdoc_version;
            let file_for_submit = cdoc_ready_file.clone();
            let error_for_submit = cdoc_fail.clone();
            let write_for_submit = cdoc_write;
            let mut draft_for_submit = cdoc_add_draft;
            Callback::new(move |_: ()| {
                let Some(course) = course_for_submit.clone() else {
                    return;
                };
                if !ready_for_submit
                    || !can_manage_course_documents(
                        &course,
                        access_for_submit.as_ref(),
                        purchases_for_submit.as_ref(),
                    )
                {
                    return;
                }
                if doc_add_resumable(
                    &draft_for_submit.read().clone(),
                    &course.id,
                    version_for_submit.unwrap_or(course.version),
                    error_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(file) = file_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_document_add(
                    &draft_for_submit.read().clone(),
                    &course.id,
                    version_for_submit.unwrap_or(course.version),
                    &file,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        bind: {
            let course_for_bind = shown_course.clone();
            let version_for_bind = cdoc_version;
            let access_for_bind = shown_cdoc_access.clone();
            let purchases_for_bind = shown_purchases.clone();
            let ready_for_bind = purchases_ready;
            let page_for_bind = cdoc_effective_page.clone();
            let error_for_bind = cdoc_bind_fail.clone();
            let write_for_bind = cdoc_bind_write;
            let mut draft_for_bind = cdoc_bind_draft;
            Callback::new(move |set_id: String| {
                let Some(course) = course_for_bind.clone() else {
                    return;
                };
                if !ready_for_bind
                    || !can_manage_course_documents(
                        &course,
                        access_for_bind.as_ref(),
                        purchases_for_bind.as_ref(),
                    )
                {
                    return;
                }
                if doc_bind_resumable(
                    &draft_for_bind.read().clone(),
                    &set_id,
                    &course.id,
                    version_for_bind.unwrap_or(course.version),
                    error_for_bind.as_ref(),
                ) {
                    let mut r = write_for_bind;
                    r.restart();
                    return;
                }
                let Some(page) = page_for_bind.clone() else {
                    return;
                };
                if replay_held(&draft_for_bind.read().clone(), error_for_bind.as_ref()) {
                    return;
                }
                let Some(planned) = plan_document_bind(
                    &draft_for_bind.read().clone(),
                    &page,
                    &course.id,
                    version_for_bind.unwrap_or(course.version),
                ) else {
                    return;
                };
                draft_for_bind.set(Some(planned));
                let mut r = write_for_bind;
                r.restart();
            })
        },
        retry: {
            let write_for_retry = cdoc_write;
            let bind_for_retry = cdoc_bind_write;
            let docs_for_retry = cdocs;
            let add_held = cdoc_add_held && cdoc_manageable;
            let bind_held = cdoc_bind_held && cdoc_manageable;
            let add_stale =
                replay_held(&cdoc_add_draft.read().clone(), cdoc_fail.as_ref()) && !cdoc_add_held;
            let bind_stale =
                replay_held(&cdoc_bind_draft.read().clone(), cdoc_bind_fail.as_ref())
                    && !cdoc_bind_held;
            let mut add_for_retry = cdoc_add_draft;
            let mut bind_draft_for_retry = cdoc_bind_draft;
            Callback::new(move |_: ()| {
                match doc_retry_action(add_held, bind_held, add_stale, bind_stale) {
                    DocRetry::Bind => {
                        let mut r = bind_for_retry;
                        r.restart();
                        return;
                    }
                    DocRetry::Add => {
                        let mut r = write_for_retry;
                        r.restart();
                        return;
                    }
                    DocRetry::RefreshOnly => {
                        let mut d = docs_for_retry;
                        d.restart();
                        return;
                    }
                    DocRetry::Fresh => {}
                }
                add_for_retry.set(None);
                bind_draft_for_retry.set(None);
                let mut w = write_for_retry;
                w.restart();
                let mut b = bind_for_retry;
                b.restart();
                let mut d = docs_for_retry;
                d.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = cdoc_write;
            let bind_for_dismiss = cdoc_bind_write;
            Callback::new(move |_: ()| {
                cdoc_add_draft.set(None);
                cdoc_bind_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
                let mut b = bind_for_dismiss;
                b.restart();
            })
        },
    };
    let cdoc_manage = if cdoc_manageable {
        Some(DocumentManageView {
            input_id: "lrn-course-material-file".to_owned(),
            available: doc_upload_ok,
            file_name: cdoc_ready_file.as_ref().map(|file| {
                format!("{} · {} bytes", file.name.trim(), file.bytes.len())
            }),
            pick_error: cdoc_pick_error,
            busy: cdoc_busy,
            held: cdoc_held,
            stale: (replay_held(&cdoc_add_draft.read().clone(), cdoc_fail.as_ref()) && !cdoc_add_held) || (replay_held(&cdoc_bind_draft.read().clone(), cdoc_bind_fail.as_ref()) && !cdoc_bind_held),
            saved: (cdoc_saved.is_some() || cdoc_bind_saved.is_some()) && !cdoc_held,
            bindable_set: cdoc_effective_page.as_ref().and_then(can_bind_document_set),
            error: cdoc_bind_fail.clone().or_else(|| cdoc_fail.clone()),
            handlers: cdoc_handlers,
        })
    } else {
        None
    };
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Assignment", &holding_slug)}
            section { class: "lrn-card", aria_label: "Assignment record",
                match scoped_view((*got).as_ref(), &scope_now) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(AssignmentRead::Detail(detail))) => rsx! { {enrollment_detail(detail, &holding_slug)} {documents_block("Course material", cdoc_effective_page.as_ref(), cdocs_waiting && cdoc_effective_page.is_none(), cdocs_blocked, cdocs_error.as_ref(), retry_cdocs, cdoc_manage, &port)} {documents_block("Completion certificate", doc_effective_page.as_ref(), docs_waiting && doc_effective_page.is_none(), docs_blocked, docs_error.as_ref(), retry_docs, doc_manage, &port)} {enrollment_actions(detail, shown_purchases.as_ref(), act_now, &attendance_now, &score_now, &evidence_now, &reason_now, &attach_now, &cert_from_now, &cert_until_now, saving, change_resumable(&draft.read().clone(), write_error.as_ref(), Some(detail), shown_purchases.as_ref()), change_stale(&draft.read().clone(), write_error.as_ref(), Some(detail), shown_purchases.as_ref()), saved_detail.as_ref(), write_error.as_ref(), handlers)} {certificate_revoke_block(detail, shown_purchases.as_ref(), &revoke_reason_now, revoke_saving, revoke_resumable(&revoke_draft.read().clone(), revoke_error.as_ref(), Some(detail), shown_purchases.as_ref()), revoke_stale(&revoke_draft.read().clone(), revoke_error.as_ref(), Some(detail), shown_purchases.as_ref()), revoke_saved.as_ref(), revoke_error.as_ref(), revoke_handlers)} {benefit_block(detail, shown_purchases.as_ref(), &benefit_date_now, &benefit_election_now, checking, shown_facts.as_ref(), facts_missing, consuming, consume_resumable(&benefit_draft.read().clone(), benefit_error.as_ref(), Some(detail), shown_purchases.as_ref(), shown_facts.as_ref()), consume_stale(&benefit_draft.read().clone(), benefit_error.as_ref(), Some(detail), shown_purchases.as_ref(), shown_facts.as_ref()), saved_receipt.as_ref(), check_error.as_ref(), benefit_error.as_ref(), benefit_handlers)} },
                    View::Ready(Some(AssignmentRead::Summary(item))) => rsx! { {assignment_summary(item)} },
                    View::Ready(None) => not_found("Assignment not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentRecordSection(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                {head("Assignment", &holding_slug)}
                section { class: "lrn-card", aria_label: "Assignment record",
                    {not_found("Assignment not found")}
                }
            }
        }
    } else {
        AssignmentRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn AssignmentRecordPane(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
) -> Element {
    AssignmentRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn AssignmentRecordPaneSection(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                {head("Assignment", &holding_slug)}
                section { class: "lrn-card", aria_label: "Assignment record",
                    {not_found("Assignment not found")}
                }
            }
        }
    } else {
        AssignmentRecordPane(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn MineList(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    initial_search: Option<String>,
    initial_status: Option<String>,
) -> Element {
    let mut scope_sig = use_signal(|| learn_scope(&port, &holding_slug, ""));
    let scope_now = learn_scope(&port, &holding_slug, "");
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_assignments_personal(true).await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut filter = use_signal(move || initial_status.clone());
    let mut search = use_signal(move || initial_search.clone().unwrap_or_default());
    let mut queue_cursor = use_signal(|| None::<AssignmentQueueCursor>);
    let mut queue_seen = use_signal(Vec::<Assignment>::new);
    let mut queue_seen_key = use_signal(String::new);
    let fifth = port.clone();
    let queue = use_resource(move || {
        let p = fifth.clone();
        let mut seen = queue_seen;
        let mut seen_key = queue_seen_key;
        async move {
            let fetched = scope_sig.read().clone();
            let query = assignment_queue_query_of(
                &search.read().clone(),
                filter.read().clone(),
                queue_cursor.read().clone(),
                true,
            );
            let key = format!(
                "{}|{}|{}",
                fetched,
                query.search.as_deref().unwrap_or(""),
                query.status.as_deref().unwrap_or("")
            );
            let out = { p.list_assignment_queue(&query).await };
            let settled = settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await;
            if let Ok(page) = &settled.1 {
                let base = if seen_key.peek().as_str() == key.as_str() {
                    seen.read().clone()
                } else {
                    Vec::new()
                };
                seen.set(assignment_queue_merge(&base, &page.items));
                seen_key.set(key);
            }
            settled
        }
    });
    let mut action_pick = use_signal(|| AssignmentAction::Start);
    let mut attendance = use_signal(|| "attended".to_owned());
    let mut score_text_in = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut attach_text = use_signal(String::new);
    let mut cert_from_text = use_signal(String::new);
    let mut cert_until_text = use_signal(String::new);
    let mut draft = use_signal(|| None::<ChangeDraft>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_assignment_detail(&id).await,
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let third = port.clone();
    let write = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .change_assignment(&want.id, &want.change, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fourth = port.clone();
    let purchases = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_purchase_controls().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        picked.set(None);
        queue_cursor.set(None);
        draft.set(None);
    }
    let got = list.read();
    let (items, list_error, list_ready) = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None, true),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, false),
    };
    let waiting = !list_ready && list_error.is_none();
    let (purchases_error, gate_pending) = {
        let got_purchases_check = purchases.read();
        let purchases_pending = matches!(scoped_view((*got_purchases_check).as_ref(), &scope_now), View::Wait);
        let purchases_error = match scoped_view((*got_purchases_check).as_ref(), &scope_now) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        (purchases_error, purchases_pending)
    };
    let denied = matches!(purchases_error, Some(LearnError::Unauthorized | LearnError::Forbidden));
    let active_filter = filter.read().clone();
    let search_now = search.read().clone();
    let states = states_of(&items);
    let got_queue = queue.read();
    let (queue_items, queue_error, queue_ready, queue_next) = match scoped_view((*got_queue).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None, true, page.next.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), true, None),
        View::Wait => (Vec::new(), None, false, None),
    };
    let queue_key_now = format!(
        "{}|{}|{}",
        scope_now,
        search_now.trim(),
        active_filter.as_deref().unwrap_or("")
    );
    let queue_items = if queue_seen_key.read().as_str() == queue_key_now.as_str()
        && !queue_seen.read().is_empty()
    {
        queue_seen.read().clone()
    } else {
        queue_items
    };
    let rows = queue_items.iter().map(assignment_row).collect::<Vec<Row>>();
    let rows = if denied || gate_pending || !queue_ready { Vec::new() } else { rows };
    let want = picked.read().clone();
    let want = if denied || gate_pending { None } else { want };
    let got_record = record.read();
    let got_write = write.read();
    let saved_detail = match scoped_view((*got_write).as_ref(), &scope_now) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let write_error = match scoped_view((*got_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && write.pending();
    let shown_detail = match scoped_view((*got_record).as_ref(), &scope_now) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let got_purchases = purchases.read();
    let (shown_purchases, _) = purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let act_now = match &shown_detail {
        Some(detail) => effective_pick_purchased(detail, shown_purchases.as_ref(), action_pick.read().clone()),
        None => action_pick.read().clone(),
    };
    let attendance_now = attendance.read().clone();
    let score_now = score_text_in.read().clone();
    let evidence_now = evidence_text.read().clone();
    let reason_now = reason.read().clone();
    let attach_now = attach_text.read().clone();
    let cert_from_now = cert_from_text.read().clone();
    let cert_until_now = cert_until_text.read().clone();
    let handlers = ActionHandlers {
        pick: Callback::new(move |act: AssignmentAction| action_pick.set(act)),
        attendance: Callback::new(move |value: String| attendance.set(value)),
        score: Callback::new(move |value: String| score_text_in.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        attachments: Callback::new(move |value: String| attach_text.set(value)),
        valid_from: Callback::new(move |value: String| cert_from_text.set(value)),
        expires_on: Callback::new(move |value: String| cert_until_text.set(value)),
        submit: {
            let shown_for_submit = shown_detail.clone();
            let purchases_for_submit = shown_purchases.clone();
            let att_for_submit = attendance_now.clone();
            let score_for_submit = score_now.clone();
            let evidence_for_submit = evidence_now.clone();
            let reason_for_submit = reason_now.clone();
            let attach_for_submit = attach_now.clone();
            let from_for_submit = cert_from_now.clone();
            let until_for_submit = cert_until_now.clone();
            let error_for_submit = write_error.clone();
            let write_for_submit = write;
            let mut draft_for_submit = draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_submit.pending()) {
                    return;
                }
                if change_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    shown_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_draft_purchased(
                    &draft_for_submit.read().clone(),
                    &detail,
                    purchases_for_submit.as_ref(),
                    act_now,
                    &att_for_submit,
                    &score_for_submit,
                    &evidence_for_submit,
                    &reason_for_submit,
                    &attach_for_submit,
                    &from_for_submit,
                    &until_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            queue_cursor.set(None);
            queue_seen.set(Vec::<Assignment>::new());
            queue_seen_key.set(String::new());
            let mut r = record;
            r.restart();
            let mut l = list;
            l.restart();
            let mut q = queue;
            q.restart();
            draft.set(None);
            reason.set(String::new());
            score_text_in.set(String::new());
            evidence_text.set(String::new());
            attach_text.set(String::new());
            cert_from_text.set(String::new());
            cert_until_text.set(String::new());
            let mut w = write;
            w.restart();
        }),
        retry: {
            let shown_for_retry = shown_detail.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = write_error.clone();
            let draft_for_retry = draft;
            Callback::new(move |_: ()| {
                if submit_busy(write.pending()) {
                    return;
                }
                if !change_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    shown_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = write;
            let record_for_dismiss = record;
            let list_for_dismiss = list;
            let queue_for_dismiss = queue;
            Callback::new(move |_: ()| {
                draft.set(None);
                reason.set(String::new());
                score_text_in.set(String::new());
                evidence_text.set(String::new());
                attach_text.set(String::new());
                cert_from_text.set(String::new());
                cert_until_text.set(String::new());
                queue_cursor.set(None);
                queue_seen.set(Vec::<Assignment>::new());
                queue_seen_key.set(String::new());
                let mut r = record_for_dismiss;
                r.restart();
                let mut l = list_for_dismiss;
                l.restart();
                let mut q = queue_for_dismiss;
                q.restart();
                let mut w = write_for_dismiss;
                w.restart();
            })
        },
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut q = queue;
        q.restart();
    });
    let retry_queue = Callback::new(move |_: ()| {
        let mut q = queue;
        q.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_denied = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut q = queue;
        q.restart();
        let mut p = purchases;
        p.restart();
    });
    let change_pick_held = replay_held(&draft.read().clone(), write_error.as_ref());
    let mine_progress = progress_of(&items);
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("My learning", &holding_slug)}
            section { class: "lrn-card", aria_label: "My learning",
                h2 { class: "lrn-h2", "My learning" }
                p { class: "lrn-muted", "Only your own enrollments are shown here." }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !items.is_empty() {
                    div { class: "lrn-course-progress",
                        h3 { class: "lrn-h3", "Course progress" }
                        {progress_bar(&mine_progress)}
                    }
                }
                if (waiting || gate_pending) && !denied && list_error.is_none() {
                    p { class: "lrn-muted", "Loading…" }
                }
                if !denied {
                    if let Some(error) = &list_error {
                        {fail_block(error, retry_list)}
                    }
                    if let Some(error) = &queue_error {
                        {fail_block(error, retry_queue)}
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !items.is_empty() {
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-mine-search", "Search my learning" }
                        input {
                            id: "lrn-mine-search",
                            class: "lrn-input",
                            r#type: "text",
                            maxlength: "120",
                            placeholder: "Search this view",
                            value: "{search_now}",
                            oninput: move |event| {
                                search.set(event.value());
                                queue_cursor.set(None);
                                let mut q = queue;
                                q.restart();
                            },
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !states.is_empty() {
                    div { class: "lrn-controls", role: "group", aria_label: "Filter by state",
                        button {
                            class: if active_filter.is_none() { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                            aria_pressed: if active_filter.is_none() { "true" } else { "false" },
                            onclick: move |_| {
                                filter.set(None);
                                queue_cursor.set(None);
                                let mut q = queue;
                                q.restart();
                            },
                            "All"
                        }
                        for state in states.clone() {
                            {
                                let label = state_label(&state);
                                let active = active_filter.as_deref() == Some(state.as_str());
                                let value = state.clone();
                                rsx! {
                                    button {
                                        key: "{state}",
                                        class: if active { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                                        aria_pressed: if active { "true" } else { "false" },
                                        onclick: move |_| {
                                            filter.set(Some(value.clone()));
                                            queue_cursor.set(None);
                                            let mut q = queue;
                                            q.restart();
                                        },
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && items.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No enrollments yet" }
                        p { class: "lrn-muted", "Your enrollments will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !items.is_empty() && rows.is_empty() && queue_ready && !search_now.trim().is_empty() {
                    p { class: "lrn-muted", "No enrollments match your search." }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && !items.is_empty() && rows.is_empty() && queue_ready && search_now.trim().is_empty() {
                    p { class: "lrn-muted", "No enrollments in this state." }
                }
                if denied {
                    if let Some(error) = &purchases_error {
                        {fail_block(error, retry_denied)}
                    }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                if pick_blocked(&[change_pick_held]) {
                                    return;
                                }
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                reason.set(String::new());
                                score_text_in.set(String::new());
                                evidence_text.set(String::new());
                                attach_text.set(String::new());
                                cert_from_text.set(String::new());
                                cert_until_text.set(String::new());
                                let mut w = write;
                                w.restart();
                            },
                            span {
                                span { class: "lrn-row-title", "{row.title}" }
                                span { class: "lrn-row-sub", "{row.sub}" }
                            }
                            span { class: "lrn-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !gate_pending && queue_error.is_none() && queue_next.is_some() {
                    div { class: "lrn-actions",
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            disabled: queue.pending(),
                            onclick: move |_| {
                                queue_cursor.set(queue_next.clone());
                                let mut q = queue;
                                q.restart();
                            },
                            "Load more assignments"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Enrollment record",
                    h2 { class: "lrn-h2", "Enrollment {id}" }
                    match scoped_view((*got_record).as_ref(), &scope_now) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! { {enrollment_detail(detail, &holding_slug)} {enrollment_actions(detail, shown_purchases.as_ref(), act_now, &attendance_now, &score_now, &evidence_now, &reason_now, &attach_now, &cert_from_now, &cert_until_now, saving, change_resumable(&draft.read().clone(), write_error.as_ref(), Some(detail), shown_purchases.as_ref()), change_stale(&draft.read().clone(), write_error.as_ref(), Some(detail), shown_purchases.as_ref()), saved_detail.as_ref(), write_error.as_ref(), handlers)} },
                        View::Ready(None) => not_found("Enrollment not found"),
                    }
                }
            }
        }
    }
}
