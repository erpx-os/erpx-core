use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicUsize, Ordering},
};

use dioxus::prelude::*;

use crate::port::{
    ASSIGNMENT_QUEUE_DEFAULT_LIMIT, Assignment, AssignmentAction, AssignmentChange,
    AssignmentDetail, AssignmentPage, AssignmentQueueCursor, AssignmentQueueQuery,
    AssignmentRequest, BenefitConsumption, BenefitReceipt, CAP_ASSIGNMENTS, CAP_CERTIFICATES,
    CAP_COURSES, CAP_LEARNER_REF, CAP_RESULTS, CertificateRevocation, Course, CourseAction,
    CourseChange, CoursePage, CourseRequest, DocumentLink, DocumentPage, EligibilityCertificate,
    EligibilityFacts, EligibilityQuery, EvidenceCursor, EvidenceQuery, EvidenceRow,
    EvidenceSearchQuery, ExecutiveMetricKind, ExecutiveMetricQuery, LearnError,
    LearnPort, MetricBreakdown, MetricPage, Person, PurchaseControls, PurchasePurpose,
    UploadFile, WorkerAccount, WorkerOutcome, WorkerPersonOption, WorkerPlacementRequest,
    WorkerPrepare, WorkerPreview, WorkerProfile, WorkerSelection, WorkerView, WorkspaceAccess,
    purchased, upload_file_ok, upload_media_type,
};

const CSS: &str = include_str!("learn.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const PACKAGE_TEXT: &str = "Your current Company package does not include this Learning command.";
const DENIED_TEXT: &str =
    "You do not have permission to do that. Ask your administrator for access to Learning.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a LearnError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, LearnError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

static PORT_SCOPES: OnceLock<Mutex<HashMap<usize, (usize, Weak<dyn LearnPort>)>>> =
    OnceLock::new();
static NEXT_PORT_SCOPE: AtomicUsize = AtomicUsize::new(1);

pub fn port_scope(port: &Arc<dyn LearnPort>) -> usize {
    let key = Arc::as_ptr(port).cast::<()>() as usize;
    let mut scopes = PORT_SCOPES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    scopes.retain(|_, (_, weak)| weak.upgrade().is_some());
    if let Some((id, weak)) = scopes.get(&key) {
        if let Some(live) = weak.upgrade() {
            if Arc::ptr_eq(&live, port) {
                return *id;
            }
        }
    }
    let id = NEXT_PORT_SCOPE.fetch_add(1, Ordering::Relaxed);
    scopes.insert(key, (id, Arc::downgrade(port)));
    id
}

pub fn learn_scope(port: &Arc<dyn LearnPort>, holding_slug: &str, extra: &str) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}",
        port_scope(port),
        holding_slug.trim(),
        extra.trim()
    )
}

pub fn scoped_view<'a, T>(
    value: Option<&'a (String, Result<T, LearnError>)>,
    scope: &str,
) -> View<'a, T> {
    match value {
        Some((tag, result)) if tag == scope => view(Some(result)),
        _ => View::Wait,
    }
}

pub async fn settle_scope<T, E>(
    current: impl FnOnce() -> String,
    fetched: String,
    out: Result<T, E>,
) -> (String, Result<T, E>) {
    if current() != fetched {
        std::future::pending::<()>().await;
    }
    (fetched, out)
}

pub fn dur_text(minutes: i64) -> String {
    format!("{minutes} min")
}

pub fn score_text(score_bps: Option<i64>) -> String {
    match score_bps {
        None => String::new(),
        Some(bps) => {
            let sign = if bps < 0 { "-" } else { "" };
            let abs = bps.unsigned_abs();
            let whole = abs / 100;
            let rest = abs % 100;
            if rest == 0 {
                format!("{sign}{whole}%")
            } else if rest % 10 == 0 {
                format!("{sign}{whole}.{}%", rest / 10)
            } else {
                format!("{sign}{whole}.{rest:02}%")
            }
        }
    }
}

pub fn error_line(error: &LearnError) -> String {
    match error {
        LearnError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        LearnError::Forbidden => DENIED_TEXT.to_owned(),
        LearnError::PackageRequired => PACKAGE_TEXT.to_owned(),
        LearnError::NotFound => "That record was not found.".to_owned(),
        LearnError::Conflict(message) => message.clone(),
        LearnError::Unavailable(message) => message.clone(),
        LearnError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &LearnError) -> bool {
    matches!(
        error,
        LearnError::Unauthorized | LearnError::Unavailable(_)
    )
}

pub fn replay_held<T>(held: &Option<T>, error: Option<&LearnError>) -> bool {
    held.is_some() && error.is_some_and(retryable)
}

pub fn pick_blocked(held: &[bool]) -> bool {
    held.iter().any(|flag| *flag)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocRetry {
    Bind,
    Add,
    RefreshOnly,
    Fresh,
}

pub fn doc_retry_action(
    add_held: bool,
    bind_held: bool,
    add_stale: bool,
    bind_stale: bool,
) -> DocRetry {
    if bind_held {
        DocRetry::Bind
    } else if add_held {
        DocRetry::Add
    } else if add_stale || bind_stale {
        DocRetry::RefreshOnly
    } else {
        DocRetry::Fresh
    }
}

pub fn submit_busy(pending: bool) -> bool {
    pending
}

#[derive(Clone)]
pub struct LearnGuard {
    pub dirty: Signal<bool>,
    pub pending: Signal<bool>,
    pub release: Signal<u64>,
}

fn learn_sync_guard(guard: &Option<LearnGuard>, dirty: bool) {
    if let Some(mut dirty_sig) = guard.as_ref().map(|guard| guard.dirty) {
        if *dirty_sig.peek() != dirty {
            dirty_sig.set(dirty);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnCourseDraft {
    pub enroll_learner: String,
    pub enroll_due: String,
    pub enroll_reason: String,
    pub review_pick: CourseAction,
    pub review_reason: String,
    pub doc_picked: bool,
}

impl Default for LearnCourseDraft {
    fn default() -> Self {
        Self {
            enroll_learner: String::new(),
            enroll_due: String::new(),
            enroll_reason: String::new(),
            review_pick: CourseAction::Publish,
            review_reason: String::new(),
            doc_picked: false,
        }
    }
}

pub fn learn_course_dirty(draft: &LearnCourseDraft, baseline: &LearnCourseDraft, held: bool) -> bool {
    held || draft != baseline
}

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

pub fn learn_learner_dirty(
    form: &WorkerForm,
    baseline: &WorkerForm,
    in_mode: bool,
    held: bool,
    selection_changed: bool,
) -> bool {
    held || selection_changed || (in_mode && form != baseline)
}

pub fn course_row(course: &Course) -> Row {
    Row {
        id: course.id.clone(),
        title: course.title.clone(),
        sub: join_bits(&[&course.provider, &course.state]),
        amount: dur_text(course.duration_min),
    }
}

pub fn assignment_row(assignment: &Assignment) -> Row {
    Row {
        id: assignment.id.clone(),
        title: assignment.course_title.clone(),
        sub: join_bits(&[&assignment.learner_name, &assignment.state]),
        amount: score_text(assignment.score_bps),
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

pub fn course_rows(page: &CoursePage) -> Vec<Row> {
    page.items.iter().map(course_row).collect()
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

pub fn course_matches(course: &Course, term: &str) -> bool {
    let term = term.trim().to_lowercase();
    term.is_empty() || course.title.to_lowercase().contains(&term)
}

pub fn filter_courses(items: &[Course], term: &str) -> Vec<Course> {
    items
        .iter()
        .filter(|item| course_matches(item, term))
        .cloned()
        .collect()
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

fn mint_nonce_key(id: &str, version: i64, tag: &str) -> Option<String> {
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

pub fn can_read_course_documents(course: &Course) -> bool {
    course.can_read_documents
        && !course.id.trim().is_empty()
        && (1..=9_007_199_254_740_991).contains(&course.version)
}

pub fn can_read_certificate_documents(detail: &AssignmentDetail) -> bool {
    detail.can_read_documents
        && (1..=9_007_199_254_740_991).contains(&detail.version)
}

pub fn can_read_course_documents_purchased(
    course: &Course,
    controls: Option<&PurchaseControls>,
) -> bool {
    can_read_course_documents(course)
        && purchased(controls, CAP_COURSES, PurchasePurpose::History)
}

pub fn can_read_certificate_documents_purchased(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
) -> bool {
    can_read_certificate_documents(detail)
        && purchased(controls, CAP_CERTIFICATES, PurchasePurpose::History)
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
        state_label(&link.link_state)
    };
    join_bits(&[&link.filename, &link.media_type, &size_text(link.bytes), &state])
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

pub fn can_manage_course_documents(
    course: &Course,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    course.can_manage_documents
        && !course.id.trim().is_empty()
        && (1..=9_007_199_254_740_991).contains(&course.version)
        && access.is_some()
        && purchased(controls, CAP_COURSES, PurchasePurpose::NewWork)
}

pub fn can_manage_certificate_documents(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
) -> bool {
    detail.can_manage_documents
        && (1..=9_007_199_254_740_991).contains(&detail.version)
        && purchased(controls, CAP_CERTIFICATES, PurchasePurpose::SettleExisting)
        && !matches!(&detail.certificate, Some(cert) if !cert.revocation_id.trim().is_empty())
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentAddDraft {
    pub target_id: String,
    pub expected_version: i64,
    pub file: UploadFile,
    pub key: String,
}

pub fn plan_document_add(
    current: &Option<DocumentAddDraft>,
    target_id: &str,
    expected_version: i64,
    file: &UploadFile,
) -> Option<DocumentAddDraft> {
    let target_id = target_id.trim();
    if target_id.is_empty()
        || target_id.chars().count() > 180
        || !(1..=9_007_199_254_740_991).contains(&expected_version)
        || !upload_file_ok(file)
    {
        return None;
    }
    let key = match current {
        Some(held)
            if held.target_id == target_id
                && held.expected_version == expected_version
                && held.file == *file
                && !held.key.is_empty() =>
        {
            held.key.clone()
        }
        _ => mint_nonce_key(target_id, expected_version, "document-add")?,
    };
    Some(DocumentAddDraft {
        target_id: target_id.to_owned(),
        expected_version,
        file: file.clone(),
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentBindDraft {
    pub set_id: String,
    pub target_id: String,
    pub expected_version: i64,
    pub key: String,
}

pub fn plan_document_bind(
    current: &Option<DocumentBindDraft>,
    page: &DocumentPage,
    target_id: &str,
    expected_version: i64,
) -> Option<DocumentBindDraft> {
    let target_id = target_id.trim();
    if target_id.is_empty()
        || target_id.chars().count() > 180
        || !(1..=9_007_199_254_740_991).contains(&expected_version)
    {
        return None;
    }
    let set_id = can_bind_document_set(page)?;
    let key = match current {
        Some(held)
            if held.set_id == set_id
                && held.target_id == target_id
                && held.expected_version == expected_version
                && !held.key.is_empty() =>
        {
            held.key.clone()
        }
        _ => mint_nonce_key(&set_id, expected_version, "document-bind")?,
    };
    Some(DocumentBindDraft {
        set_id,
        target_id: target_id.to_owned(),
        expected_version,
        key,
    })
}

pub fn doc_add_resumable(
    held: &Option<DocumentAddDraft>,
    target_id: &str,
    expected_version: i64,
    error: Option<&LearnError>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            draft.target_id == target_id.trim()
                && draft.expected_version == expected_version
                && !draft.key.is_empty()
                && upload_file_ok(&draft.file)
        })
}

pub fn doc_add_stale(
    held: &Option<DocumentAddDraft>,
    target_id: &str,
    expected_version: i64,
    error: Option<&LearnError>,
) -> bool {
    replay_held(held, error) && !doc_add_resumable(held, target_id, expected_version, error)
}

pub fn doc_bind_resumable(
    held: &Option<DocumentBindDraft>,
    set_id: &str,
    target_id: &str,
    expected_version: i64,
    error: Option<&LearnError>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            draft.set_id == set_id.trim()
                && draft.target_id == target_id.trim()
                && draft.expected_version == expected_version
                && !draft.key.is_empty()
        })
}

pub fn doc_bind_stale(
    held: &Option<DocumentBindDraft>,
    set_id: &str,
    target_id: &str,
    expected_version: i64,
    error: Option<&LearnError>,
) -> bool {
    replay_held(held, error)
        && !doc_bind_resumable(held, set_id, target_id, expected_version, error)
}

pub fn course_doc_target(
    course: Option<&Course>,
    controls: Option<&PurchaseControls>,
    ready: bool,
) -> Option<(String, i64)> {
    let course = course?;
    course_doc_target_at(Some(course), controls, ready, course.version)
}

pub fn course_doc_target_at(
    course: Option<&Course>,
    controls: Option<&PurchaseControls>,
    ready: bool,
    version: i64,
) -> Option<(String, i64)> {
    let course = course?;
    if ready
        && can_read_course_documents_purchased(course, controls)
        && (1..=9_007_199_254_740_991).contains(&version)
    {
        Some((course.id.clone(), version))
    } else {
        None
    }
}

pub fn doc_target_version(page: Option<&DocumentPage>, fallback: i64) -> i64 {
    page.and_then(|page| {
        page.items
            .iter()
            .map(|set| set.expected_target_version)
            .filter(|version| (1..=9_007_199_254_740_991).contains(version))
            .max()
    })
    .unwrap_or(fallback)
}

pub fn certificate_doc_target_at(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    ready: bool,
    version: i64,
) -> Option<(String, i64)> {
    if ready
        && can_read_certificate_documents_purchased(detail, controls)
        && (1..=9_007_199_254_740_991).contains(&version)
    {
        Some((detail.assignment.id.clone(), version))
    } else {
        None
    }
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

pub fn course_change_resumable(
    held: &Option<CourseChangeDraft>,
    error: Option<&LearnError>,
    course: Option<&Course>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && course_change_ok(&draft.change.reason)
                && course.is_some_and(|course| {
                    access.is_some_and(|access| {
                        draft.course_id == course.id
                            && draft.change.expected_version == course.version
                            && course_actions_for_purchased(course, access, controls)
                                .contains(&draft.change.action)
                    })
                })
        })
}

pub fn course_change_stale(
    held: &Option<CourseChangeDraft>,
    error: Option<&LearnError>,
    course: Option<&Course>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && !course_change_resumable(held, error, course, access, controls)
}

pub fn create_resumable(
    held: &Option<CourseCreateDraft>,
    error: Option<&LearnError>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && access.is_some_and(|access| {
                    draft.actor_id == access.actor_id
                        && can_create_course_purchased(access, controls)
                        && course_create_ok(
                            &draft.request.title,
                            &draft.request.description,
                            &draft.request.provider,
                            &draft.request.duration_minutes.to_string(),
                            draft.request.required_for.as_deref().unwrap_or(""),
                        )
                })
        })
}

pub fn create_stale(
    held: &Option<CourseCreateDraft>,
    error: Option<&LearnError>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error) && !create_resumable(held, error, access, controls)
}

pub fn course_create_list_refresh(
    seen: &Option<String>,
    scope: &str,
    saved: Option<&Course>,
) -> Option<String> {
    let course = saved?;
    if course.id.is_empty() {
        return None;
    }
    let tag = format!("{scope}\u{1f}{}", course.id);
    if seen.as_ref() == Some(&tag) {
        None
    } else {
        Some(tag)
    }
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

pub fn plan_metric(
    current: &Option<ExecutiveMetricQuery>,
    kind: ExecutiveMetricKind,
    breakdown: MetricBreakdown,
    from_date: &str,
    to_date: &str,
) -> Option<ExecutiveMetricQuery> {
    let query = match kind {
        ExecutiveMetricKind::Completions => {
            if breakdown == MetricBreakdown::Status {
                return None;
            }
            let from_ms = day_ms(from_date)?;
            let to_ms = day_ms(to_date)?;
            if from_ms >= to_ms {
                return None;
            }
            ExecutiveMetricQuery {
                kind,
                breakdown,
                from_ms: Some(from_ms),
                to_ms: Some(to_ms),
            }
        }
        ExecutiveMetricKind::OverdueRequired => {
            if breakdown == MetricBreakdown::Month {
                return None;
            }
            ExecutiveMetricQuery {
                kind,
                breakdown,
                from_ms: None,
                to_ms: None,
            }
        }
    };
    if let Some(held) = current {
        if held == &query {
            return Some(held.clone());
        }
    }
    Some(query)
}

pub fn metric_allowed(kind: ExecutiveMetricKind, controls: Option<&PurchaseControls>) -> bool {
    match kind {
        ExecutiveMetricKind::Completions => {
            purchased(controls, CAP_ASSIGNMENTS, PurchasePurpose::History)
                && purchased(controls, CAP_RESULTS, PurchasePurpose::History)
        }
        ExecutiveMetricKind::OverdueRequired => {
            purchased(controls, CAP_ASSIGNMENTS, PurchasePurpose::History)
        }
    }
}

pub fn metric_breakdowns_for(kind: ExecutiveMetricKind) -> Vec<MetricBreakdown> {
    match kind {
        ExecutiveMetricKind::Completions => vec![
            MetricBreakdown::Default,
            MetricBreakdown::Month,
            MetricBreakdown::Branch,
            MetricBreakdown::Department,
        ],
        ExecutiveMetricKind::OverdueRequired => vec![
            MetricBreakdown::Default,
            MetricBreakdown::Status,
            MetricBreakdown::Branch,
            MetricBreakdown::Department,
        ],
    }
}

pub fn breakdown_label(breakdown: MetricBreakdown) -> &'static str {
    match breakdown {
        MetricBreakdown::Default => "Overall",
        MetricBreakdown::Month => "Month",
        MetricBreakdown::Branch => "Branch",
        MetricBreakdown::Department => "Department",
        MetricBreakdown::Status => "Status",
    }
}

pub fn effective_breakdown(kind: ExecutiveMetricKind, pick: MetricBreakdown) -> MetricBreakdown {
    let allowed = metric_breakdowns_for(kind);
    if allowed.contains(&pick) {
        pick
    } else {
        allowed.first().copied().unwrap_or(MetricBreakdown::Default)
    }
}

pub fn metric_title(kind: ExecutiveMetricKind, breakdown: MetricBreakdown) -> String {
    match kind {
        ExecutiveMetricKind::Completions => match breakdown {
            MetricBreakdown::Month => "Completions by month".to_owned(),
            MetricBreakdown::Branch => "Completions by branch".to_owned(),
            MetricBreakdown::Department => "Completions by department".to_owned(),
            MetricBreakdown::Default | MetricBreakdown::Status => "Completions".to_owned(),
        },
        ExecutiveMetricKind::OverdueRequired => match breakdown {
            MetricBreakdown::Status => "Overdue required learning by status".to_owned(),
            MetricBreakdown::Branch => "Overdue required learning by branch".to_owned(),
            MetricBreakdown::Department => "Overdue required learning by department".to_owned(),
            MetricBreakdown::Default | MetricBreakdown::Month => {
                "Overdue required learning".to_owned()
            }
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn plan_metric_purchased(
    current: &Option<ExecutiveMetricQuery>,
    controls: Option<&PurchaseControls>,
    kind: ExecutiveMetricKind,
    breakdown: MetricBreakdown,
    from_date: &str,
    to_date: &str,
) -> Option<ExecutiveMetricQuery> {
    if !metric_allowed(kind, controls) {
        return None;
    }
    plan_metric(current, kind, breakdown, from_date, to_date)
}

fn purchases_state(
    got: View<Option<PurchaseControls>>,
) -> (Option<PurchaseControls>, bool) {
    match got {
        View::Ready(Some(controls)) => (Some(controls.clone()), true),
        View::Ready(None) => (None, true),
        _ => (Some(PurchaseControls::new()), false),
    }
}

pub fn metric_lines(page: &MetricPage) -> Vec<String> {
    page.rows
        .iter()
        .map(|row| format!("{}: {}", row.label, row.value))
        .collect()
}

pub const EVIDENCE_LIMIT: i64 = 25;

pub fn can_read_evidence(
    kind: ExecutiveMetricKind,
    controls: Option<&PurchaseControls>,
) -> bool {
    metric_allowed(kind, controls)
}

fn evidence_range_ms(
    kind: ExecutiveMetricKind,
    from_date: &str,
    to_date: &str,
) -> Option<(Option<i64>, Option<i64>)> {
    match kind {
        ExecutiveMetricKind::Completions => {
            let from_ms = day_ms(from_date)?;
            let to_ms = day_ms(to_date)?;
            if from_ms >= to_ms {
                return None;
            }
            Some((Some(from_ms), Some(to_ms)))
        }
        ExecutiveMetricKind::OverdueRequired => Some((None, None)),
    }
}

pub fn plan_evidence_search(
    current: &Option<EvidenceSearchQuery>,
    kind: ExecutiveMetricKind,
    controls: Option<&PurchaseControls>,
    query_text: &str,
    from_date: &str,
    to_date: &str,
    cursor: Option<EvidenceCursor>,
) -> Option<EvidenceSearchQuery> {
    if !can_read_evidence(kind, controls) {
        return None;
    }
    let text = query_text.trim();
    if text.chars().count() > 100 {
        return None;
    }
    let (from_ms, to_ms) = evidence_range_ms(kind, from_date, to_date)?;
    let query = EvidenceSearchQuery {
        kind,
        query: text.to_owned(),
        from_ms,
        to_ms,
        limit: EVIDENCE_LIMIT,
        cursor,
    };
    if let Some(held) = current {
        if held == &query {
            return Some(held.clone());
        }
    }
    Some(query)
}

pub fn plan_evidence_detail(
    kind: ExecutiveMetricKind,
    controls: Option<&PurchaseControls>,
    id: &str,
    from_date: &str,
    to_date: &str,
) -> Option<EvidenceQuery> {
    if !can_read_evidence(kind, controls) {
        return None;
    }
    let id = id.trim();
    if id.is_empty() || id.chars().count() > 200 {
        return None;
    }
    let (from_ms, to_ms) = evidence_range_ms(kind, from_date, to_date)?;
    Some(EvidenceQuery {
        kind,
        id: id.to_owned(),
        from_ms,
        to_ms,
    })
}

pub fn evidence_cursor_for(kind: ExecutiveMetricKind, row: &EvidenceRow) -> Option<EvidenceCursor> {
    if row.id.is_empty() || row.id.chars().count() > 200 {
        return None;
    }
    match kind {
        ExecutiveMetricKind::Completions => row.created_at.map(|created_at| EvidenceCursor {
            created_at: Some(created_at),
            due_date: None,
            id: row.id.clone(),
        }),
        ExecutiveMetricKind::OverdueRequired => row
            .due_date
            .as_deref()
            .filter(|due| due_ok(due))
            .map(|due| EvidenceCursor {
                created_at: None,
                due_date: Some(due.to_owned()),
                id: row.id.clone(),
            }),
    }
}

pub fn next_evidence_cursor(
    kind: ExecutiveMetricKind,
    rows: &[EvidenceRow],
) -> Option<EvidenceCursor> {
    rows.last()
        .and_then(|row| evidence_cursor_for(kind, row))
}

pub fn evidence_page_rows(rows: &[EvidenceRow]) -> Vec<EvidenceRow> {
    rows.iter().take(EVIDENCE_LIMIT as usize).cloned().collect()
}

pub fn evidence_has_more(rows: &[EvidenceRow]) -> bool {
    rows.len() > EVIDENCE_LIMIT as usize
}

pub fn evidence_line(row: &EvidenceRow) -> String {
    let state = state_label(&row.status);
    let due = match &row.due_date {
        Some(due) if !due.is_empty() => format!("Due {due}"),
        _ => String::new(),
    };
    let required = row.required_for.as_deref().unwrap_or("");
    join_bits(&[&row.course_title, &state, &due, required])
}

pub fn evidence_lines(rows: &[EvidenceRow]) -> Vec<String> {
    rows.iter().map(evidence_line).collect()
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

pub fn published_courses(items: &[Course]) -> Vec<Course> {
    items
        .iter()
        .filter(|item| item.state == "published")
        .cloned()
        .collect()
}

pub fn assign_course_of(items: &[Course], course_id: &str) -> Option<Course> {
    let want = course_id.trim();
    if want.is_empty() {
        return None;
    }
    published_courses(items)
        .into_iter()
        .find(|item| item.id == want)
}

pub fn duration_of(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.parse::<i64>().ok()?;
    if (1..=9_007_199_254_740_991).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn text_ok(value: &str, min: usize, max: usize) -> bool {
    let trimmed = value.trim();
    (min..=max).contains(&trimmed.chars().count()) && !trimmed.contains('\0')
}

pub fn course_create_ok(
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
) -> bool {
    let required_for = required_for.trim();
    text_ok(title, 3, 160)
        && text_ok(description, 3, 3000)
        && text_ok(provider, 2, 160)
        && duration_of(duration).is_some()
        && (required_for.is_empty() || text_ok(required_for, 2, 120))
}

pub fn can_create_course(access: &WorkspaceAccess) -> bool {
    can_create_course_purchased(access, None)
}

pub fn can_create_course_purchased(
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
) -> bool {
    access.can_write
        && !access.actor_id.trim().is_empty()
        && purchased(controls, CAP_COURSES, PurchasePurpose::NewWork)
}

pub fn course_actions_for(course: &Course, access: &WorkspaceAccess) -> Vec<CourseAction> {
    course_actions_for_purchased(course, access, None)
}

pub fn course_actions_for_purchased(
    course: &Course,
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
) -> Vec<CourseAction> {
    if !access.can_write
        || !access.can_review
        || access.actor_id.trim().is_empty()
        || course.id.is_empty()
        || course.version < 1
        || course.created_by.trim().is_empty()
        || course.created_by == access.actor_id
    {
        return Vec::new();
    }
    [CourseAction::Publish, CourseAction::Reject, CourseAction::Retire]
        .into_iter()
        .filter(|action| {
            action.allows(&course.state)
                && purchased(
                    controls,
                    CAP_COURSES,
                    if *action == CourseAction::Publish {
                        PurchasePurpose::NewWork
                    } else {
                        PurchasePurpose::SettleExisting
                    },
                )
        })
        .collect()
}

pub fn course_change_ok(reason: &str) -> bool {
    text_ok(reason, 3, 3000)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseCreateDraft {
    pub actor_id: String,
    pub request: CourseRequest,
    pub key: String,
}

pub fn plan_create_course(
    current: &Option<CourseCreateDraft>,
    access: &WorkspaceAccess,
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
) -> Option<CourseCreateDraft> {
    if !can_create_course(access)
        || !course_create_ok(title, description, provider, duration, required_for)
    {
        return None;
    }
    let required_for = required_for.trim();
    let request = CourseRequest {
        title: title.trim().to_owned(),
        description: description.trim().to_owned(),
        provider: provider.trim().to_owned(),
        duration_minutes: duration_of(duration)?,
        required_for: if required_for.is_empty() {
            None
        } else {
            Some(required_for.to_owned())
        },
    };
    if let Some(held) = current {
        if held.actor_id == access.actor_id && held.request == request && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let key = mint_nonce_key(&access.actor_id, 1, "course-create")?;
    Some(CourseCreateDraft {
        actor_id: access.actor_id.clone(),
        request,
        key,
    })
}

pub fn plan_create_course_purchased(
    current: &Option<CourseCreateDraft>,
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
) -> Option<CourseCreateDraft> {
    if !can_create_course_purchased(access, controls) {
        return None;
    }
    plan_create_course(current, access, title, description, provider, duration, required_for)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseChangeDraft {
    pub course_id: String,
    pub change: CourseChange,
    pub key: String,
}

pub fn plan_course_change(
    current: &Option<CourseChangeDraft>,
    course: &Course,
    access: &WorkspaceAccess,
    action: CourseAction,
    reason: &str,
) -> Option<CourseChangeDraft> {
    if !course_actions_for(course, access).contains(&action) || !course_change_ok(reason) {
        return None;
    }
    let change = CourseChange {
        action,
        expected_version: course.version,
        reason: reason.trim().to_owned(),
    };
    if let Some(held) = current {
        if held.course_id == course.id && held.change == change && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let tag = format!("course-{}", action.wire());
    let key = mint_nonce_key(&course.id, course.version, &tag)?;
    Some(CourseChangeDraft {
        course_id: course.id.clone(),
        change,
        key,
    })
}

pub fn plan_course_change_purchased(
    current: &Option<CourseChangeDraft>,
    course: &Course,
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
    action: CourseAction,
    reason: &str,
) -> Option<CourseChangeDraft> {
    if !course_actions_for_purchased(course, access, controls).contains(&action) {
        return None;
    }
    plan_course_change(current, course, access, action, reason)
}

pub fn readiness_text(readiness: &str) -> String {
    match readiness {
        "selection-required" => {
            "Choose and review an actual Company account.".to_owned()
        }
        "account-required" => {
            "The selected Company account is unavailable. Ask its authorized administrator to prepare it normally."
                .to_owned()
        }
        "schema-required" => {
            "Learner preparation is not ready. Contact your administrator to finish setup."
                .to_owned()
        }
        "person-required" => "This account needs its reviewed employee profile.".to_owned(),
        "link-required" => {
            "Explicitly review and link the original employee profile before placement."
                .to_owned()
        }
        "placement-required" => {
            "Prepare and preview the employee placement with original HR authority.".to_owned()
        }
        "placement-pending" => {
            "The placement is scheduled. Refresh to check its actual effective state.".to_owned()
        }
        "ready" => "The worker is ready for Learning.".to_owned(),
        "ambiguous" => {
            "The owner must review ambiguous records. No duplicate profile or automatic replacement is created."
                .to_owned()
        }
        "unsupported-person" => "The original worker profile needs HR review.".to_owned(),
        "authority-required" => {
            "Ask a current Company HR and organization administrator to prepare the worker. An ordinary Learning role cannot edit personnel records."
                .to_owned()
        }
        "purchase-required" => {
            "Current Learning and included worker-reference purchases are required.".to_owned()
        }
        other => other.to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerMode {
    Create,
    Link,
    Placement,
    Cancel,
}

impl WorkerMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Create => "Prepare employee profile",
            Self::Link => "Link original employee profile",
            Self::Placement => "Prepare placement",
            Self::Cancel => "Cancel future placement",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerSource {
    pub company_id: String,
    pub account_id: Option<String>,
    pub person_id: Option<String>,
    pub context_key: Option<String>,
    pub person_version: Option<i64>,
    pub engagement_version: Option<i64>,
    pub placement_id: Option<String>,
    pub placement_version: Option<i64>,
}

pub fn worker_source_of(view: &WorkerView) -> WorkerSource {
    WorkerSource {
        company_id: view.company_id.clone(),
        account_id: view.account.as_ref().map(|account| account.id.clone()),
        person_id: view.person.as_ref().map(|person| person.id.clone()),
        context_key: view.context_key.clone(),
        person_version: view.person.as_ref().map(|person| person.version),
        engagement_version: view.engagement.as_ref().map(|item| item.version),
        placement_id: view.placement.as_ref().map(|item| item.id.clone()),
        placement_version: view.placement.as_ref().map(|item| item.version),
    }
}

pub fn can_prepare(view: &WorkerView) -> bool {
    view.available
        && view.can_prepare
        && view.account.is_some()
        && view.context_key.is_some()
}

pub fn can_link(view: &WorkerView) -> bool {
    view.available
        && view.can_link
        && view.account.is_some()
        && view.person.is_some()
        && view.engagement.is_some()
        && view.context_key.is_some()
}

pub fn can_preview_worker(view: &WorkerView) -> bool {
    view.available
        && view.can_preview_placement
        && view.person.is_some()
        && view.context_key.is_some()
}

pub fn can_submit_worker(view: &WorkerView) -> bool {
    view.available
        && view.can_submit_placement
        && view.person.is_some()
        && view.context_key.is_some()
}

pub fn can_cancel_worker(view: &WorkerView) -> bool {
    view.available && view.can_cancel_placement && view.placement.is_some()
}

pub fn worker_modes_for(view: &WorkerView) -> Vec<WorkerMode> {
    let mut out = Vec::new();
    if can_prepare(view) {
        out.push(WorkerMode::Create);
    }
    if can_link(view) {
        out.push(WorkerMode::Link);
    }
    if can_preview_worker(view) {
        out.push(WorkerMode::Placement);
    }
    if can_cancel_worker(view) {
        out.push(WorkerMode::Cancel);
    }
    out
}

pub fn same_company(view: &WorkerView, company_id: &str) -> bool {
    !view.company_id.is_empty() && view.company_id == company_id.trim()
}

pub fn worker_selection_changed(view: &WorkerView, account_pick: &str, person_pick: &str) -> bool {
    let account = account_pick.trim();
    let person = person_pick.trim();
    let picked_account = if account.is_empty() {
        view.account.as_ref().map(|item| item.id.as_str()).unwrap_or("")
    } else {
        account
    };
    let picked_person = if !person.is_empty() {
        person
    } else if account.is_empty() {
        view.person.as_ref().map(|item| item.id.as_str()).unwrap_or("")
    } else {
        ""
    };
    let view_account = view.account.as_ref().map(|item| item.id.as_str()).unwrap_or("");
    let view_person = view.person.as_ref().map(|item| item.id.as_str()).unwrap_or("");
    picked_account != view_account || picked_person != view_person
}

pub fn review_selection(
    view: Option<&WorkerView>,
    accounts: &[WorkerAccount],
    people: &[WorkerPersonOption],
    account_id: &str,
    person_id: &str,
) -> Option<WorkerSelection> {
    let account = account_id.trim();
    let person = person_id.trim();
    if account.is_empty() {
        return None;
    }
    let in_view_pair = matches!(view, Some(value)
        if value.account.as_ref().is_some_and(|item| item.id == account)
            && (person.is_empty()
                || value.person.as_ref().is_some_and(|item| item.id == person)));
    if !in_view_pair && !accounts.iter().any(|item| item.id == account) {
        return None;
    }
    if !person.is_empty()
        && !in_view_pair
        && !people.iter().any(|item| item.id == person)
    {
        return None;
    }
    Some(WorkerSelection {
        account_id: Some(account.to_owned()),
        person_id: if person.is_empty() {
            None
        } else {
            Some(person.to_owned())
        },
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WorkerForm {
    pub legal_name: String,
    pub preferred_name: String,
    pub phone: String,
    pub country_code: String,
    pub branch_id: String,
    pub department_id: String,
    pub job_title: String,
    pub employment_type: String,
    pub start_date: String,
    pub currency: String,
    pub level_id: String,
    pub manager_person_id: String,
    pub position_id: String,
    pub effective_at: String,
    pub timezone: String,
    pub reason: String,
}

pub fn worker_reason_ok(reason: &str) -> bool {
    (3..=1000).contains(&reason.trim().chars().count())
}

pub fn effective_at_ms(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.parse::<i64>().ok()?;
    if (1..=9_007_199_254_740_991).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn worker_pick_ok(pick: &str, ids: &[String]) -> bool {
    let pick = pick.trim();
    pick.is_empty() || ids.iter().any(|seen| seen == pick)
}

pub fn worker_create_ok(view: &WorkerView, form: &WorkerForm) -> bool {
    if !can_prepare(view) {
        return false;
    }
    let Some(account) = &view.account else {
        return false;
    };
    if account.email.trim().is_empty() {
        return false;
    }
    let branch_ids: Vec<String> = view.branches.iter().map(|item| item.id.clone()).collect();
    let level_ids: Vec<String> = view.levels.iter().map(|item| item.id.clone()).collect();
    let manager_ids: Vec<String> = view.managers.iter().map(|item| item.id.clone()).collect();
    let branch = form.branch_id.trim();
    if branch.is_empty() || !branch_ids.iter().any(|seen| seen == branch) {
        return false;
    }
    let department = form.department_id.trim();
    if !department.is_empty()
        && !view
            .departments
            .iter()
            .any(|item| item.id == department && item.branch_id.as_deref() == Some(branch))
    {
        return false;
    }
    text_ok(&form.legal_name, 2, 200)
        && form.preferred_name.trim().chars().count() <= 160
        && !form.preferred_name.contains('\0')
        && form.phone.trim().chars().count() <= 60
        && !form.phone.contains('\0')
        && form.country_code.trim().len() == 2
        && form
            .country_code
            .trim()
            .bytes()
            .all(|byte| byte.is_ascii_uppercase())
        && text_ok(&form.job_title, 2, 160)
        && ["salaried", "daily", "hourly", "shift", "contractor"]
            .contains(&form.employment_type.trim())
        && due_ok(&form.start_date)
        && ["USD", "EUR", "GBP", "THB", "SGD", "CAD"].contains(&form.currency.trim())
        && worker_pick_ok(&form.level_id, &level_ids)
        && worker_pick_ok(&form.manager_person_id, &manager_ids)
        && worker_reason_ok(&form.reason)
}

pub fn worker_link_ok(view: &WorkerView, form: &WorkerForm) -> bool {
    can_link(view) && worker_reason_ok(&form.reason)
}

pub fn worker_placement_request(
    view: &WorkerView,
    form: &WorkerForm,
    for_submit: bool,
) -> Option<WorkerPlacementRequest> {
    let allowed = if for_submit {
        can_submit_worker(view)
    } else {
        can_preview_worker(view)
    };
    if !allowed {
        return None;
    }
    let context_key = view.context_key.clone()?;
    let position = form.position_id.trim();
    if position.is_empty()
        || !view.positions.iter().any(|item| item.id == position)
    {
        return None;
    }
    let manager_ids: Vec<String> = view.managers.iter().map(|item| item.id.clone()).collect();
    if !worker_pick_ok(&form.manager_person_id, &manager_ids) {
        return None;
    }
    let timezone = form.timezone.trim();
    if timezone.is_empty() || timezone.chars().count() > 80 || timezone.contains('\0') {
        return None;
    }
    if !worker_reason_ok(&form.reason) {
        return None;
    }
    Some(WorkerPlacementRequest {
        position_id: position.to_owned(),
        manager_person_id: {
            let manager = form.manager_person_id.trim();
            if manager.is_empty() {
                None
            } else {
                Some(manager.to_owned())
            }
        },
        effective_at: effective_at_ms(&form.effective_at)?,
        timezone: timezone.to_owned(),
        reason: form.reason.trim().to_owned(),
        context_key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPrepareDraft {
    pub source: WorkerSource,
    pub request: WorkerPrepare,
    pub key: String,
}

pub fn plan_prepare(
    current: &Option<WorkerPrepareDraft>,
    view: &WorkerView,
    form: &WorkerForm,
    mode: WorkerMode,
) -> Option<WorkerPrepareDraft> {
    let source = worker_source_of(view);
    let account = view.account.clone()?;
    let context_key = view.context_key.clone()?;
    let request = match mode {
        WorkerMode::Create => {
            if !worker_create_ok(view, form) {
                return None;
            }
            let none_if_empty = |value: &str| {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            };
            WorkerPrepare::Create {
                account_id: account.id.clone(),
                context_key,
                profile: WorkerProfile {
                    legal_name: form.legal_name.trim().to_owned(),
                    preferred_name: form.preferred_name.trim().to_owned(),
                    email: account.email.clone(),
                    phone: form.phone.trim().to_owned(),
                    country_code: form.country_code.trim().to_owned(),
                    branch_id: form.branch_id.trim().to_owned(),
                    department_id: none_if_empty(&form.department_id),
                    job_title: form.job_title.trim().to_owned(),
                    employment_type: form.employment_type.trim().to_owned(),
                    start_date: form.start_date.trim().to_owned(),
                    currency: form.currency.trim().to_owned(),
                    manager_person_id: none_if_empty(&form.manager_person_id),
                    level_id: none_if_empty(&form.level_id),
                    reason: form.reason.trim().to_owned(),
                },
            }
        }
        WorkerMode::Link => {
            if !worker_link_ok(view, form) {
                return None;
            }
            let person = view.person.clone()?;
            let engagement = view.engagement.clone()?;
            WorkerPrepare::Link {
                account_id: account.id.clone(),
                person_id: person.id.clone(),
                expected_version: person.version,
                expected_engagement_version: engagement.version,
                context_key,
                reason: form.reason.trim().to_owned(),
            }
        }
        WorkerMode::Placement | WorkerMode::Cancel => return None,
    };
    if let Some(held) = current {
        if held.source == source && held.request == request && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let seed = source.account_id.clone().unwrap_or_default();
    let key = mint_nonce_key(&seed, 1, "worker-prepare")?;
    Some(WorkerPrepareDraft {
        source,
        request,
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPreviewState {
    pub source: WorkerSource,
    pub request: WorkerPlacementRequest,
    pub preview: WorkerPreview,
}

pub fn worker_preview_state(
    view: &WorkerView,
    form: &WorkerForm,
    preview: &WorkerPreview,
) -> Option<WorkerPreviewState> {
    let request = worker_placement_request(view, form, false)?;
    Some(WorkerPreviewState {
        source: worker_source_of(view),
        request,
        preview: preview.clone(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerSubmitDraft {
    pub source: WorkerSource,
    pub person_id: String,
    pub request: WorkerPlacementRequest,
    pub token: String,
    pub key: String,
}

pub fn plan_submit(
    current: &Option<WorkerSubmitDraft>,
    view: &WorkerView,
    form: &WorkerForm,
    preview: Option<&WorkerPreviewState>,
) -> Option<WorkerSubmitDraft> {
    let request = worker_placement_request(view, form, true)?;
    let preview = preview?;
    if !preview.preview.ready
        || preview.source != worker_source_of(view)
        || preview.request != request
    {
        return None;
    }
    let person_id = view.person.as_ref()?.id.clone();
    if let Some(held) = current {
        if held.source == preview.source
            && held.person_id == person_id
            && held.request == request
            && held.token == preview.preview.token
            && !held.key.is_empty()
        {
            return Some(held.clone());
        }
    }
    let key = mint_nonce_key(&person_id, 1, "worker-placement")?;
    Some(WorkerSubmitDraft {
        source: preview.source.clone(),
        person_id,
        request,
        token: preview.preview.token.clone(),
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerCancelDraft {
    pub source: WorkerSource,
    pub person_id: String,
    pub case_id: String,
    pub expected_version: i64,
    pub key: String,
}

pub fn plan_cancel(
    current: &Option<WorkerCancelDraft>,
    view: &WorkerView,
) -> Option<WorkerCancelDraft> {
    if !can_cancel_worker(view) {
        return None;
    }
    let person = view.person.clone()?;
    let placement = view.placement.clone()?;
    let source = worker_source_of(view);
    if let Some(held) = current {
        if held.source == source
            && held.person_id == person.id
            && held.case_id == placement.id
            && held.expected_version == placement.version
            && !held.key.is_empty()
        {
            return Some(held.clone());
        }
    }
    let key = mint_nonce_key(&placement.id, placement.version, "worker-cancel")?;
    Some(WorkerCancelDraft {
        source,
        person_id: person.id.clone(),
        case_id: placement.id.clone(),
        expected_version: placement.version,
        key,
    })
}

pub fn worker_prepare_resumable(
    held: &Option<WorkerPrepareDraft>,
    error: Option<&LearnError>,
    current: Option<&WorkerView>,
    mode: WorkerMode,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && current.is_some_and(|view| {
                    let source = worker_source_of(view);
                    let created = format!("person-{}", draft.key);
                    let created_person = mode == WorkerMode::Create
                        && draft.source.person_id.is_none()
                        && source.person_id.as_deref() == Some(created.as_str())
                        && source.company_id == draft.source.company_id
                        && source.account_id == draft.source.account_id
                        && source.context_key == draft.source.context_key
                        && source.placement_id == draft.source.placement_id
                        && source.placement_version == draft.source.placement_version;
                    let mode_ok = match (mode, &draft.request) {
                        (
                            WorkerMode::Create,
                            WorkerPrepare::Create {
                                account_id,
                                context_key,
                                ..
                            },
                        ) => {
                            can_prepare(view)
                                && source.account_id.as_deref() == Some(account_id.as_str())
                                && source.context_key.as_deref() == Some(context_key.as_str())
                        }
                        (
                            WorkerMode::Link,
                            WorkerPrepare::Link {
                                account_id,
                                person_id,
                                expected_version,
                                expected_engagement_version,
                                context_key,
                                ..
                            },
                        ) => {
                            can_link(view)
                                && source.account_id.as_deref() == Some(account_id.as_str())
                                && source.person_id.as_deref() == Some(person_id.as_str())
                                && source.person_version == Some(*expected_version)
                                && source.engagement_version
                                    == Some(*expected_engagement_version)
                                && source.context_key.as_deref() == Some(context_key.as_str())
                        }
                        _ => false,
                    };
                    mode_ok && (source == draft.source || created_person)
                })
        })
}

pub fn worker_submit_resumable(
    held: &Option<WorkerSubmitDraft>,
    error: Option<&LearnError>,
    current: Option<&WorkerView>,
    preview: Option<&WorkerPreviewState>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && !draft.token.is_empty()
                && current.is_some_and(|view| {
                    can_submit_worker(view)
                        && worker_source_of(view) == draft.source
                        && view
                            .person
                            .as_ref()
                            .is_some_and(|person| person.id == draft.person_id)
                        && preview.is_some_and(|preview| {
                            preview.preview.ready
                                && preview.source == draft.source
                                && preview.request == draft.request
                                && preview.preview.token == draft.token
                        })
                })
        })
}

pub fn worker_cancel_resumable(
    held: &Option<WorkerCancelDraft>,
    error: Option<&LearnError>,
    current: Option<&WorkerView>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && current.is_some_and(|view| {
                    can_cancel_worker(view)
                        && worker_source_of(view) == draft.source
                        && view
                            .person
                            .as_ref()
                            .is_some_and(|person| person.id == draft.person_id)
                        && view.placement.as_ref().is_some_and(|placement| {
                            placement.id == draft.case_id
                                && placement.version == draft.expected_version
                        })
                })
        })
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "First page".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "lrn-head",
            p { class: "lrn-eyebrow", "Learn · {slug}" }
            h1 { class: "lrn-title", "{title}" }
        }
    }
}

fn fail_block(error: &LearnError, retry: Callback<()>) -> Element {
    if *error == LearnError::Unauthorized {
        rsx! {
            div { class: "lrn-signin", role: "alert",
                p { class: "lrn-signin-title", "Sign-in required" }
                p { class: "lrn-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "lrn-load-error",
                p { class: "lrn-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "lrn-btn lrn-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn fail_plain(error: &LearnError) -> Element {
    if *error == LearnError::Unauthorized {
        rsx! {
            div { class: "lrn-signin", role: "alert",
                p { class: "lrn-signin-title", "Sign-in required" }
                p { class: "lrn-muted", "{SIGN_IN_TEXT}" }
            }
        }
    } else {
        rsx! {
            div { class: "lrn-load-error",
                p { class: "lrn-error", role: "alert", "{error_line(error)}" }
            }
        }
    }
}

fn held_stale_block(dismiss: Callback<()>) -> Element {
    rsx! {
        div { class: "lrn-notice", role: "alert",
            p { class: "lrn-notice-title", "Result unconfirmed" }
            p { class: "lrn-muted", "The last attempt may have been saved, but it can no longer be replayed safely now that the record has changed. Dismiss it to continue with a fresh attempt." }
            div { class: "lrn-actions",
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    onclick: move |_| dismiss.call(()),
                    "Dismiss"
                }
            }
        }
    }
}

fn course_detail(course: &Course) -> Element {
    rsx! {
        dl { class: "lrn-fields",
            div { class: "lrn-field", dt { "Title" } dd { "{course.title}" } }
            div { class: "lrn-field", dt { "Description" } dd { "{course.description}" } }
            div { class: "lrn-field", dt { "Provider" } dd { "{course.provider}" } }
            div { class: "lrn-field", dt { "Duration" } dd { "{dur_text(course.duration_min)}" } }
            div { class: "lrn-field", dt { "Required for" } dd { "{course.required_for}" } }
            div { class: "lrn-field", dt { "State" } dd { "{course.state}" } }
            div { class: "lrn-field", dt { "Version" } dd { "{course.version}" } }
            div { class: "lrn-field", dt { "Created by" } dd { "{dash(&course.created_by)}" } }
        }
    }
}

fn dash(value: &str) -> String {
    if value.trim().is_empty() {
        "—".to_owned()
    } else {
        value.to_owned()
    }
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

fn progress_bar(progress: &Progress) -> Element {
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

fn enroll_block(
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

pub struct CourseCreateHandlers {
    pub title: Callback<String>,
    pub description: Callback<String>,
    pub provider: Callback<String>,
    pub duration: Callback<String>,
    pub required_for: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn course_create_block(
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
    saving: bool,
    locked: bool,
    stale: bool,
    saved: Option<&Course>,
    error: Option<&LearnError>,
    h: CourseCreateHandlers,
) -> Element {
    let createable = match access {
        Some(value) => can_create_course_purchased(value, controls),
        None => false,
    };
    let blocked_text = match access {
        Some(value) if can_create_course(value) => PACKAGE_TEXT,
        _ => "Only a user with write access can create courses.",
    };
    let ready = createable
        && course_create_ok(title, description, provider, duration, required_for);
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "Create a course" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Course created" }
                    p { class: "lrn-muted", "{done.title} · {state_label(&done.state)} · version {done.version}" }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh courses" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if saved.is_none() {
                if access.is_none() {
                    p { class: "lrn-muted", "Loading course options…" }
                }
                if let Some(value) = access {
                    if !createable {
                        p { class: "lrn-muted", "{blocked_text}" }
                    }
                    if createable {
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-title", "Title" }
                                input {
                                    id: "lrn-course-title",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Course title",
                                    value: "{title}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.title.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-provider", "Provider" }
                                input {
                                    id: "lrn-course-provider",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Provider",
                                    value: "{provider}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.provider.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-duration", "Duration (minutes)" }
                                input {
                                    id: "lrn-course-duration",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "60",
                                    value: "{duration}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.duration.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-required", "Required for (optional)" }
                                input {
                                    id: "lrn-course-required",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "All staff",
                                    value: "{required_for}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.required_for.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-description", "Description" }
                                input {
                                    id: "lrn-course-description",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "What does this course cover?",
                                    value: "{description}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.description.call(event.value()),
                                }
                            }
                        }
                        div { class: "lrn-actions",
                            button {
                                class: "lrn-btn",
                                disabled: saving || stale || !ready,
                                onclick: move |_| h.submit.call(()),
                                if saving { "Creating…" } else { "Create course" }
                            }
                            if saving {
                                span { class: "lrn-muted", role: "status", "Creating…" }
                            }
                        }
                        if value.can_write {
                            p { class: "lrn-muted", "New courses start as drafts for independent review." }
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

pub struct CourseReviewHandlers {
    pub pick: Callback<CourseAction>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn course_review_block(
    course: &Course,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
    pick: CourseAction,
    reason: &str,
    saving: bool,
    locked: bool,
    stale: bool,
    saved: Option<&Course>,
    error: Option<&LearnError>,
    h: CourseReviewHandlers,
) -> Element {
    let actions = match access {
        Some(value) => course_actions_for_purchased(course, value, controls),
        None => Vec::new(),
    };
    let ready = actions.contains(&pick) && course_change_ok(reason);
    let blocked_text = match access {
        Some(value) if !value.can_write || !value.can_review => {
            "Only a reviewer with write access can review this course.".to_owned()
        }
        Some(value)
            if !course.created_by.trim().is_empty() && course.created_by == value.actor_id =>
        {
            "The course creator cannot review this course. Another reviewer must act.".to_owned()
        }
        Some(value) if !course_actions_for(course, value).is_empty() => {
            PACKAGE_TEXT.to_owned()
        }
        _ => "This course can no longer be reviewed.".to_owned(),
    };
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "Review course" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Course reviewed" }
                    p { class: "lrn-muted", "{state_label(&done.state)} · version {done.version}" }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh course" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if saved.is_none() {
                if access.is_none() {
                    p { class: "lrn-muted", "Loading review options…" }
                }
                if let Some(_value) = access {
                    if actions.is_empty() {
                        p { class: "lrn-muted", "{blocked_text}" }
                    }
                    if !actions.is_empty() {
                        div { class: "lrn-controls", role: "group", aria_label: "Course review action",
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
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-review-reason", "Review reason" }
                                input {
                                    id: "lrn-course-review-reason",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Why is this course being reviewed this way?",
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
                                if saving { "Saving…" } else { "{pick.label()}" }
                            }
                            if saving {
                                span { class: "lrn-muted", role: "status", "Saving…" }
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

pub struct DocumentManageHandlers {
    pub pick: Callback<dioxus::html::FileData>,
    pub submit: Callback<()>,
    pub bind: Callback<String>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

pub struct DocumentManageView {
    pub input_id: String,
    pub available: bool,
    pub file_name: Option<String>,
    pub pick_error: Option<String>,
    pub busy: bool,
    pub held: bool,
    pub stale: bool,
    pub saved: bool,
    pub bindable_set: Option<String>,
    pub error: Option<LearnError>,
    pub handlers: DocumentManageHandlers,
}

fn documents_block(
    title: &str,
    page: Option<&DocumentPage>,
    waiting: bool,
    blocked: bool,
    error: Option<&LearnError>,
    retry: Callback<()>,
    manage: Option<DocumentManageView>,
    port: &Arc<dyn LearnPort>,
) -> Element {
    if page.is_none() && !waiting && !blocked && error.is_none() && manage.is_none() {
        return rsx! {};
    }
    let links: Vec<DocumentLink> = page
        .map(|page| {
            page.items
                .iter()
                .flat_map(|set| set.links.iter().cloned())
                .collect()
        })
        .unwrap_or_default();
    rsx! {
        div { class: "lrn-docs-block",
            h3 { class: "lrn-h3", "{title}" }
            if waiting {
                p { class: "lrn-muted", "Loading documents…" }
            }
            if blocked {
                p { class: "lrn-muted", "{PACKAGE_TEXT}" }
            }
            if let Some(error) = error {
                {fail_block(error, retry)}
            }
            if page.is_some() {
                if links.is_empty() {
                    p { class: "lrn-muted", "No documents yet." }
                }
                if !links.is_empty() {
                    ul { class: "lrn-docs",
                        for link in links.clone() {
                            li { key: "{link.id}", "{document_line(&link)}"
                                if document_preview_ok(&link) {
                                    if let Some(href) = port.document_href(&link.id, true) {
                                        a {
                                            class: "lrn-btn lrn-btn-ghost",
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
                                            class: "lrn-btn lrn-btn-ghost",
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
            if let Some(manage) = manage {
                div { class: "lrn-actions-block",
                    if !manage.available {
                        p { class: "lrn-muted", "Adding documents is not available in this workspace." }
                    }
                    if manage.available {
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "{manage.input_id}", "Document (PDF or image, up to 10 MB)" }
                            input {
                                id: "{manage.input_id}",
                                class: "lrn-input",
                                r#type: "file",
                                accept: ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif",
                                disabled: manage.busy || manage.held || manage.stale,
                                onchange: move |event| {
                                    if let Some(data) = event.files().into_iter().next() {
                                        manage.handlers.pick.call(data);
                                    }
                                },
                            }
                        }
                        if let Some(name) = &manage.file_name {
                            p { class: "lrn-muted", "{name}" }
                        }
                        if let Some(message) = &manage.pick_error {
                            p { class: "lrn-error", role: "alert", "{message}" }
                        }
                        div { class: "lrn-actions",
                            button {
                                class: "lrn-btn",
                                disabled: manage.busy || manage.held || manage.stale || manage.file_name.is_none(),
                                onclick: move |_| manage.handlers.submit.call(()),
                                if manage.busy { "Adding…" } else { "Add document" }
                            }
                            if let Some(set_id) = &manage.bindable_set {
                                button {
                                    class: "lrn-btn lrn-btn-ghost",
                                    disabled: manage.busy || manage.held || manage.stale,
                                    onclick: {
                                        let set_id = set_id.clone();
                                        move |_| manage.handlers.bind.call(set_id.clone())
                                    },
                                    "Bind documents"
                                }
                            }
                            if manage.held {
                                button {
                                    class: "lrn-btn lrn-btn-ghost",
                                    disabled: manage.busy,
                                    onclick: move |_| manage.handlers.retry.call(()),
                                    "Retry submitted document action"
                                }
                            }
                        }
                        if manage.saved && !manage.held {
                            div { class: "lrn-actions",
                                p { class: "lrn-muted", role: "status", "Document saved." }
                                button {
                                    class: "lrn-btn lrn-btn-ghost",
                                    onclick: move |_| manage.handlers.retry.call(()),
                                    "Refresh documents"
                                }
                            }
                        }
                        if let Some(error) = &manage.error {
                            if manage.stale {
                                {fail_plain(error)}
                                {held_stale_block(manage.handlers.dismiss)}
                            }
                            if !manage.stale {
                                {fail_block(error, manage.handlers.retry)}
                            }
                        }
                    }
                }
            }
        }
    }
}

fn course_progress_block(items: &[Assignment], course_id: &str) -> Element {
    let enrolled = course_assignments(items, course_id);
    let progress = progress_of(&enrolled);
    let avg = match progress.avg_bps {
        Some(bps) => score_text(Some(bps)),
        None => "—".to_owned(),
    };
    rsx! {
        div { class: "lrn-course-progress",
            h3 { class: "lrn-h3", "Enrollment progress" }
            if enrolled.is_empty() {
                p { class: "lrn-muted", "No enrollments for this course yet." }
            }
            if !enrolled.is_empty() {
                {progress_bar(&progress)}
                dl { class: "lrn-fields",
                    div { class: "lrn-field", dt { "Assigned" } dd { "{progress.assigned}" } }
                    div { class: "lrn-field", dt { "In progress" } dd { "{progress.in_progress}" } }
                    div { class: "lrn-field", dt { "Completed" } dd { "{progress.completed}" } }
                    div { class: "lrn-field", dt { "Average score" } dd { "{avg}" } }
                }
                div { class: "lrn-rows",
                    for item in enrolled.clone() {
                        div { key: "{item.id}", class: "lrn-row lrn-row-static",
                            span {
                                span { class: "lrn-row-title", "{item.learner_name}" }
                                span { class: "lrn-row-sub", "{state_label(&item.state)} · Due {item.due_date}" }
                            }
                            span { class: "lrn-row-amount", "{score_text(item.score_bps)}" }
                        }
                    }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "lrn-empty",
            p { class: "lrn-empty-title", "{title}" }
            p { class: "lrn-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}


#[allow(non_snake_case)]
pub fn LearnIndex(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    CourseList(port, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn LearnHome(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let mut scope_sig = use_signal(|| learn_scope(&port, &holding_slug, ""));
    let scope_now = learn_scope(&port, &holding_slug, "");
    let first = port.clone();
    let courses = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_courses().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut mine = use_signal(|| false);
    let second = port.clone();
    let assignments = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let flag = mine.read().clone();
            p.list_assignments_personal(flag).await
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut metric_from = use_signal(String::new);
    let mut metric_to = use_signal(String::new);
    let mut completions_plan = use_signal(|| None::<ExecutiveMetricQuery>);
    let mut overdue_plan = use_signal(|| None::<ExecutiveMetricQuery>);
    let mut metric_hint = use_signal(|| None::<String>);
    let mut completions_breakdown = use_signal(|| MetricBreakdown::Month);
    let mut overdue_breakdown = use_signal(|| MetricBreakdown::Default);
    let third = port.clone();
    let completions_read = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = completions_plan.read().clone();
            match current {
                Some(want) => p.get_executive_metric(&want).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fourth = port.clone();
    let overdue_read = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = overdue_plan.read().clone();
            match current {
                Some(want) => p.get_executive_metric(&want).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let purchases = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_purchase_controls().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut evidence_kind = use_signal(|| ExecutiveMetricKind::Completions);
    let mut evidence_text = use_signal(String::new);
    let mut evidence_id = use_signal(String::new);
    let mut evidence_search_plan = use_signal(|| None::<EvidenceSearchQuery>);
    let mut evidence_detail_plan = use_signal(|| None::<EvidenceQuery>);
    let mut evidence_hint = use_signal(|| None::<String>);
    let sixth = port.clone();
    let evidence_search_read = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = evidence_search_plan.read().clone();
            match current {
                Some(want) => p.search_evidence(&want).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let seventh = port.clone();
    let evidence_detail_read = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = evidence_detail_plan.read().clone();
            match current {
                Some(want) => p.get_evidence(&want).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        completions_plan.set(None);
        overdue_plan.set(None);
        metric_hint.set(None);
        evidence_search_plan.set(None);
        evidence_detail_plan.set(None);
        evidence_hint.set(None);
    }
    let got_courses = courses.read();
    let (course_value, course_caption) = tile(scoped_view((*got_courses).as_ref(), &scope_now), |page: &CoursePage| {
        page.items.len()
    });
    let got_assignments = assignments.read();
    let (assign_value, assign_caption) =
        tile(scoped_view((*got_assignments).as_ref(), &scope_now), |page: &AssignmentPage| {
            page.items.len()
        });
    let (progress, progress_error) = match scoped_view((*got_assignments).as_ref(), &scope_now) {
        View::Ready(page) => (Some(progress_of(&page.items)), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let (active_value, active_caption) = match &progress {
        Some(value) => (value.in_progress.to_string(), "In progress".to_owned()),
        None => match &progress_error {
            Some(error) => ("!".to_owned(), error_line(error)),
            None => ("…".to_owned(), "Loading".to_owned()),
        },
    };
    let (done_value, done_caption) = match &progress {
        Some(value) => (value.finished.to_string(), progress_text(value)),
        None => ("!".to_owned(), assign_caption.clone()),
    };
    let upcoming = match scoped_view((*got_assignments).as_ref(), &scope_now) {
        View::Ready(page) => next_up(&page.items),
        _ => Vec::new(),
    };
    let next_title = upcoming
        .first()
        .map(|item| item.course_title.clone())
        .unwrap_or_default();
    let next_sub = upcoming
        .first()
        .map(|item| {
            let state = state_label(&item.state);
            let due = if item.due_date.is_empty() {
                String::new()
            } else {
                format!("Due {}", item.due_date)
            };
            join_bits(&[&state, &item.learner_name, &due])
        })
        .unwrap_or_default();
    let next_score = upcoming
        .first()
        .map(|item| score_text(item.score_bps))
        .unwrap_or_default();
    let queued_text = format!(
        "+{} more waiting after this one.",
        upcoming.len().saturating_sub(1)
    );
    let is_mine = mine.read().clone();
    let scope_text = if is_mine { "My learning" } else { "All enrollments" };
    let toggle = Callback::new(move |_: ()| {
        let next = !mine.read().clone();
        mine.set(next);
        let mut r = assignments;
        r.restart();
    });
    let retry_assignments = Callback::new(move |_: ()| {
        let mut r = assignments;
        r.restart();
    });
    let retry_courses = Callback::new(move |_: ()| {
        let mut r = courses;
        r.restart();
    });
    let course_error = match scoped_view((*got_courses).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let metric_from_now = metric_from.read().clone();
    let metric_to_now = metric_to.read().clone();
    let metric_hint_now = metric_hint.read().clone();
    let got_completions = completions_read.read();
    let completions_page = match scoped_view((*got_completions).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let completions_error = match scoped_view((*got_completions).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let completions_loading =
        completions_plan.read().is_some() && completions_read.pending();
    let got_overdue = overdue_read.read();
    let overdue_page = match scoped_view((*got_overdue).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let overdue_error = match scoped_view((*got_overdue).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let overdue_loading = overdue_plan.read().is_some() && overdue_read.pending();
    let got_purchases = purchases.read();
    let (shown_purchases, purchases_ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let purchases_error = match scoped_view((*got_purchases).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let retry_purchases = Callback::new(move |_: ()| {
        let mut r = purchases;
        r.restart();
    });
    let completions_allowed =
        metric_allowed(ExecutiveMetricKind::Completions, shown_purchases.as_ref());
    let overdue_allowed =
        metric_allowed(ExecutiveMetricKind::OverdueRequired, shown_purchases.as_ref());
    let completions_breakdown_now = effective_breakdown(
        ExecutiveMetricKind::Completions,
        completions_breakdown.read().clone(),
    );
    let overdue_breakdown_now = effective_breakdown(
        ExecutiveMetricKind::OverdueRequired,
        overdue_breakdown.read().clone(),
    );
    let completions_title = metric_title(
        ExecutiveMetricKind::Completions,
        completions_breakdown_now,
    );
    let overdue_title =
        metric_title(ExecutiveMetricKind::OverdueRequired, overdue_breakdown_now);
    let load_completions = {
        let from_now = metric_from_now.clone();
        let to_now = metric_to_now.clone();
        let breakdown_for_load = completions_breakdown_now;
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let mut plan_for_load = completions_plan;
        let mut hint_for_load = metric_hint;
        let read_for_load = completions_read;
        Callback::new(move |_: ()| {
            if !ready_for_load
                || !metric_allowed(
                    ExecutiveMetricKind::Completions,
                    purchases_for_load.as_ref(),
                )
            {
                hint_for_load.set(Some(PACKAGE_TEXT.to_owned()));
                return;
            }
            let Some(planned) = plan_metric(
                &plan_for_load.read().clone(),
                ExecutiveMetricKind::Completions,
                breakdown_for_load,
                &from_now,
                &to_now,
            ) else {
                hint_for_load.set(Some(
                    "Enter From and To dates (YYYY-MM-DD) with From before To.".to_owned(),
                ));
                return;
            };
            hint_for_load.set(None);
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let load_overdue = {
        let breakdown_for_load = overdue_breakdown_now;
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let mut plan_for_load = overdue_plan;
        let read_for_load = overdue_read;
        Callback::new(move |_: ()| {
            if !ready_for_load
                || !metric_allowed(
                    ExecutiveMetricKind::OverdueRequired,
                    purchases_for_load.as_ref(),
                )
            {
                return;
            }
            let Some(planned) = plan_metric(
                &plan_for_load.read().clone(),
                ExecutiveMetricKind::OverdueRequired,
                breakdown_for_load,
                "",
                "",
            ) else {
                return;
            };
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let evidence_kind_now = evidence_kind.read().clone();
    let evidence_allowed_now =
        purchases_ready && can_read_evidence(evidence_kind_now, shown_purchases.as_ref());
    let evidence_text_now = evidence_text.read().clone();
    let evidence_id_now = evidence_id.read().clone();
    let evidence_hint_now = evidence_hint.read().clone();
    let got_evidence_search = evidence_search_read.read();
    let evidence_search_matches_kind = evidence_search_plan
        .read()
        .as_ref()
        .is_some_and(|plan| plan.kind == evidence_kind_now);
    let evidence_rows_now: Vec<EvidenceRow> = if evidence_search_matches_kind {
        match scoped_view((*got_evidence_search).as_ref(), &scope_now) {
            View::Ready(Some(rows)) => evidence_page_rows(rows),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let evidence_search_loaded = evidence_search_matches_kind
        && matches!(scoped_view((*got_evidence_search).as_ref(), &scope_now), View::Ready(Some(_)));
    let evidence_search_error = if evidence_search_matches_kind {
        match scoped_view((*got_evidence_search).as_ref(), &scope_now) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let evidence_search_loading =
        evidence_search_plan.read().is_some() && evidence_search_read.pending();
    let evidence_has_more_now = evidence_search_matches_kind
        && match scoped_view((*got_evidence_search).as_ref(), &scope_now) {
            View::Ready(Some(rows)) => evidence_has_more(rows),
            _ => false,
        };
    let evidence_next_cursor = if evidence_has_more_now {
        next_evidence_cursor(evidence_kind_now, &evidence_rows_now)
    } else {
        None
    };
    let got_evidence_detail = evidence_detail_read.read();
    let evidence_detail_matches_kind = evidence_detail_plan
        .read()
        .as_ref()
        .is_some_and(|plan| plan.kind == evidence_kind_now);
    let evidence_detail_row: Option<EvidenceRow> = if evidence_detail_matches_kind {
        match scoped_view((*got_evidence_detail).as_ref(), &scope_now) {
            View::Ready(Some(Some(row))) => Some(row.clone()),
            _ => None,
        }
    } else {
        None
    };
    let evidence_detail_missing = evidence_detail_matches_kind
        && matches!(scoped_view((*got_evidence_detail).as_ref(), &scope_now), View::Ready(Some(None)));
    let evidence_detail_error = if evidence_detail_matches_kind {
        match scoped_view((*got_evidence_detail).as_ref(), &scope_now) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let evidence_detail_loading =
        evidence_detail_plan.read().is_some() && evidence_detail_read.pending();
    let load_evidence = {
        let kind_for_load = evidence_kind_now;
        let text_for_load = evidence_text_now.clone();
        let from_for_load = metric_from_now.clone();
        let to_for_load = metric_to_now.clone();
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let mut plan_for_load = evidence_search_plan;
        let mut hint_for_load = evidence_hint;
        let read_for_load = evidence_search_read;
        Callback::new(move |_: ()| {
            if !ready_for_load || !can_read_evidence(kind_for_load, purchases_for_load.as_ref()) {
                hint_for_load.set(Some(PACKAGE_TEXT.to_owned()));
                return;
            }
            let Some(planned) = plan_evidence_search(
                &plan_for_load.read().clone(),
                kind_for_load,
                purchases_for_load.as_ref(),
                &text_for_load,
                &from_for_load,
                &to_for_load,
                None,
            ) else {
                hint_for_load.set(Some(
                    if kind_for_load == ExecutiveMetricKind::Completions {
                        "Enter From and To dates (YYYY-MM-DD) with From before To, and keep the search to 100 characters."
                    } else {
                        "Keep the search to 100 characters."
                    }
                    .to_owned(),
                ));
                return;
            };
            hint_for_load.set(None);
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let load_more_evidence = {
        let kind_for_load = evidence_kind_now;
        let text_for_load = evidence_text_now.clone();
        let from_for_load = metric_from_now.clone();
        let to_for_load = metric_to_now.clone();
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let rows_for_load = evidence_rows_now.clone();
        let mut plan_for_load = evidence_search_plan;
        let mut hint_for_load = evidence_hint;
        let read_for_load = evidence_search_read;
        Callback::new(move |_: ()| {
            if !ready_for_load || !can_read_evidence(kind_for_load, purchases_for_load.as_ref()) {
                hint_for_load.set(Some(PACKAGE_TEXT.to_owned()));
                return;
            }
            let Some(cursor) = next_evidence_cursor(kind_for_load, &rows_for_load) else {
                return;
            };
            let Some(planned) = plan_evidence_search(
                &plan_for_load.read().clone(),
                kind_for_load,
                purchases_for_load.as_ref(),
                &text_for_load,
                &from_for_load,
                &to_for_load,
                Some(cursor),
            ) else {
                return;
            };
            hint_for_load.set(None);
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let load_evidence_detail = {
        let kind_for_load = evidence_kind_now;
        let id_for_load = evidence_id_now.clone();
        let from_for_load = metric_from_now.clone();
        let to_for_load = metric_to_now.clone();
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let mut plan_for_load = evidence_detail_plan;
        let mut hint_for_load = evidence_hint;
        let read_for_load = evidence_detail_read;
        Callback::new(move |_: ()| {
            if !ready_for_load || !can_read_evidence(kind_for_load, purchases_for_load.as_ref()) {
                hint_for_load.set(Some(PACKAGE_TEXT.to_owned()));
                return;
            }
            let Some(planned) = plan_evidence_detail(
                kind_for_load,
                purchases_for_load.as_ref(),
                &id_for_load,
                &from_for_load,
                &to_for_load,
            ) else {
                hint_for_load.set(Some(
                    if kind_for_load == ExecutiveMetricKind::Completions {
                        "Give one evidence id, and enter From and To dates (YYYY-MM-DD) with From before To."
                    } else {
                        "Give one evidence id."
                    }
                    .to_owned(),
                ));
                return;
            };
            hint_for_load.set(None);
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let retry_evidence_search = Callback::new(move |_: ()| {
        let mut r = evidence_search_read;
        r.restart();
    });
    let retry_evidence_detail = Callback::new(move |_: ()| {
        let mut r = evidence_detail_read;
        r.restart();
    });
    let retry_completions = Callback::new(move |_: ()| {
        let mut r = completions_read;
        r.restart();
    });
    let retry_overdue = Callback::new(move |_: ()| {
        let mut r = overdue_read;
        r.restart();
    });
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Learn home", &holding_slug)}
            div { class: "lrn-controls",
                button {
                    class: if is_mine { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                    aria_pressed: if is_mine { "true" } else { "false" },
                    onclick: move |_| toggle.call(()),
                    "My learning only"
                }
                span { class: "lrn-muted", "{scope_text}" }
            }
            section { class: "lrn-tiles", aria_label: "Learn summary",
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "Courses" }
                    span { class: "lrn-tile-value", "{course_value}" }
                    span { class: "lrn-tile-caption", "{course_caption}" }
                }
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "Enrollments" }
                    span { class: "lrn-tile-value", "{assign_value}" }
                    span { class: "lrn-tile-caption", "{assign_caption}" }
                }
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "In progress" }
                    span { class: "lrn-tile-value", "{active_value}" }
                    span { class: "lrn-tile-caption", "{active_caption}" }
                }
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "Finished" }
                    span { class: "lrn-tile-value", "{done_value}" }
                    span { class: "lrn-tile-caption", "{done_caption}" }
                }
            }
            if let Some(value) = &progress {
                if value.total > 0 {
                    section { class: "lrn-card", aria_label: "Course progress",
                        h2 { class: "lrn-h2", "Course progress" }
                        {progress_bar(value)}
                    }
                }
            }
            if let Some(value) = &progress {
                if value.total > 0 {
                    section { class: "lrn-card", aria_label: "Next up",
                        h2 { class: "lrn-h2", "Next up" }
                        if upcoming.is_empty() {
                            if value.finished == value.total {
                                p { class: "lrn-muted", "All caught up — every enrollment shown here is finished." }
                            }
                            if value.finished != value.total {
                                p { class: "lrn-muted", "Nothing is waiting to start or finish right now." }
                            }
                        }
                        if !upcoming.is_empty() {
                            div { class: "lrn-rows",
                                div { class: "lrn-row lrn-row-static",
                                    span {
                                        span { class: "lrn-row-title", "{next_title}" }
                                        span { class: "lrn-row-sub", "{next_sub}" }
                                    }
                                    span { class: "lrn-row-amount", "{next_score}" }
                                }
                            }
                            if upcoming.len() > 1 {
                                p { class: "lrn-muted", "{queued_text}" }
                            }
                            p { class: "lrn-muted", "Viewing progress does not record anything. Record progress in Assignments when you start or finish a lesson." }
                        }
                    }
                }
            }
            if let Some(error) = &progress_error {
                section { class: "lrn-card", aria_label: "Course progress",
                    h2 { class: "lrn-h2", "Course progress" }
                    {fail_block(error, retry_assignments)}
                }
            }
            if let Some(error) = &course_error {
                section { class: "lrn-card", aria_label: "Courses",
                    h2 { class: "lrn-h2", "Courses" }
                    {fail_block(error, retry_courses)}
                }
            }
            section { class: "lrn-card", aria_label: "Learning activity",
                h2 { class: "lrn-h2", "Learning activity" }
                if let Some(error) = &purchases_error {
                    {fail_block(error, retry_purchases)}
                }
                p { class: "lrn-muted", "Completions and overdue required learning for this workspace, cut overall or by month, branch, department or status where available. Reading these figures records nothing." }
                h3 { class: "lrn-h3", "{completions_title}" }
                div { class: "lrn-controls", role: "group", aria_label: "Completions breakdown",
                    for breakdown in metric_breakdowns_for(ExecutiveMetricKind::Completions) {
                        button {
                            key: "{breakdown.wire()}",
                            class: if breakdown == completions_breakdown_now { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                            aria_pressed: if breakdown == completions_breakdown_now { "true" } else { "false" },
                            disabled: completions_loading || !purchases_ready || !completions_allowed,
                            onclick: move |_| completions_breakdown.set(breakdown),
                            "{breakdown_label(breakdown)}"
                        }
                    }
                }
                div { class: "lrn-form",
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-metric-from", "From" }
                        input {
                            id: "lrn-metric-from",
                            class: "lrn-input",
                            r#type: "text",
                            placeholder: "2026-01-01",
                            value: "{metric_from_now}",
                            oninput: move |event| metric_from.set(event.value()),
                        }
                    }
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-metric-to", "To" }
                        input {
                            id: "lrn-metric-to",
                            class: "lrn-input",
                            r#type: "text",
                            placeholder: "2026-04-01",
                            value: "{metric_to_now}",
                            oninput: move |event| metric_to.set(event.value()),
                        }
                    }
                }
                if let Some(hint) = &metric_hint_now {
                    p { class: "lrn-muted", role: "status", "{hint}" }
                }
                if purchases_ready && !completions_allowed {
                    p { class: "lrn-muted", role: "status", "{PACKAGE_TEXT}" }
                }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: completions_loading || !purchases_ready || !completions_allowed,
                        onclick: move |_| load_completions.call(()),
                        if completions_loading { "Loading…" } else { "Load completions" }
                    }
                }
                if completions_loading {
                    p { class: "lrn-muted", role: "status", "Loading…" }
                }
                if let Some(error) = &completions_error {
                    {fail_block(error, retry_completions)}
                }
                if let Some(page) = &completions_page {
                    if page.rows.is_empty() {
                        p { class: "lrn-muted", "No completions in this range." }
                    }
                    for line in metric_lines(page) {
                        p { class: "lrn-muted", "{line}" }
                    }
                }
                h3 { class: "lrn-h3", "{overdue_title}" }
                div { class: "lrn-controls", role: "group", aria_label: "Overdue required learning breakdown",
                    for breakdown in metric_breakdowns_for(ExecutiveMetricKind::OverdueRequired) {
                        button {
                            key: "{breakdown.wire()}",
                            class: if breakdown == overdue_breakdown_now { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                            aria_pressed: if breakdown == overdue_breakdown_now { "true" } else { "false" },
                            disabled: overdue_loading || !purchases_ready || !overdue_allowed,
                            onclick: move |_| overdue_breakdown.set(breakdown),
                            "{breakdown_label(breakdown)}"
                        }
                    }
                }
                if purchases_ready && !overdue_allowed {
                    p { class: "lrn-muted", role: "status", "{PACKAGE_TEXT}" }
                }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: overdue_loading || !purchases_ready || !overdue_allowed,
                        onclick: move |_| load_overdue.call(()),
                        if overdue_loading { "Loading…" } else { "Load overdue" }
                    }
                }
                if overdue_loading {
                    p { class: "lrn-muted", role: "status", "Loading…" }
                }
                if let Some(error) = &overdue_error {
                    {fail_block(error, retry_overdue)}
                }
                if let Some(page) = &overdue_page {
                    if page.rows.is_empty() {
                        p { class: "lrn-muted", "No overdue required learning." }
                    }
                    for line in metric_lines(page) {
                        p { class: "lrn-muted", "{line}" }
                    }
                }
                h3 { class: "lrn-h3", "Evidence drill-down" }
                p { class: "lrn-muted", "Open the underlying completion or overdue evidence behind the figures above. Completions evidence uses the From and To dates above. Reading evidence records nothing." }
                div { class: "lrn-controls", role: "group", aria_label: "Evidence kind",
                    button {
                        class: if evidence_kind_now == ExecutiveMetricKind::Completions { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                        aria_pressed: if evidence_kind_now == ExecutiveMetricKind::Completions { "true" } else { "false" },
                        disabled: evidence_search_loading || evidence_detail_loading || !purchases_ready,
                        onclick: move |_| evidence_kind.set(ExecutiveMetricKind::Completions),
                        "Completions"
                    }
                    button {
                        class: if evidence_kind_now == ExecutiveMetricKind::OverdueRequired { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                        aria_pressed: if evidence_kind_now == ExecutiveMetricKind::OverdueRequired { "true" } else { "false" },
                        disabled: evidence_search_loading || evidence_detail_loading || !purchases_ready,
                        onclick: move |_| evidence_kind.set(ExecutiveMetricKind::OverdueRequired),
                        "Overdue required learning"
                    }
                }
                div { class: "lrn-form",
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-evidence-query", "Search evidence" }
                        input {
                            id: "lrn-evidence-query",
                            class: "lrn-input",
                            r#type: "text",
                            placeholder: "Course title search",
                            value: "{evidence_text_now}",
                            oninput: move |event| evidence_text.set(event.value()),
                        }
                    }
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-evidence-id", "Evidence id" }
                        input {
                            id: "lrn-evidence-id",
                            class: "lrn-input",
                            r#type: "text",
                            placeholder: "Completion event or assignment id",
                            value: "{evidence_id_now}",
                            oninput: move |event| evidence_id.set(event.value()),
                        }
                    }
                }
                if let Some(hint) = &evidence_hint_now {
                    p { class: "lrn-muted", role: "status", "{hint}" }
                }
                if purchases_ready && !evidence_allowed_now {
                    p { class: "lrn-muted", role: "status", "{PACKAGE_TEXT}" }
                }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: evidence_search_loading || !evidence_allowed_now,
                        onclick: move |_| load_evidence.call(()),
                        if evidence_search_loading { "Loading…" } else { "Load evidence" }
                    }
                    button {
                        class: "lrn-btn",
                        disabled: evidence_detail_loading || !evidence_allowed_now,
                        onclick: move |_| load_evidence_detail.call(()),
                        if evidence_detail_loading { "Loading…" } else { "View evidence" }
                    }
                    if evidence_next_cursor.is_some() {
                        button {
                            class: "lrn-btn",
                            disabled: evidence_search_loading || !evidence_allowed_now,
                            onclick: move |_| load_more_evidence.call(()),
                            "Load next page"
                        }
                    }
                }
                if evidence_search_loading || evidence_detail_loading {
                    p { class: "lrn-muted", role: "status", "Loading…" }
                }
                if let Some(error) = &evidence_search_error {
                    {fail_block(error, retry_evidence_search)}
                }
                if let Some(error) = &evidence_detail_error {
                    {fail_block(error, retry_evidence_detail)}
                }
                if evidence_search_loaded && evidence_rows_now.is_empty() {
                    p { class: "lrn-muted", "No matching evidence." }
                }
                for line in evidence_lines(&evidence_rows_now) {
                    p { class: "lrn-muted", "{line}" }
                }
                if evidence_detail_missing {
                    p { class: "lrn-muted", "No matching evidence for that id." }
                }
                if let Some(row) = &evidence_detail_row {
                    p { class: "lrn-muted", "{evidence_line(row)}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CourseList(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    initial_search: Option<String>,
) -> Element {
    let mut scope_sig = use_signal(|| learn_scope(&port, &holding_slug, ""));
    let scope_now = learn_scope(&port, &holding_slug, "");
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_courses().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut search = use_signal(move || initial_search.clone().unwrap_or_default());
    let mut enroll_learner = use_signal(String::new);
    let mut enroll_due = use_signal(String::new);
    let mut enroll_reason = use_signal(String::new);
    let mut enroll_draft = use_signal(|| None::<EnrollDraft>);
    let mut create_title = use_signal(String::new);
    let mut create_description = use_signal(String::new);
    let mut create_provider = use_signal(String::new);
    let mut create_duration = use_signal(String::new);
    let mut create_required = use_signal(String::new);
    let mut create_draft = use_signal(|| None::<CourseCreateDraft>);
    let mut create_list_seen = use_signal(|| None::<String>);
    let mut review_pick = use_signal(|| CourseAction::Publish);
    let mut review_reason = use_signal(String::new);
    let mut review_draft = use_signal(|| None::<CourseChangeDraft>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_course(&id).await,
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let third = port.clone();
    let enroll = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_assignments().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fourth = port.clone();
    let access = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_workspace_access().await };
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
    let fifth = port.clone();
    let enroll_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = enroll_draft.read().clone();
            match current {
                Some(want) => p.create_assignment(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let sixth = port.clone();
    let create_write = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = create_draft.read().clone();
            match current {
                Some(want) => p.create_course(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let seventh = port.clone();
    let review_write = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = review_draft.read().clone();
            match current {
                Some(want) => {
                    p.change_course(&want.course_id, &want.change, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        picked.set(None);
        enroll_draft.set(None);
        create_draft.set(None);
        review_draft.set(None);
    }
    let got = list.read();
    let (items, list_error, list_ready) = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None, true),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, false),
    };
    let waiting = !list_ready && list_error.is_none();
    let search_now = search.read().clone();
    let rows = filter_courses(&items, &search_now)
        .iter()
        .map(course_row)
        .collect::<Vec<Row>>();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_enroll = enroll.read();
    let (enroll_items, enroll_error) = match scoped_view((*got_enroll).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let enroll_waiting = (*got_enroll).is_none();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_enroll = Callback::new(move |_: ()| {
        let mut r = enroll;
        r.restart();
    });
    let retry_access = Callback::new(move |_: ()| {
        let mut r = access;
        r.restart();
    });
    let retry_purchases = Callback::new(move |_: ()| {
        let mut r = purchases;
        r.restart();
    });
    let got_access = access.read();
    let (shown_access, access_error, access_ready) =
        match scoped_view((*got_access).as_ref(), &scope_now) {
            View::Ready(value) => (Some(value.clone()), None, true),
            View::Fail(error) => (None, Some(error.clone()), false),
            View::Wait => (None, None, false),
        };
    let got_purchases = purchases.read();
    let purchases_error = match scoped_view((*got_purchases).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let (shown_purchases, purchases_ready) =
        purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let denied = matches!(
        access_error,
        Some(LearnError::Unauthorized | LearnError::Forbidden)
    ) || matches!(
        purchases_error,
        Some(LearnError::Unauthorized | LearnError::Forbidden)
    );
    let denied_error = if matches!(access_error, Some(LearnError::Unauthorized | LearnError::Forbidden)) {
        access_error.clone()
    } else {
        purchases_error.clone()
    };
    let retry_denied = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut a = access;
        a.restart();
        let mut p = purchases;
        p.restart();
    });
    let rows = if denied { Vec::new() } else { rows };
    let want = if denied { None } else { want };
    let shown_course = match scoped_view((*got_record).as_ref(), &scope_now) {
        View::Ready(Some(course)) => Some(course.clone()),
        _ => None,
    };
    let record_ready = matches!(
        scoped_view((*got_record).as_ref(), &scope_now),
        View::Ready(_)
    );
    let got_enroll_write = enroll_write.read();
    let saved_assignment = match scoped_view((*got_enroll_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let enroll_fail = match scoped_view((*got_enroll_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let enroll_saving = enroll_draft.read().is_some() && enroll_write.pending();
    let learner_now = enroll_learner.read().clone();
    let due_now = enroll_due.read().clone();
    let enroll_reason_now = enroll_reason.read().clone();
    let enroll_handlers = EnrollHandlers {
        learner: Callback::new(move |value: String| enroll_learner.set(value)),
        due: Callback::new(move |value: String| enroll_due.set(value)),
        reason: Callback::new(move |value: String| enroll_reason.set(value)),
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let learner_for_submit = learner_now.clone();
            let due_for_submit = due_now.clone();
            let reason_for_submit = enroll_reason_now.clone();
            let error_for_submit = enroll_fail.clone();
            let write_for_submit = enroll_write;
            let mut draft_for_submit = enroll_draft;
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
            let mut r = record;
            r.restart();
            let mut e = enroll;
            e.restart();
            let mut a = access;
            a.restart();
            enroll_draft.set(None);
            enroll_learner.set(String::new());
            enroll_due.set(String::new());
            enroll_reason.set(String::new());
            review_draft.set(None);
            review_reason.set(String::new());
            review_pick.set(CourseAction::Publish);
            let mut rw = review_write;
            rw.restart();
            let mut w = enroll_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = shown_course.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = enroll_fail.clone();
            let write_for_retry = enroll_write;
            let mut draft_for_retry = enroll_draft;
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
            let write_for_dismiss = enroll_write;
            Callback::new(move |_: ()| {
                enroll_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_review_write = review_write.read();
    let saved_review = match scoped_view((*got_review_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let review_fail = match scoped_view((*got_review_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_saving = review_draft.read().is_some() && review_write.pending();
    let review_reason_now = review_reason.read().clone();
    let review_actions_now = match (&shown_course, &shown_access) {
        (Some(course), Some(value)) => {
            course_actions_for_purchased(course, value, shown_purchases.as_ref())
        }
        _ => Vec::new(),
    };
    let review_pick_raw = review_pick.read().clone();
    let review_pick_now = if review_actions_now.contains(&review_pick_raw) {
        review_pick_raw
    } else {
        review_actions_now
            .first()
            .copied()
            .unwrap_or(CourseAction::Publish)
    };
    let review_handlers = CourseReviewHandlers {
        pick: Callback::new(move |value: CourseAction| review_pick.set(value)),
        reason: Callback::new(move |value: String| review_reason.set(value)),
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let pick_for_submit = review_pick_now;
            let reason_for_submit = review_reason_now.clone();
            let error_for_submit = review_fail.clone();
            let write_for_submit = review_write;
            let mut draft_for_submit = review_draft;
            Callback::new(move |_: ()| {
                if course_change_resumable(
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
                let Some(planned) = plan_course_change_purchased(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
                    purchases_for_submit.as_ref(),
                    pick_for_submit,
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
            let mut r = record;
            r.restart();
            let mut a = access;
            a.restart();
            review_draft.set(None);
            review_reason.set(String::new());
            review_pick.set(CourseAction::Publish);
            let mut w = review_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = shown_course.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = review_fail.clone();
            let write_for_retry = review_write;
            let mut draft_for_retry = review_draft;
            Callback::new(move |_: ()| {
                if !course_change_resumable(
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
            let write_for_dismiss = review_write;
            Callback::new(move |_: ()| {
                review_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_create_write = create_write.read();
    let saved_course = match scoped_view((*got_create_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let create_fail = match scoped_view((*got_create_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let create_saving = create_draft.read().is_some() && create_write.pending();
    use_effect(move || {
        let effect_scope = scope_sig.read().clone();
        let got = create_write.read();
        let saved = match scoped_view((*got).as_ref(), &effect_scope) {
            View::Ready(Some(item)) => Some(item.clone()),
            _ => None,
        };
        let seen = create_list_seen.read().clone();
        if let Some(tag) = course_create_list_refresh(&seen, &effect_scope, saved.as_ref()) {
            create_list_seen.set(Some(tag));
            let mut l = list;
            l.restart();
        }
    });
    let create_title_now = create_title.read().clone();
    let create_description_now = create_description.read().clone();
    let create_provider_now = create_provider.read().clone();
    let create_duration_now = create_duration.read().clone();
    let create_required_now = create_required.read().clone();
    let create_handlers = CourseCreateHandlers {
        title: Callback::new(move |value: String| create_title.set(value)),
        description: Callback::new(move |value: String| create_description.set(value)),
        provider: Callback::new(move |value: String| create_provider.set(value)),
        duration: Callback::new(move |value: String| create_duration.set(value)),
        required_for: Callback::new(move |value: String| create_required.set(value)),
        submit: {
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let title_for_submit = create_title_now.clone();
            let description_for_submit = create_description_now.clone();
            let provider_for_submit = create_provider_now.clone();
            let duration_for_submit = create_duration_now.clone();
            let required_for_submit = create_required_now.clone();
            let error_for_submit = create_fail.clone();
            let write_for_submit = create_write;
            let mut draft_for_submit = create_draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_submit.pending()) {
                    return;
                }
                if create_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    access_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(value) = access_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_create_course_purchased(
                    &draft_for_submit.read().clone(),
                    &value,
                    purchases_for_submit.as_ref(),
                    &title_for_submit,
                    &description_for_submit,
                    &provider_for_submit,
                    &duration_for_submit,
                    &required_for_submit,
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
            create_draft.set(None);
            create_title.set(String::new());
            create_description.set(String::new());
            create_provider.set(String::new());
            create_duration.set(String::new());
            create_required.set(String::new());
            let mut w = create_write;
            w.restart();
        }),
        retry: {
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = create_fail.clone();
            let write_for_retry = create_write;
            let mut draft_for_retry = create_draft;
            Callback::new(move |_: ()| {
                if !create_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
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
            let write_for_dismiss = create_write;
            Callback::new(move |_: ()| {
                create_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let enroll_pick_held = replay_held(&enroll_draft.read().clone(), enroll_fail.as_ref());
    let review_pick_held = replay_held(&review_draft.read().clone(), review_fail.as_ref());
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Courses", &holding_slug)}
            section { class: "lrn-card", aria_label: "Courses",
                h2 { class: "lrn-h2", "Courses" }
                if waiting && !denied && list_error.is_none() {
                    p { class: "lrn-muted", "Loading…" }
                }
                if !denied {
                    if let Some(error) = &list_error {
                        {fail_block(error, retry_list)}
                    }
                }
                if !waiting && list_error.is_none() && !denied && !items.is_empty() {
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-course-search", "Search courses" }
                        input {
                            id: "lrn-course-search",
                            class: "lrn-input",
                            r#type: "text",
                            maxlength: "120",
                            placeholder: "Search this view",
                            value: "{search_now}",
                            oninput: move |event| search.set(event.value()),
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied && items.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No courses yet" }
                        p { class: "lrn-muted", "New courses will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !items.is_empty() && rows.is_empty() {
                    p { class: "lrn-muted", "No courses match your search." }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                if pick_blocked(&[enroll_pick_held, review_pick_held]) {
                                    return;
                                }
                                picked.set(Some(row.id.clone()));
                                enroll_draft.set(None);
                                enroll_learner.set(String::new());
                                enroll_due.set(String::new());
                                enroll_reason.set(String::new());
                                review_draft.set(None);
                                review_reason.set(String::new());
                                review_pick.set(CourseAction::Publish);
                                let mut rw = review_write;
                                rw.restart();
                                let mut w = enroll_write;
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
                if denied {
                    if let Some(error) = &denied_error {
                        {fail_block(error, retry_denied)}
                    }
                }
                if list_ready {
                    if !denied {
                        if let Some(error) = &access_error {
                            {fail_block(error, retry_access)}
                        }
                        if let Some(error) = &purchases_error {
                            {fail_block(error, retry_purchases)}
                        }
                    }
                    if access_ready && purchases_ready {
                        {course_create_block(shown_access.as_ref(), shown_purchases.as_ref(), &create_title_now, &create_description_now, &create_provider_now, &create_duration_now, &create_required_now, create_saving, create_resumable(&create_draft.read().clone(), create_fail.as_ref(), shown_access.as_ref(), shown_purchases.as_ref()), create_stale(&create_draft.read().clone(), create_fail.as_ref(), shown_access.as_ref(), shown_purchases.as_ref()), saved_course.as_ref(), create_fail.as_ref(), create_handlers)}
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Course record",
                    h2 { class: "lrn-h2", "Course {id}" }
                    match scoped_view((*got_record).as_ref(), &scope_now) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(course)) => rsx! {
                            {course_detail(course)}
                            {course_review_block(course, shown_access.as_ref(), shown_purchases.as_ref(), review_pick_now, &review_reason_now, review_saving, course_change_resumable(&review_draft.read().clone(), review_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), course_change_stale(&review_draft.read().clone(), review_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), saved_review.as_ref(), review_fail.as_ref(), review_handlers)}
                            {enroll_block(course, shown_access.as_ref(), shown_purchases.as_ref(), &learner_now, &due_now, &enroll_reason_now, enroll_saving, enroll_resumable(&enroll_draft.read().clone(), enroll_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), enroll_stale(&enroll_draft.read().clone(), enroll_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), saved_assignment.as_ref(), enroll_fail.as_ref(), enroll_handlers)}
                        },
                        View::Ready(None) => not_found("Course not found"),
                    }
                    if record_ready && enroll_waiting {
                        p { class: "lrn-muted", "Loading enrollment progress…" }
                    }
                    if record_ready {
                        if let Some(error) = &enroll_error {
                            {fail_block(error, retry_enroll)}
                        }
                    }
                    if record_ready && !enroll_waiting && enroll_error.is_none() {
                        {course_progress_block(&enroll_items, id)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CourseRecord(port: Arc<dyn LearnPort>, holding_slug: String, id: String) -> Element {
    course_record_inner(port, holding_slug, id, false)
}

fn course_record_inner(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
    supplement: bool,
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
            let out = { p.get_course(&want).await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let second = port.clone();
    let enroll = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_assignments().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut enroll_learner = use_signal(String::new);
    let mut enroll_due = use_signal(String::new);
    let mut enroll_reason = use_signal(String::new);
    let mut enroll_draft = use_signal(|| None::<EnrollDraft>);
    let mut review_pick = use_signal(|| CourseAction::Publish);
    let mut review_reason = use_signal(String::new);
    let mut review_draft = use_signal(|| None::<CourseChangeDraft>);
    let mut course_baseline = use_signal(|| None::<LearnCourseDraft>);
    let guard_ctx = try_consume_context::<LearnGuard>();
    let third = port.clone();
    let access = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_workspace_access().await };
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
    let fourth = port.clone();
    let enroll_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = enroll_draft.read().clone();
            match current {
                Some(want) => p.create_assignment(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let review_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = review_draft.read().clone();
            match current {
                Some(want) => {
                    p.change_course(&want.course_id, &want.change, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        };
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
                    p.list_course_documents(&doc_id, doc_version).await.map(Some)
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
    let eighth = port.clone();
    let doc_available = use_resource(move || {
        let p = eighth.clone();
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
    let ninth = port.clone();
    let doc_write = use_resource(move || {
        let p = ninth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = doc_add_draft.read().clone();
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
    let tenth = port.clone();
    let doc_bind_write = use_resource(move || {
        let p = tenth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = doc_bind_draft.read().clone();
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
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        enroll_draft.set(None);
        enroll_learner.set(String::new());
        enroll_due.set(String::new());
        enroll_reason.set(String::new());
        review_draft.set(None);
        review_reason.set(String::new());
        review_pick.set(CourseAction::Publish);
        doc_target.set(None);
        doc_picked.set(None);
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        course_baseline.set(None);
    }
    if *want_sig.peek() != id {
        want_sig.set(id.clone());
    }
    use_effect(move || {
        let effect_scope = scope_sig.read().clone();
        let got_purchases = purchases.read();
        let (controls, ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &effect_scope));
        let got_record = record.read();
        let shown = match scoped_view((*got_record).as_ref(), &effect_scope) {
            View::Ready(Some(course)) => Some(course.clone()),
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
        let want = shown.as_ref().and_then(|course| {
            course_doc_target_at(
                shown.as_ref(),
                controls.as_ref(),
                ready,
                doc_target_version(effective.as_ref(), course.version),
            )
        });
        if doc_target.read().clone() != want {
            doc_target.set(want);
            let mut d = docs;
            d.restart();
        }
    });
    let got = record.read();
    let got_enroll = enroll.read();
    let (enroll_items, enroll_error) = match scoped_view((*got_enroll).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let enroll_waiting = (*got_enroll).is_none();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_enroll = Callback::new(move |_: ()| {
        let mut r = enroll;
        r.restart();
    });
    let got_access = access.read();
    let shown_access = match scoped_view((*got_access).as_ref(), &scope_now) {
        View::Ready(value) => Some(value.clone()),
        _ => None,
    };
    let got_purchases = purchases.read();
    let (shown_purchases, purchases_ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let shown_course = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(Some(course)) => Some(course.clone()),
        _ => None,
    };
    let record_ready = matches!(
        scoped_view((*got).as_ref(), &scope_now),
        View::Ready(_)
    );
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
        && shown_course.as_ref().is_some_and(|course| {
            can_read_course_documents(course)
                && !can_read_course_documents_purchased(course, shown_purchases.as_ref())
        });
    let docs_waiting = ((*got_docs).is_none() && doc_target.read().is_some())
        || (shown_course.as_ref().is_some_and(can_read_course_documents) && !purchases_ready);
    let retry_docs = Callback::new(move |_: ()| {
        let mut d = docs;
        d.restart();
    });
    let got_enroll_write = enroll_write.read();
    let saved_assignment = match scoped_view((*got_enroll_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let enroll_fail = match scoped_view((*got_enroll_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let enroll_saving = enroll_draft.read().is_some() && enroll_write.pending();
    let learner_now = enroll_learner.read().clone();
    let due_now = enroll_due.read().clone();
    let enroll_reason_now = enroll_reason.read().clone();
    let enroll_handlers = EnrollHandlers {
        learner: Callback::new(move |value: String| enroll_learner.set(value)),
        due: Callback::new(move |value: String| enroll_due.set(value)),
        reason: Callback::new(move |value: String| enroll_reason.set(value)),
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let learner_for_submit = learner_now.clone();
            let due_for_submit = due_now.clone();
            let reason_for_submit = enroll_reason_now.clone();
            let error_for_submit = enroll_fail.clone();
            let write_for_submit = enroll_write;
            let mut draft_for_submit = enroll_draft;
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
            let mut r = record;
            r.restart();
            let mut e = enroll;
            e.restart();
            let mut a = access;
            a.restart();
            enroll_draft.set(None);
            enroll_learner.set(String::new());
            enroll_due.set(String::new());
            enroll_reason.set(String::new());
            review_draft.set(None);
            review_reason.set(String::new());
            review_pick.set(CourseAction::Publish);
            let mut rw = review_write;
            rw.restart();
            let mut w = enroll_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = shown_course.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = enroll_fail.clone();
            let write_for_retry = enroll_write;
            let mut draft_for_retry = enroll_draft;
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
            let write_for_dismiss = enroll_write;
            Callback::new(move |_: ()| {
                enroll_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_review_write = review_write.read();
    let saved_review = match scoped_view((*got_review_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let review_fail = match scoped_view((*got_review_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_saving = review_draft.read().is_some() && review_write.pending();
    let review_reason_now = review_reason.read().clone();
    let review_actions_now = match (&shown_course, &shown_access) {
        (Some(course), Some(value)) => {
            course_actions_for_purchased(course, value, shown_purchases.as_ref())
        }
        _ => Vec::new(),
    };
    let review_pick_raw = review_pick.read().clone();
    let review_pick_now = if review_actions_now.contains(&review_pick_raw) {
        review_pick_raw
    } else {
        review_actions_now
            .first()
            .copied()
            .unwrap_or(CourseAction::Publish)
    };
    let review_handlers = CourseReviewHandlers {
        pick: Callback::new(move |value: CourseAction| review_pick.set(value)),
        reason: Callback::new(move |value: String| review_reason.set(value)),
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let pick_for_submit = review_pick_now;
            let reason_for_submit = review_reason_now.clone();
            let error_for_submit = review_fail.clone();
            let write_for_submit = review_write;
            let mut draft_for_submit = review_draft;
            Callback::new(move |_: ()| {
                if course_change_resumable(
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
                let Some(planned) = plan_course_change_purchased(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
                    purchases_for_submit.as_ref(),
                    pick_for_submit,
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
            let mut r = record;
            r.restart();
            let mut a = access;
            a.restart();
            review_draft.set(None);
            review_reason.set(String::new());
            review_pick.set(CourseAction::Publish);
            let mut w = review_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = shown_course.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = review_fail.clone();
            let write_for_retry = review_write;
            let mut draft_for_retry = review_draft;
            Callback::new(move |_: ()| {
                if !course_change_resumable(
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
            let write_for_dismiss = review_write;
            Callback::new(move |_: ()| {
                review_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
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
    let doc_version = shown_course
        .as_ref()
        .map(|course| doc_target_version(doc_effective_page.as_ref(), course.version));
    let doc_add_held = shown_course.as_ref().is_some_and(|course| {
        doc_add_resumable(
            &doc_add_draft.read().clone(),
            &course.id,
            doc_version.unwrap_or(course.version),
            doc_fail.as_ref(),
        )
    });
    let doc_bind_held = shown_course.as_ref().is_some_and(|course| {
        doc_effective_page
            .as_ref()
            .and_then(can_bind_document_set)
            .is_some_and(|set_id| {
                doc_bind_resumable(
                    &doc_bind_draft.read().clone(),
                    &set_id,
                    &course.id,
                    doc_version.unwrap_or(course.version),
                    doc_bind_fail.as_ref(),
                )
            })
    });
    let doc_held = doc_add_held || doc_bind_held;
    let doc_busy = (doc_add_draft.read().is_some() && doc_write.pending())
        || (doc_bind_draft.read().is_some() && doc_bind_write.pending());
    let course_draft_now = LearnCourseDraft {
        enroll_learner: learner_now.clone(),
        enroll_due: due_now.clone(),
        enroll_reason: enroll_reason_now.clone(),
        review_pick: review_pick.read().clone(),
        review_reason: review_reason_now.clone(),
        doc_picked: doc_picked.read().is_some(),
    };
    if course_baseline.peek().is_none() {
        course_baseline.set(Some(course_draft_now.clone()));
    }
    if saved_assignment.is_some()
        || saved_review.is_some()
        || doc_saved.is_some()
        || doc_bind_saved.is_some()
    {
        if !matches!(&*course_baseline.peek(), Some(base) if base == &course_draft_now) {
            course_baseline.set(Some(course_draft_now.clone()));
        }
    }
    let course_held = enroll_resumable(
        &enroll_draft.read().clone(),
        enroll_fail.as_ref(),
        shown_course.as_ref(),
        shown_access.as_ref(),
        shown_purchases.as_ref(),
    ) || course_change_resumable(
        &review_draft.read().clone(),
        review_fail.as_ref(),
        shown_course.as_ref(),
        shown_access.as_ref(),
        shown_purchases.as_ref(),
    ) || doc_held;
    let course_dirty = matches!(&*course_baseline.peek(), Some(base) if learn_course_dirty(&course_draft_now, base, course_held));
    learn_sync_guard(&guard_ctx, course_dirty);
    let doc_manageable = purchases_ready
        && shown_course.as_ref().is_some_and(|course| {
            can_manage_course_documents(course, shown_access.as_ref(), shown_purchases.as_ref())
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
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let ready_for_submit = purchases_ready;
            let version_for_submit = doc_version;
            let file_for_submit = doc_ready_file.clone();
            let error_for_submit = doc_fail.clone();
            let write_for_submit = doc_write;
            let mut draft_for_submit = doc_add_draft;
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
            let version_for_bind = doc_version;
            let access_for_bind = shown_access.clone();
            let purchases_for_bind = shown_purchases.clone();
            let ready_for_bind = purchases_ready;
            let page_for_bind = doc_effective_page.clone();
            let error_for_bind = doc_bind_fail.clone();
            let write_for_bind = doc_bind_write;
            let mut draft_for_bind = doc_bind_draft;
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
            input_id: "lrn-course-documents-file".to_owned(),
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
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Course", &holding_slug)}
            section { class: "lrn-card", aria_label: "Course record",
                match scoped_view((*got).as_ref(), &scope_now) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(course)) => rsx! {
                            {course_detail(course)}
                            {documents_block("Course material", doc_effective_page.as_ref(), docs_waiting && doc_effective_page.is_none(), docs_blocked, docs_error.as_ref(), retry_docs, doc_manage, &port)}
                            {course_review_block(course, shown_access.as_ref(), shown_purchases.as_ref(), review_pick_now, &review_reason_now, review_saving, course_change_resumable(&review_draft.read().clone(), review_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), course_change_stale(&review_draft.read().clone(), review_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), saved_review.as_ref(), review_fail.as_ref(), review_handlers)}
                            if !supplement {
                                {enroll_block(course, shown_access.as_ref(), shown_purchases.as_ref(), &learner_now, &due_now, &enroll_reason_now, enroll_saving, enroll_resumable(&enroll_draft.read().clone(), enroll_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), enroll_stale(&enroll_draft.read().clone(), enroll_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), saved_assignment.as_ref(), enroll_fail.as_ref(), enroll_handlers)}
                            }
                        },
                    View::Ready(None) => not_found("Course not found"),
                }
                if record_ready && enroll_waiting {
                    p { class: "lrn-muted", "Loading enrollment progress…" }
                }
                if record_ready {
                    if let Some(error) = &enroll_error {
                        {fail_block(error, retry_enroll)}
                    }
                }
                if record_ready && !enroll_waiting && enroll_error.is_none() {
                    {course_progress_block(&enroll_items, &id)}
                }
            }
        }
    }
}

pub fn record_section(section: Option<&str>) -> Option<&'static str> {
    match section {
        None | Some("") | Some("overview") => Some("overview"),
        Some(_) => None,
    }
}

#[allow(non_snake_case)]
pub fn CourseRecordSection(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                {head("Course", &holding_slug)}
                section { class: "lrn-card", aria_label: "Course record",
                    {not_found("Course not found")}
                }
            }
        }
    } else {
        CourseRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn CourseRecordPane(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
) -> Element {
    course_record_inner(port, holding_slug, id, true)
}

#[allow(non_snake_case)]
pub fn CourseRecordPaneSection(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                {head("Course", &holding_slug)}
                section { class: "lrn-card", aria_label: "Course record",
                    {not_found("Course not found")}
                }
            }
        }
    } else {
        CourseRecordPane(port, holding_slug, id)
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
        let mut draft_for_retry = draft;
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
            let mut revoke_draft_for_retry = revoke_draft;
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
            let mut draft_for_retry = benefit_draft;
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
            let mut draft_for_retry = assign_draft;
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
        let mut draft_for_retry = draft;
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
            let mut revoke_draft_for_retry = revoke_draft;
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
            let mut draft_for_retry = benefit_draft;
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
            let mut draft_for_retry = draft;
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

fn worker_view_block(view: &WorkerView) -> Element {
    let readiness = readiness_text(&view.readiness);
    rsx! {
        div {
            p { class: "lrn-muted", role: "status", "{readiness}" }
            if let Some(account) = &view.account {
                p { class: "lrn-muted", "{account.name} · {account.email}" }
            }
            if let Some(person) = &view.person {
                h3 { class: "lrn-h3", "{person.legal_name}" }
            }
            if let Some(engagement) = &view.engagement {
                p {
                    class: "lrn-muted",
                    "{engagement.job_title} · {engagement.status}"
                }
            }
            if let Some(placement) = &view.placement {
                p { class: "lrn-muted", "Placement: {placement.status}" }
            }
            if view.available && view.person.is_none() && view.account.is_some() {
                p { class: "lrn-muted", "This account needs its reviewed employee profile." }
            }
        }
    }
}

pub struct WorkerSearchHandlers {
    pub account_query: Callback<String>,
    pub people_query: Callback<String>,
    pub account_pick: Callback<String>,
    pub person_pick: Callback<String>,
    pub search_accounts: Callback<()>,
    pub search_people: Callback<()>,
    pub review: Callback<()>,
}

fn worker_search_block(
    view: &WorkerView,
    accounts: &[WorkerAccount],
    people: &[WorkerPersonOption],
    account_query: &str,
    people_query: &str,
    account_pick: &str,
    person_pick: &str,
    busy: bool,
    h: WorkerSearchHandlers,
) -> Element {
    let account_value = if account_pick.trim().is_empty() {
        view.account.as_ref().map(|item| item.id.as_str()).unwrap_or("")
    } else {
        account_pick.trim()
    };
    let person_value = if !person_pick.trim().is_empty() {
        person_pick.trim()
    } else if account_pick.trim().is_empty() {
        view.person.as_ref().map(|item| item.id.as_str()).unwrap_or("")
    } else {
        ""
    };
    let can_review = !account_value.is_empty() && !busy && view.available;
    rsx! {
        div {
            div { class: "lrn-form",
                div { class: "lrn-filter",
                    label { class: "lrn-label", r#for: "lrn-worker-account-query", "Search Company accounts" }
                    input {
                        id: "lrn-worker-account-query",
                        class: "lrn-input",
                        r#type: "text",
                        maxlength: "120",
                        value: "{account_query}",
                        disabled: busy,
                        oninput: move |event| h.account_query.call(event.value()),
                    }
                }
                div { class: "lrn-filter",
                    label { class: "lrn-label", r#for: "lrn-worker-people-query", "Search unlinked employee profiles" }
                    input {
                        id: "lrn-worker-people-query",
                        class: "lrn-input",
                        r#type: "text",
                        maxlength: "120",
                        value: "{people_query}",
                        disabled: busy,
                        oninput: move |event| h.people_query.call(event.value()),
                    }
                }
            }
            div { class: "lrn-actions",
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    disabled: busy,
                    onclick: move |_| h.search_accounts.call(()),
                    "Search eligible accounts"
                }
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    disabled: busy,
                    onclick: move |_| h.search_people.call(()),
                    "Search eligible employee profiles"
                }
            }
            div { class: "lrn-form",
                div { class: "lrn-filter",
                    label { class: "lrn-label", r#for: "lrn-worker-account", "Eligible account" }
                    select {
                        id: "lrn-worker-account",
                        class: "lrn-input",
                        value: "{account_value}",
                        disabled: busy,
                        onchange: move |event| h.account_pick.call(event.value()),
                        option { value: "", "Choose an actual account" }
                        for account in accounts.to_vec() {
                            option { key: "{account.id}", value: "{account.id}", "{account.name} · {account.email}" }
                        }
                    }
                }
                div { class: "lrn-filter",
                    label { class: "lrn-label", r#for: "lrn-worker-person", "Existing employee profile" }
                    select {
                        id: "lrn-worker-person",
                        class: "lrn-input",
                        value: "{person_value}",
                        disabled: busy,
                        onchange: move |event| h.person_pick.call(event.value()),
                        option { value: "", "Choose an existing profile if needed, or review the Account alone" }
                        for person in people.to_vec() {
                            option { key: "{person.id}", value: "{person.id}", "{person.legal_name}" }
                        }
                    }
                }
            }
            div { class: "lrn-actions",
                button {
                    class: "lrn-btn",
                    disabled: !can_review,
                    onclick: move |_| h.review.call(()),
                    "Review selected Account and Person"
                }
                if busy {
                    span { class: "lrn-muted", role: "status", "Loading…" }
                }
            }
        }
    }
}

pub struct WorkerModeHandlers {
    pub submit: Callback<()>,
    pub preview: Callback<()>,
    pub discard: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_preview: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn worker_mode_block(
    mode: WorkerMode,
    view: &WorkerView,
    mut form: Signal<WorkerForm>,
    source_changed: bool,
    saving: bool,
    locked: bool,
    saved: Option<&WorkerOutcome>,
    error: Option<&LearnError>,
    preview_loading: bool,
    preview_state: Option<&WorkerPreviewState>,
    preview_error: Option<&LearnError>,
    h: WorkerModeHandlers,
) -> Element {
    let now = form.read().clone();
    let account_email = view
        .account
        .as_ref()
        .map(|account| account.email.clone())
        .unwrap_or_default();
    let person_name = view
        .person
        .as_ref()
        .map(|person| person.legal_name.clone())
        .unwrap_or_default();
    let placement_id = view
        .placement
        .as_ref()
        .map(|item| item.id.clone())
        .unwrap_or_default();
    let departments: Vec<_> = view
        .departments
        .iter()
        .filter(|item| item.branch_id.as_deref() == Some(now.branch_id.trim()))
        .cloned()
        .collect();
    let placement_ready = match preview_state {
        Some(state) => {
            state.preview.ready
                && !source_changed
                && worker_placement_request(view, &now, true)
                    .is_some_and(|request| request == state.request)
                && state.source == worker_source_of(view)
        }
        None => false,
    };
    let ready = match mode {
        WorkerMode::Create => worker_create_ok(view, &now),
        WorkerMode::Link => worker_link_ok(view, &now),
        WorkerMode::Placement => placement_ready,
        WorkerMode::Cancel => can_cancel_worker(view),
    } && !source_changed;
    let title = match mode {
        WorkerMode::Create => "Prepare employee profile",
        WorkerMode::Link => "Link original employee profile",
        WorkerMode::Placement => "Preview and submit placement",
        WorkerMode::Cancel => "Cancel future placement",
    };
    let submit_label = if mode == WorkerMode::Cancel {
        "Confirm cancellation"
    } else {
        "Save reviewed request"
    };
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "{title}" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Saved" }
                    p { class: "lrn-muted", "Saved and current worker status reloaded." }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh worker status" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.discard.call(()), "Dismiss" }
                    }
                    p { class: "lrn-muted", "Saved worker {done.receipt.id}" }
                }
            }
            if saved.is_none() {
                if source_changed {
                    p {
                        class: "lrn-muted",
                        role: "status",
                        "This draft retains its original Company, account and version. Return to that context to confirm its request."
                    }
                }
                if mode == WorkerMode::Create {
                    div { class: "lrn-form",
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-legal", "Legal name" }
                            input {
                                id: "lrn-worker-legal",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "200",
                                value: "{now.legal_name}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().legal_name = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-preferred", "Preferred name" }
                            input {
                                id: "lrn-worker-preferred",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "160",
                                value: "{now.preferred_name}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().preferred_name = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", "Selected account email" }
                            p { class: "lrn-muted", "{account_email}" }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-phone", "Phone" }
                            input {
                                id: "lrn-worker-phone",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "60",
                                value: "{now.phone}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().phone = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-country", "Two-letter country code" }
                            input {
                                id: "lrn-worker-country",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "2",
                                value: "{now.country_code}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().country_code = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-branch", "Actual Branch" }
                            select {
                                id: "lrn-worker-branch",
                                class: "lrn-input",
                                value: "{now.branch_id}",
                                disabled: saving || locked,
                                onchange: move |event| {
                                    let value = event.value();
                                    let mut guard = form.write();
                                    guard.branch_id = value;
                                    guard.department_id = String::new();
                                },
                                option { value: "", "Choose actual reference" }
                                for branch in view.branches.clone() {
                                    option { key: "{branch.id}", value: "{branch.id}", "{branch.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-department", "Department" }
                            select {
                                id: "lrn-worker-department",
                                class: "lrn-input",
                                value: "{now.department_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().department_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for department in departments.clone() {
                                    option { key: "{department.id}", value: "{department.id}", "{department.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-job", "Job title" }
                            input {
                                id: "lrn-worker-job",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "160",
                                value: "{now.job_title}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().job_title = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-terms", "Employment terms" }
                            select {
                                id: "lrn-worker-terms",
                                class: "lrn-input",
                                value: "{now.employment_type}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().employment_type = event.value(),
                                option { value: "", "Choose actual terms" }
                                option { value: "salaried", "Salaried" }
                                option { value: "daily", "Daily" }
                                option { value: "hourly", "Hourly" }
                                option { value: "shift", "Shift" }
                                option { value: "contractor", "Contractor" }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-start", "Start date" }
                            input {
                                id: "lrn-worker-start",
                                class: "lrn-input",
                                r#type: "date",
                                value: "{now.start_date}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().start_date = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-currency", "Currency" }
                            select {
                                id: "lrn-worker-currency",
                                class: "lrn-input",
                                value: "{now.currency}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().currency = event.value(),
                                option { value: "", "Choose actual currency" }
                                for code in ["USD", "EUR", "GBP", "THB", "SGD", "CAD"] {
                                    option { key: "{code}", value: "{code}", "{code}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-level", "Staff level" }
                            select {
                                id: "lrn-worker-level",
                                class: "lrn-input",
                                value: "{now.level_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().level_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for level in view.levels.clone() {
                                    option { key: "{level.id}", value: "{level.id}", "{level.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-manager", "Manager" }
                            select {
                                id: "lrn-worker-manager",
                                class: "lrn-input",
                                value: "{now.manager_person_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().manager_person_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for manager in view.managers.clone() {
                                    option { key: "{manager.id}", value: "{manager.id}", "{manager.name}" }
                                }
                            }
                        }
                    }
                    if view.branches.is_empty() {
                        p { class: "lrn-muted", "Ask an organization administrator to prepare an actual Branch first." }
                    }
                }
                if mode == WorkerMode::Link {
                    p {
                        class: "lrn-muted",
                        "Link only this displayed original profile to the selected account. Its existing profile and engagement are preserved. · {person_name} · {account_email}"
                    }
                }
                if mode == WorkerMode::Placement {
                    div { class: "lrn-form",
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-position", "Eligible position" }
                            select {
                                id: "lrn-worker-position",
                                class: "lrn-input",
                                value: "{now.position_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().position_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for position in view.positions.clone() {
                                    option { key: "{position.id}", value: "{position.id}", "{position.title}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-pmanager", "Manager" }
                            select {
                                id: "lrn-worker-pmanager",
                                class: "lrn-input",
                                value: "{now.manager_person_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().manager_person_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for manager in view.managers.clone() {
                                    option { key: "{manager.id}", value: "{manager.id}", "{manager.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-effective", "Effective time (epoch milliseconds)" }
                            input {
                                id: "lrn-worker-effective",
                                class: "lrn-input",
                                r#type: "text",
                                placeholder: "1735689600000",
                                value: "{now.effective_at}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().effective_at = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-timezone", "IANA timezone" }
                            input {
                                id: "lrn-worker-timezone",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "80",
                                value: "{now.timezone}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().timezone = event.value(),
                            }
                        }
                    }
                    p {
                        class: "lrn-muted",
                        "This placement does not approve access or change compensation and leave."
                    }
                    div { class: "lrn-actions",
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            disabled: saving || locked || preview_loading || source_changed || !can_preview_worker(view),
                            onclick: move |_| h.preview.call(()),
                            if preview_loading { "Previewing…" } else { "Preview placement and effective time" }
                        }
                    }
                    if let Some(state) = preview_state {
                        if state.preview.ready {
                            p { class: "lrn-muted", role: "status", "The reviewed placement is ready to submit." }
                        }
                        if !state.preview.ready {
                            for blocker in state.preview.blockers.clone() {
                                p { class: "lrn-muted", role: "status", "{blocker}" }
                            }
                            if state.preview.blockers.is_empty() {
                                p { class: "lrn-muted", role: "status", "The reviewed placement is not ready yet." }
                            }
                        }
                    }
                    if let Some(error) = preview_error {
                        {fail_block(error, h.retry_preview)}
                    }
                }
                if mode == WorkerMode::Cancel {
                    p {
                        class: "lrn-muted",
                        "Cancel only this displayed placement before it becomes effective. · {placement_id}"
                    }
                }
                if mode != WorkerMode::Cancel {
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-worker-reason", "Reviewed reason" }
                        textarea {
                            id: "lrn-worker-reason",
                            class: "lrn-input",
                            minlength: "3",
                            maxlength: "1000",
                            value: "{now.reason}",
                            disabled: saving || locked,
                            oninput: move |event| form.write().reason = event.value(),
                        }
                    }
                }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: saving || locked || !ready,
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else { "{submit_label}" }
                    }
                    button {
                        class: "lrn-btn lrn-btn-ghost",
                        disabled: saving || locked,
                        onclick: move |_| h.discard.call(()),
                        "Discard draft"
                    }
                }
            }
            if let Some(error) = error {
                if locked {
                    {fail_block(error, h.retry)}
                }
                if !locked {
                    {fail_plain(error)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LearnerSettings(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    person_id: Option<String>,
) -> Element {
    let mut scope_sig =
        use_signal(|| learn_scope(&port, &holding_slug, person_id.as_deref().unwrap_or_default()));
    let scope_now = learn_scope(&port, &holding_slug, person_id.as_deref().unwrap_or_default());
    let initial_person = person_id.clone();
    let seed_person = initial_person.clone();
    let mut selection = use_signal(move || WorkerSelection {
        account_id: None,
        person_id: seed_person.clone(),
    });
    let first = port.clone();
    let view_read = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = selection.read().clone();
            p.get_worker_startup(&current).await
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut account_query = use_signal(String::new);
    let mut account_plan = use_signal(|| None::<String>);
    let second = port.clone();
    let accounts_read = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = account_plan.read().clone();
            match current {
                Some(query) => p.list_worker_accounts(&query).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut people_query = use_signal(String::new);
    let mut people_plan = use_signal(|| None::<String>);
    let third = port.clone();
    let people_read = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = people_plan.read().clone();
            match current {
                Some(query) => p.list_worker_people(&query).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut account_pick = use_signal(String::new);
    let mut person_pick = use_signal(String::new);
    let mut mode = use_signal(|| None::<WorkerMode>);
    let mut seed_view = use_signal(|| None::<WorkerView>);
    let mut form = use_signal(WorkerForm::default);
    let mut review_hint = use_signal(|| None::<String>);
    let mut prepare_draft = use_signal(|| None::<WorkerPrepareDraft>);
    let mut submit_draft = use_signal(|| None::<WorkerSubmitDraft>);
    let mut cancel_draft = use_signal(|| None::<WorkerCancelDraft>);
    let mut preview_plan = use_signal(|| None::<(String, WorkerSource, WorkerPlacementRequest)>);
    let mut form_baseline = use_signal(WorkerForm::default);
    let guard_ctx = try_consume_context::<LearnGuard>();
    let fourth = port.clone();
    let prepare_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = prepare_draft.read().clone();
            match current {
                Some(want) => p.prepare_worker(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let preview_read = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = preview_plan.read().clone();
            match current {
                Some((person, _, request)) => {
                    p.preview_worker_placement(&person, &request).await.map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let sixth = port.clone();
    let submit_write = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = submit_draft.read().clone();
            match current {
                Some(want) => {
                    p.submit_worker_placement(
                        &want.person_id,
                        &want.request,
                        &want.token,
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
    let seventh = port.clone();
    let cancel_write = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = cancel_draft.read().clone();
            match current {
                Some(want) => {
                    p.cancel_worker_placement(
                        &want.person_id,
                        &want.case_id,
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
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        selection.set(WorkerSelection {
            account_id: None,
            person_id: initial_person.clone(),
        });
        account_plan.set(None);
        people_plan.set(None);
        account_pick.set(String::new());
        person_pick.set(String::new());
        mode.set(None);
        seed_view.set(None);
        prepare_draft.set(None);
        submit_draft.set(None);
        cancel_draft.set(None);
        preview_plan.set(None);
    }
    let got_view = view_read.read();
    let resource_view = match scoped_view((*got_view).as_ref(), &scope_now) {
        View::Ready(value) => Some(value.clone()),
        _ => None,
    };
    let view_error = match scoped_view((*got_view).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got_view).is_none();
    let outcome_view =
        |read: Option<&(String, Result<Option<WorkerOutcome>, LearnError>)>| {
            match scoped_view(read, &scope_now) {
                View::Ready(Some(outcome)) => Some(outcome.view.clone()),
                _ => None,
            }
        };
    let got_prepare = prepare_write.read();
    let got_submit = submit_write.read();
    let got_cancel = cancel_write.read();
    let shown_view = outcome_view((*got_cancel).as_ref())
        .or_else(|| outcome_view((*got_submit).as_ref()))
        .or_else(|| outcome_view((*got_prepare).as_ref()))
        .or(resource_view.clone());
    let prepare_saved = match scoped_view((*got_prepare).as_ref(), &scope_now) {
        View::Ready(Some(outcome)) => Some(outcome.clone()),
        _ => None,
    };
    let submit_saved = match scoped_view((*got_submit).as_ref(), &scope_now) {
        View::Ready(Some(outcome)) => Some(outcome.clone()),
        _ => None,
    };
    let cancel_saved = match scoped_view((*got_cancel).as_ref(), &scope_now) {
        View::Ready(Some(outcome)) => Some(outcome.clone()),
        _ => None,
    };
    let prepare_error = match scoped_view((*got_prepare).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let submit_error = match scoped_view((*got_submit).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cancel_error = match scoped_view((*got_cancel).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let prepare_saving = prepare_draft.read().is_some() && prepare_write.pending();
    let submit_saving = submit_draft.read().is_some() && submit_write.pending();
    let cancel_saving = cancel_draft.read().is_some() && cancel_write.pending();
    let got_accounts = accounts_read.read();
    let accounts_page = match scoped_view((*got_accounts).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let accounts_error = match scoped_view((*got_accounts).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let accounts_loading = account_plan.read().is_some() && accounts_read.pending();
    let got_people = people_read.read();
    let people_page = match scoped_view((*got_people).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let people_error = match scoped_view((*got_people).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let people_loading = people_plan.read().is_some() && people_read.pending();
    let shown_accounts: Vec<WorkerAccount> = match (&shown_view, &accounts_page) {
        (Some(value), Some(page)) if same_company(value, &page.company_id) => {
            page.accounts.clone()
        }
        _ => Vec::new(),
    };
    let shown_people: Vec<WorkerPersonOption> = match (&shown_view, &people_page) {
        (Some(value), Some(page)) if same_company(value, &page.company_id) => {
            page.people.clone()
        }
        _ => Vec::new(),
    };
    let seed_now = seed_view.read().clone();
    let source_changed = seed_now.as_ref().is_some_and(|seed| {
        !shown_view
            .as_ref()
            .is_some_and(|current| worker_source_of(seed) == worker_source_of(current))
    });
    let plan_view = seed_now.clone().or_else(|| shown_view.clone());
    let current_mode = mode.read().clone();
    let form_now = form.read().clone();
    let got_preview = preview_read.read();
    let preview_value = match scoped_view((*got_preview).as_ref(), &scope_now) {
        View::Ready(Some(value)) => Some(value.clone()),
        _ => None,
    };
    let preview_error = match scoped_view((*got_preview).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let preview_loading = preview_plan.read().is_some() && preview_read.pending();
    let preview_plan_now = preview_plan.read().clone();
    let shown_preview = match (&seed_now, &preview_plan_now, &preview_value) {
        (Some(seed), Some((_, source, request)), Some(preview)) => {
            worker_preview_state(seed, &form_now, preview)
                .filter(|state| &state.source == source && &state.request == request)
        }
        _ => None,
    };
    let busy = waiting
        || accounts_loading
        || people_loading
        || prepare_saving
        || submit_saving
        || cancel_saving
        || preview_loading
        || current_mode.is_some();
    let retry_view = Callback::new(move |_: ()| {
        let mut r = view_read;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_read;
        r.restart();
    });
    let retry_people = Callback::new(move |_: ()| {
        let mut r = people_read;
        r.restart();
    });
    let search_handlers = WorkerSearchHandlers {
        account_query: Callback::new(move |value: String| account_query.set(value)),
        people_query: Callback::new(move |value: String| people_query.set(value)),
        account_pick: Callback::new(move |value: String| {
            account_pick.set(value);
            person_pick.set(String::new());
        }),
        person_pick: Callback::new(move |value: String| person_pick.set(value)),
        search_accounts: {
            let query_now = account_query.read().clone();
            Callback::new(move |_: ()| {
                account_plan.set(Some(query_now.clone()));
                let mut r = accounts_read;
                r.restart();
            })
        },
        search_people: {
            let query_now = people_query.read().clone();
            Callback::new(move |_: ()| {
                people_plan.set(Some(query_now.clone()));
                let mut r = people_read;
                r.restart();
            })
        },
        review: {
            let view_for_review = shown_view.clone();
            let accounts_for_review = shown_accounts.clone();
            let people_for_review = shown_people.clone();
            let account_for_review = account_pick.read().clone();
            let person_for_review = person_pick.read().clone();
            Callback::new(move |_: ()| {
                let Some(value) = view_for_review.clone() else {
                    return;
                };
                let eff_account = if account_for_review.trim().is_empty() {
                    value
                        .account
                        .as_ref()
                        .map(|item| item.id.clone())
                        .unwrap_or_default()
                } else {
                    account_for_review.trim().to_owned()
                };
                let eff_person = if !person_for_review.trim().is_empty() {
                    person_for_review.trim().to_owned()
                } else if account_for_review.trim().is_empty() {
                    value
                        .person
                        .as_ref()
                        .map(|item| item.id.clone())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let Some(next) = review_selection(
                    Some(&value),
                    &accounts_for_review,
                    &people_for_review,
                    &eff_account,
                    &eff_person,
                ) else {
                    review_hint.set(Some(
                        "Choose an eligible account from the authorized results.".to_owned(),
                    ));
                    return;
                };
                review_hint.set(None);
                selection.set(next);
                account_pick.set(String::new());
                person_pick.set(String::new());
                seed_view.set(None);
                mode.set(None);
                prepare_draft.set(None);
                submit_draft.set(None);
                cancel_draft.set(None);
                preview_plan.set(None);
                let mut v = view_read;
                v.restart();
                let mut pw = prepare_write;
                pw.restart();
                let mut sw = submit_write;
                sw.restart();
                let mut cw = cancel_write;
                cw.restart();
                let mut pr = preview_read;
                pr.restart();
            })
        },
    };
    let refresh_status = {
        let view_for_refresh = shown_view.clone();
        Callback::new(move |_: ()| {
            if let Some(value) = view_for_refresh.clone() {
                selection.set(WorkerSelection {
                    account_id: value.account.as_ref().map(|item| item.id.clone()),
                    person_id: value.person.as_ref().map(|item| item.id.clone()),
                });
            }
            seed_view.set(None);
            mode.set(None);
            form.set(WorkerForm::default());
            prepare_draft.set(None);
            submit_draft.set(None);
            cancel_draft.set(None);
            preview_plan.set(None);
            let mut v = view_read;
            v.restart();
            let mut pw = prepare_write;
            pw.restart();
            let mut sw = submit_write;
            sw.restart();
            let mut cw = cancel_write;
            cw.restart();
            let mut pr = preview_read;
            pr.restart();
        })
    };
    let start_mode = {
        let view_for_start = shown_view.clone();
        let account_for_start = account_pick.read().clone();
        let person_for_start = person_pick.read().clone();
        Callback::new(move |next: WorkerMode| {
            let Some(value) = view_for_start.clone() else {
                return;
            };
            if worker_selection_changed(&value, &account_for_start, &person_for_start) {
                review_hint.set(Some(
                    "Review the selected Account and Person before starting this request."
                        .to_owned(),
                ));
                return;
            }
            review_hint.set(None);
            seed_view.set(Some(value));
            mode.set(Some(next));
            let seeded_form = WorkerForm {
                timezone: if next == WorkerMode::Placement {
                    "Asia/Bangkok".to_owned()
                } else {
                    String::new()
                },
                ..WorkerForm::default()
            };
            form_baseline.set(seeded_form.clone());
            form.set(seeded_form);
            prepare_draft.set(None);
            submit_draft.set(None);
            cancel_draft.set(None);
            preview_plan.set(None);
            let mut pw = prepare_write;
            pw.restart();
            let mut sw = submit_write;
            sw.restart();
            let mut cw = cancel_write;
            cw.restart();
            let mut pr = preview_read;
            pr.restart();
        })
    };
    let discard_mode = Callback::new(move |_: ()| {
        mode.set(None);
        seed_view.set(None);
        form.set(WorkerForm::default());
        prepare_draft.set(None);
        submit_draft.set(None);
        cancel_draft.set(None);
        preview_plan.set(None);
        let mut pw = prepare_write;
        pw.restart();
        let mut sw = submit_write;
        sw.restart();
        let mut cw = cancel_write;
        cw.restart();
        let mut pr = preview_read;
        pr.restart();
    });
    let retry_ok = match current_mode {
        Some(WorkerMode::Create) | Some(WorkerMode::Link) => worker_prepare_resumable(
            &prepare_draft.read().clone(),
            prepare_error.as_ref(),
            shown_view.as_ref(),
            current_mode.unwrap(),
        ),
        Some(WorkerMode::Placement) => worker_submit_resumable(
            &submit_draft.read().clone(),
            submit_error.as_ref(),
            shown_view.as_ref(),
            shown_preview.as_ref(),
        ),
        Some(WorkerMode::Cancel) => worker_cancel_resumable(
            &cancel_draft.read().clone(),
            cancel_error.as_ref(),
            shown_view.as_ref(),
        ),
        None => false,
    };
    let mode_handlers = WorkerModeHandlers {
        submit: {
            let view_for_submit = shown_view.clone();
            let form_for_submit = form_now.clone();
            let preview_for_submit = shown_preview.clone();
            let mode_for_submit = current_mode;
            let changed_for_submit = source_changed;
            let prepare_error = prepare_error.clone();
            let submit_error = submit_error.clone();
            let cancel_error = cancel_error.clone();
            Callback::new(move |_: ()| {
                if changed_for_submit {
                    return;
                }
                let Some(value) = view_for_submit.clone() else {
                    return;
                };
                let Some(active) = mode_for_submit else {
                    return;
                };
                match active {
                    WorkerMode::Create | WorkerMode::Link => {
                        let error_now = prepare_error.clone();
                        if worker_prepare_resumable(&prepare_draft.read().clone(), error_now.as_ref(), view_for_submit.as_ref(), active) {
                            let mut r = prepare_write;
                            r.restart();
                            return;
                        }
                        if replay_held(&prepare_draft.read().clone(), error_now.as_ref()) {
                            return;
                        }
                        let Some(planned) = plan_prepare(
                            &prepare_draft.read().clone(),
                            &value,
                            &form_for_submit,
                            active,
                        ) else {
                            return;
                        };
                        prepare_draft.set(Some(planned));
                        let mut r = prepare_write;
                        r.restart();
                    }
                    WorkerMode::Placement => {
                        let error_now = submit_error.clone();
                        if worker_submit_resumable(&submit_draft.read().clone(), error_now.as_ref(), view_for_submit.as_ref(), preview_for_submit.as_ref()) {
                            let mut r = submit_write;
                            r.restart();
                            return;
                        }
                        if replay_held(&submit_draft.read().clone(), error_now.as_ref()) {
                            return;
                        }
                        let Some(planned) = plan_submit(
                            &submit_draft.read().clone(),
                            &value,
                            &form_for_submit,
                            preview_for_submit.as_ref(),
                        ) else {
                            return;
                        };
                        submit_draft.set(Some(planned));
                        let mut r = submit_write;
                        r.restart();
                    }
                    WorkerMode::Cancel => {
                        let error_now = cancel_error.clone();
                        if worker_cancel_resumable(&cancel_draft.read().clone(), error_now.as_ref(), view_for_submit.as_ref()) {
                            let mut r = cancel_write;
                            r.restart();
                            return;
                        }
                        if replay_held(&cancel_draft.read().clone(), error_now.as_ref()) {
                            return;
                        }
                        let Some(planned) =
                            plan_cancel(&cancel_draft.read().clone(), &value)
                        else {
                            return;
                        };
                        cancel_draft.set(Some(planned));
                        let mut r = cancel_write;
                        r.restart();
                    }
                }
            })
        },
        preview: {
            let view_for_preview = plan_view.clone();
            let form_for_preview = form_now.clone();
            Callback::new(move |_: ()| {
                let Some(value) = view_for_preview.clone() else {
                    return;
                };
                let Some(person) = value.person.clone() else {
                    return;
                };
                let Some(request) =
                    worker_placement_request(&value, &form_for_preview, false)
                else {
                    return;
                };
                preview_plan.set(Some((
                    person.id.clone(),
                    worker_source_of(&value),
                    request,
                )));
                let mut r = preview_read;
                r.restart();
            })
        },
        discard: discard_mode,
        refresh: refresh_status,
        retry_preview: Callback::new(move |_: ()| {
            let mut r = preview_read;
            r.restart();
        }),
        retry: {
            let active_for_retry = current_mode;
            Callback::new(move |_: ()| {
                if active_for_retry.is_some() && !retry_ok {
                    review_hint.set(Some(
                        "Return to the original Company, Account and worker role to retry."
                            .to_owned(),
                    ));
                    return;
                }
                match active_for_retry {
                    Some(WorkerMode::Create) | Some(WorkerMode::Link) => {
                        let mut r = prepare_write;
                        r.restart();
                    }
                    Some(WorkerMode::Placement) => {
                        let mut r = submit_write;
                        r.restart();
                    }
                    Some(WorkerMode::Cancel) => {
                        let mut r = cancel_write;
                        r.restart();
                    }
                    None => {
                        let mut r = preview_read;
                        r.restart();
                    }
                }
            })
        },
    };
    let hint_now = review_hint.read().clone();
    let account_pick_now = account_pick.read().clone();
    let person_pick_now = person_pick.read().clone();
    let account_query_now = account_query.read().clone();
    let people_query_now = people_query.read().clone();
    let selection_dirty = shown_view.as_ref().is_some_and(|value| {
        worker_selection_changed(value, &account_pick_now, &person_pick_now)
    });
    let (mode_saving, mode_locked, mode_saved, mode_error) = match current_mode {
        Some(WorkerMode::Create) | Some(WorkerMode::Link) => (
            prepare_saving,
            worker_prepare_resumable(&prepare_draft.read().clone(), prepare_error.as_ref(), shown_view.as_ref(), current_mode.unwrap()),
            prepare_saved.as_ref(),
            prepare_error.as_ref(),
        ),
        Some(WorkerMode::Placement) => (
            submit_saving,
            worker_submit_resumable(&submit_draft.read().clone(), submit_error.as_ref(), shown_view.as_ref(), shown_preview.as_ref()),
            submit_saved.as_ref(),
            submit_error.as_ref(),
        ),
        Some(WorkerMode::Cancel) => (
            cancel_saving,
            worker_cancel_resumable(&cancel_draft.read().clone(), cancel_error.as_ref(), shown_view.as_ref()),
            cancel_saved.as_ref(),
            cancel_error.as_ref(),
        ),
        None => (false, false, None, None),
    };
    if mode_saved.is_some() && *form_baseline.peek() != form_now {
        form_baseline.set(form_now.clone());
    }
    let learner_dirty = learn_learner_dirty(
        &form_now,
        &*form_baseline.peek(),
        current_mode.is_some(),
        mode_locked,
        selection_dirty,
    );
    learn_sync_guard(&guard_ctx, learner_dirty);
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Prepare a Learning learner", &holding_slug)}
            section { class: "lrn-card", aria_label: "Learner preparation",
                h2 { class: "lrn-h2", "Learner preparation" }
                p {
                    class: "lrn-muted",
                    "Use an existing Company account and a real employee profile. Placement is HR-only; it grants no system access, compensation, pay group or leave entitlement."
                }
                if waiting {
                    p { class: "lrn-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    {fail_block(error, retry_view)}
                }
                if let Some(value) = &shown_view {
                    {worker_view_block(value)}
                    if value.available {
                        {worker_search_block(
                            value,
                            &shown_accounts,
                            &shown_people,
                            &account_query_now,
                            &people_query_now,
                            &account_pick_now,
                            &person_pick_now,
                            busy,
                            search_handlers,
                        )}
                        if let Some(error) = &accounts_error {
                            {fail_block(error, retry_accounts)}
                        }
                        if let Some(error) = &people_error {
                            {fail_block(error, retry_people)}
                        }
                        if let Some(hint) = &hint_now {
                            p { class: "lrn-muted", role: "status", "{hint}" }
                        }
                        div { class: "lrn-actions",
                            for entry in worker_modes_for(value) {
                                button {
                                    key: "{entry.label()}",
                                    class: "lrn-btn",
                                    disabled: busy || selection_dirty,
                                    onclick: {
                                        let start = start_mode.clone();
                                        move |_| start.call(entry)
                                    },
                                    "{entry.label()}"
                                }
                            }
                            button {
                                class: "lrn-btn lrn-btn-ghost",
                                disabled: busy || current_mode.is_some(),
                                onclick: move |_| refresh_status.call(()),
                                "Refresh worker status"
                            }
                        }
                    }
                    if let (Some(active), Some(seed)) = (current_mode, &plan_view) {
                        {worker_mode_block(
                            active,
                            seed,
                            form,
                            source_changed,
                            mode_saving,
                            mode_locked,
                            mode_saved,
                            mode_error,
                            preview_loading,
                            shown_preview.as_ref(),
                            preview_error.as_ref(),
                            mode_handlers,
                        )}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LearnerRecord(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    person_id: String,
) -> Element {
    LearnerSettings(port, holding_slug, Some(person_id))
}

#[allow(non_snake_case)]
pub fn LearnerRecordPane(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    person_id: String,
) -> Element {
    LearnerRecord(port, holding_slug, person_id)
}

#[allow(non_snake_case)]
pub fn LearnerRecordPaneSection(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    person_id: String,
    section: Option<String>,
) -> Element {
    let mut identity = use_signal(|| person_id.clone());
    let identity_now = identity.read().clone();
    if identity_now != person_id {
        identity.set(person_id.clone());
    }
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                {head("Learner", &holding_slug)}
                section { class: "lrn-card", aria_label: "Learner record",
                    {not_found("Learner not found")}
                }
            }
        }
    } else if identity_now == person_id {
        rsx! {
            div {
                {LearnerRecordPane(port, holding_slug, person_id)}
            }
        }
    } else {
        rsx! {
            section {
                {LearnerRecordPane(port, holding_slug, person_id)}
            }
        }
    }
}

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
    Fail(&'a LearnError),
    Redirect(String),
    Ready(&'a WorkRoleChoices),
}

pub fn work_role_access_label(purpose: &str, source_record: bool, th: bool) -> Option<&'static str> {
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

pub fn work_role_launch_path(company_id: &str, target: &str) -> String {
    format!(
        "/launch?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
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
    result: Option<&'a Result<WorkRoleChoices, LearnError>>,
) -> WorkRoleView<'a> {
    if !valid_input {
        return WorkRoleView::Denied;
    }
    match result {
        None => WorkRoleView::Wait,
        Some(Err(LearnError::Unauthorized)) => WorkRoleView::SignIn,
        Some(Err(LearnError::NotFound | LearnError::PackageRequired)) => WorkRoleView::Empty,
        Some(Err(error)) => WorkRoleView::Fail(error),
        Some(Ok(choices)) => {
            let live = choices
                .target
                .as_deref()
                .is_some_and(|value| !value.is_empty());
            if live && !notice_access_changed {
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
    product_label: String,
    th: bool,
    choices: Option<Result<WorkRoleChoices, LearnError>>,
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
        "Your access or selected role changed. Review the current choices and choose again."
    };
    let none_text = if th {
        "ไม่มีบทบาทและแพ็กเกจที่พร้อมใช้สำหรับหน้านี้ โปรดกลับไปเลือกพื้นที่ทำงาน"
    } else {
        "No current role and package can open this page. Return to Apps to choose a workspace."
    };
    let submit_text = if th { "ใช้บทบาทนี้" } else { "Use this role" };
    let launch_action = work_role_launch_action(holding_routing, &audience);
    let (state_text, redirect_now, choices_now) = match view {
        WorkRoleView::Denied => (Some(error_line(&LearnError::NotFound)), None, None),
        WorkRoleView::Wait => (Some("Loading…".to_owned()), None, None),
        WorkRoleView::SignIn => (Some(SIGN_IN_TEXT.to_owned()), None, None),
        WorkRoleView::Empty => (Some(none_text.to_owned()), None, None),
        WorkRoleView::Fail(error) => (Some(error_line(error)), None, None),
        WorkRoleView::Redirect(path) => (None, Some(path), None),
        WorkRoleView::Ready(choices) => (None, None, Some(choices.clone())),
    };
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head(heading, &audience)}
            if let Some(text) = &state_text {
                p { class: "lrn-muted", role: "alert", "{text}" }
            }
            if let Some(choices_now) = &choices_now {
                p { class: "lrn-muted", "{choices_now.company_name} · {product_label}" }
                p { class: "lrn-muted", "{instruction}" }
                if notice_access_changed {
                    p { class: "lrn-notice-title", role: "alert", "{changed_text}" }
                }
                for option in &choices_now.options {
                    form {
                        key: "{option.assignment_id}",
                        method: "post",
                        action: "{launch_action}",
                        strong { "{option.label}" }
                        if let Some(detail) = work_role_access_label(&option.purchase_purpose, option.source_record, th) {
                            span { class: "lrn-muted", " {detail}" }
                        }
                        input { type: "hidden", name: "companyId", value: "{company_id}" }
                        input { type: "hidden", name: "next", value: "{target}" }
                        input { type: "hidden", name: "assignmentId", value: "{option.assignment_id}" }
                        input { type: "hidden", name: "assignmentVersion", value: "{option.assignment_version}" }
                        input { type: "hidden", name: "revision", value: "{choices_now.revision}" }
                        div {
                            button { class: "lrn-btn", type: "submit", "{submit_text}" }
                        }
                    }
                }
            }
            if let Some(path) = &redirect_now {
                a { class: "lrn-btn", href: "{path}", "Continue" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{
        CAP_ASSIGNMENTS, CAP_CERTIFICATES, CAP_COURSES, CAP_LEARNER_REF, CAP_RESULTS,
        Certificate, Handoff, PurchaseControl, PurchaseControls, WorkerEngagement, WorkerNamed,
        WorkerPersonRef, WorkerPlacement,
    };

    fn ctl(new_work: bool, settle_existing: bool) -> PurchaseControl {
        PurchaseControl {
            new_work,
            settle_existing,
            history: true,
            revision: "rev-1".to_owned(),
        }
    }

    fn granted() -> PurchaseControls {
        [
            (CAP_COURSES, ctl(true, true)),
            (CAP_ASSIGNMENTS, ctl(true, true)),
            (CAP_RESULTS, ctl(true, true)),
            (CAP_CERTIFICATES, ctl(true, true)),
            (CAP_LEARNER_REF, ctl(true, true)),
        ]
        .into_iter()
        .map(|(cap, control)| (cap.to_owned(), control))
        .collect()
    }

    fn with_cap(cap: &str, control: PurchaseControl) -> PurchaseControls {
        let mut map = granted();
        map.insert(cap.to_owned(), control);
        map
    }

    fn without_cap(cap: &str) -> PurchaseControls {
        let mut map = granted();
        map.remove(cap);
        map
    }

    fn detail(state: &str, required_for: &str, own: bool, review: bool) -> AssignmentDetail {
        AssignmentDetail {
            assignment: Assignment {
                id: "a1".to_owned(),
                course_id: "c1".to_owned(),
                course_title: "Safety basics".to_owned(),
                learner_name: "Niran".to_owned(),
                due_date: "2026-01-15".to_owned(),
                state: state.to_owned(),
                score_bps: None,
            },
            attendance: String::new(),
            result_evidence: String::new(),
            completion_reason: String::new(),
            required_for: required_for.to_owned(),
            history: Vec::new(),
            handoff: None,
            certificate: None,
            benefit_code: None,
            version: 2,
            learner_id: if own { "p1".to_owned() } else { "p2".to_owned() },
            learner_eligible: true,
            can_write: true,
            can_review: review,
            can_read_documents: true,
            can_manage_documents: true,
            actor_id: "p1".to_owned(),
        }
    }

    fn course(state: &str) -> Course {
        Course {
            id: "c1".to_owned(),
            title: "Safety basics".to_owned(),
            description: "Work safely".to_owned(),
            provider: "Internal".to_owned(),
            duration_min: 60,
            required_for: String::new(),
            state: state.to_owned(),
            version: 2,
            created_by: "u2".to_owned(),
            can_read_documents: true,
            can_manage_documents: true,
        }
    }

    #[test]
    fn course_doc_target_follows_read_and_history_gates() {
        let shown = course("published");
        assert_eq!(
            course_doc_target(Some(&shown), None, true),
            Some(("c1".to_owned(), 2))
        );
        assert_eq!(course_doc_target(Some(&shown), None, false), None);
        assert_eq!(course_doc_target(None, None, true), None);
        let no_history = hist(CAP_COURSES, false);
        assert_eq!(
            course_doc_target(Some(&shown), Some(&no_history), true),
            None
        );
        let mut unreadable = shown.clone();
        unreadable.can_read_documents = false;
        assert_eq!(course_doc_target(Some(&unreadable), None, true), None);
    }

    #[test]
    fn scoped_view_hides_result_from_previous_scope() {
        let stale = ("scope-7".to_owned(), Ok(Some(course("published"))));
        assert!(matches!(scoped_view(Some(&stale), "scope-9"), View::Wait));
        let fresh = ("scope-9".to_owned(), Ok(Some(course("published"))));
        assert!(
            matches!(scoped_view(Some(&fresh), "scope-9"), View::Ready(Some(found)) if found.id == "c1")
        );
        let failed = ("scope-9".to_owned(), Err(LearnError::NotFound));
        assert!(matches!(
            scoped_view::<Option<Course>>(Some(&failed), "scope-9"),
            View::Fail(LearnError::NotFound)
        ));
        let stale_fail = ("scope-7".to_owned(), Err(LearnError::NotFound));
        assert!(matches!(
            scoped_view::<Option<Course>>(Some(&stale_fail), "scope-9"),
            View::Wait
        ));
        assert!(matches!(
            scoped_view::<Option<Course>>(None, "scope-9"),
            View::Wait
        ));
    }

    #[test]
    fn settle_scope_rejects_completion_from_previous_scope() {
        use std::future::Future;
        use std::task::{Context as TaskContext, Poll, Waker};
        fn poll_once<F: Future>(future: F) -> Poll<F::Output> {
            let mut future = Box::pin(future);
            let waker = Waker::noop();
            let mut cx = TaskContext::from_waker(&waker);
            future.as_mut().poll(&mut cx)
        }
        let fresh = settle_scope(
            || "scope-9".to_owned(),
            "scope-9".to_owned(),
            Ok::<Option<Course>, LearnError>(Some(course("published"))),
        );
        assert!(
            matches!(poll_once(fresh), Poll::Ready((tag, Ok(Some(found)))) if tag == "scope-9" && found.id == "c1")
        );
        let stale_data = settle_scope(
            || "scope-9".to_owned(),
            "scope-7".to_owned(),
            Ok::<Option<Course>, LearnError>(Some(course("published"))),
        );
        assert!(poll_once(stale_data).is_pending());
        let stale_error = settle_scope(
            || "scope-9".to_owned(),
            "scope-7".to_owned(),
            Err::<Option<Course>, LearnError>(LearnError::NotFound),
        );
        assert!(poll_once(stale_error).is_pending());
        let fresh_error = settle_scope(
            || "scope-9".to_owned(),
            "scope-9".to_owned(),
            Err::<Option<Course>, LearnError>(LearnError::NotFound),
        );
        assert!(matches!(
            poll_once(fresh_error),
            Poll::Ready((_, Err(LearnError::NotFound)))
        ));
    }

    #[test]
    fn port_scope_retains_binding_against_address_reuse() {
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let first: Arc<dyn LearnPort> = Arc::new(CountPort(Arc::clone(&count)));
        let alias = Arc::clone(&first);
        let stale = port_scope(&first);
        assert_eq!(stale, port_scope(&alias));
        drop(first);
        drop(alias);
        let second: Arc<dyn LearnPort> = Arc::new(CountPort(count));
        let fresh = port_scope(&second);
        assert_eq!(fresh, port_scope(&second));
        assert_ne!(stale, fresh);
        assert_eq!(
            learn_scope(&second, "acme", "c1"),
            learn_scope(&second, "acme", "c1")
        );
        assert_ne!(
            learn_scope(&second, "acme", "c1"),
            learn_scope(&second, "acme", "c2")
        );
        assert_ne!(
            learn_scope(&second, "acme", ""),
            learn_scope(&second, "northstar", "")
        );
    }

    fn access() -> WorkspaceAccess {
        WorkspaceAccess {
            can_write: true,
            can_review: true,
            actor_id: "u1".to_owned(),
            people: vec![Person {
                id: "p1".to_owned(),
                name: "Niran".to_owned(),
            }],
        }
    }

    #[test]
    fn purchased_actions_follow_assignment_and_result_settle() {
        let own = detail("assigned", "", true, false);
        assert_eq!(actions_for_purchased(&own, None), actions_for(&own));
        assert_eq!(
            actions_for_purchased(&own, Some(&granted())),
            vec![AssignmentAction::Start]
        );
        let denied = with_cap(CAP_ASSIGNMENTS, ctl(true, false));
        assert!(actions_for_purchased(&own, Some(&denied)).is_empty());
        let absent = without_cap(CAP_ASSIGNMENTS);
        assert!(actions_for_purchased(&own, Some(&absent)).is_empty());
    }

    #[test]
    fn purchased_complete_needs_results_and_certificates_when_required() {
        let required = detail("in_progress", "CERT-1", true, false);
        let no_results = with_cap(CAP_RESULTS, ctl(true, false));
        assert!(actions_for_purchased(&required, Some(&no_results)).is_empty());
        let no_certs = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(actions_for_purchased(&required, Some(&no_certs)).is_empty());
        assert_eq!(
            actions_for_purchased(&required, Some(&granted())),
            vec![AssignmentAction::Complete]
        );
        let optional = detail("in_progress", "", true, false);
        assert_eq!(
            actions_for_purchased(&optional, Some(&no_certs)),
            vec![AssignmentAction::Complete]
        );
    }

    #[test]
    fn purchased_waive_needs_result_settle_cancel_needs_assignment_settle() {
        let reviewer = detail("assigned", "", false, true);
        let no_results = with_cap(CAP_RESULTS, ctl(true, false));
        assert_eq!(
            actions_for_purchased(&reviewer, Some(&no_results)),
            vec![AssignmentAction::Cancel]
        );
        assert_eq!(
            actions_for_purchased(&reviewer, Some(&granted())),
            vec![AssignmentAction::Waive, AssignmentAction::Cancel]
        );
        let no_assignments = with_cap(CAP_ASSIGNMENTS, ctl(true, false));
        assert!(actions_for_purchased(&reviewer, Some(&no_assignments)).is_empty());
    }

    #[test]
    fn purchased_revoke_needs_certificate_settle() {
        let mut done = detail("completed", "", true, true);
        done.certificate = Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "ELIG-1".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: "2027-01-10".to_owned(),
            evidence_ref: "evidence-1".to_owned(),
            source_assignment_version: 2,
            revocation_id: String::new(),
        });
        assert!(can_revoke_purchased(&done, None));
        assert!(can_revoke_purchased(&done, Some(&granted())));
        let denied = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(!can_revoke_purchased(&done, Some(&denied)));
        assert!(plan_revoke_purchased(&None, &done, Some(&denied), "Certificate issued in error").is_none());
        assert!(plan_revoke_purchased(&None, &done, Some(&granted()), "Certificate issued in error").is_some());
    }

    #[test]
    fn purchased_benefit_needs_certificate_history_and_settle() {
        let mut owned = detail("completed", "", true, false);
        owned.benefit_code = Some("BC1".to_owned());
        assert!(can_check_eligibility_purchased(&owned, None));
        assert!(can_check_eligibility_purchased(&owned, Some(&granted())));
        let no_history = hist(CAP_CERTIFICATES, false);
        assert!(!can_check_eligibility_purchased(
            &owned,
            Some(&no_history)
        ));
        assert!(plan_eligibility_purchased(
            &None,
            &owned,
            Some(&no_history),
            "2026-02-01"
        )
        .is_none());
        assert!(plan_eligibility_purchased(
            &None,
            &owned,
            Some(&granted()),
            "2026-02-01"
        )
        .is_some());
        let facts = EligibilityFacts {
            person_id: "p1".to_owned(),
            eligibility_code: "BC1".to_owned(),
            effective_date: "2026-02-01".to_owned(),
            eligible: true,
            certificates: Vec::new(),
        };
        assert!(can_consume_purchased(
            &owned,
            None,
            Some(&facts),
            "2026-02-01",
            "e1"
        ));
        assert!(can_consume_purchased(
            &owned,
            Some(&granted()),
            Some(&facts),
            "2026-02-01",
            "e1"
        ));
        let denied = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(!can_consume_purchased(
            &owned,
            Some(&denied),
            Some(&facts),
            "2026-02-01",
            "e1"
        ));
        assert!(plan_consume_purchased(
            &None,
            &owned,
            Some(&denied),
            Some(&facts),
            "e1",
            "2026-02-01"
        )
        .is_none());
        assert!(plan_consume_purchased(
            &None,
            &owned,
            Some(&granted()),
            Some(&facts),
            "e1",
            "2026-02-01"
        )
        .is_some());
    }

    #[test]
    fn benefit_code_absent_cannot_check_or_consume_with_certificate() {
        let mut done = detail("completed", "", true, false);
        done.certificate = Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "BC1".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: String::new(),
            evidence_ref: "evidence-1".to_owned(),
            source_assignment_version: 2,
            revocation_id: String::new(),
        });
        assert_eq!(benefit_code_of(&done), None);
        assert!(!can_check_eligibility(&done));
        assert!(!can_check_eligibility_purchased(&done, None));
        assert!(plan_eligibility(&None, &done, "2026-02-01").is_none());
        let facts = EligibilityFacts {
            person_id: "p1".to_owned(),
            eligibility_code: "BC1".to_owned(),
            effective_date: "2026-02-01".to_owned(),
            eligible: true,
            certificates: Vec::new(),
        };
        assert!(!can_consume(&done, Some(&facts), "2026-02-01", "e1"));
        assert!(!can_consume_purchased(
            &done,
            None,
            Some(&facts),
            "2026-02-01",
            "e1"
        ));
        assert!(plan_consume(&None, &done, Some(&facts), "e1", "2026-02-01").is_none());
        assert!(plan_consume_purchased(
            &None,
            &done,
            None,
            Some(&facts),
            "e1",
            "2026-02-01"
        )
        .is_none());
    }

    #[test]
    fn benefit_continuation_href_needs_handoff_code_and_valid_slug() {
        let mut ready = detail("completed", "", true, false);
        ready.handoff = Some(Handoff {
            id: "h1".to_owned(),
            status: "ready".to_owned(),
            eligibility_code: "ELIG-7".to_owned(),
            source_assignment_version: 2,
        });
        ready.benefit_code = Some("BENEFIT-9".to_owned());
        assert_eq!(
            benefit_continuation_href("acme", &ready),
            Some("/holdings/acme/people-organization/benefits/enrollments".to_owned())
        );
        assert_eq!(
            benefit_continuation_href(" acme ", &ready),
            Some("/holdings/acme/people-organization/benefits/enrollments".to_owned())
        );
        let mut no_code = ready.clone();
        no_code.benefit_code = None;
        assert_eq!(benefit_continuation_href("acme", &no_code), None);
        let mut blank_code = ready.clone();
        blank_code.benefit_code = Some("  ".to_owned());
        assert_eq!(benefit_continuation_href("acme", &blank_code), None);
        let mut no_handoff = ready.clone();
        no_handoff.handoff = None;
        assert_eq!(benefit_continuation_href("acme", &no_handoff), None);
        for slug in ["", "Acme", "a/b", "a b", "..", "acme!"] {
            assert_eq!(benefit_continuation_href(slug, &ready), None);
        }
        assert_eq!(
            benefit_continuation_href(&"a".repeat(129), &ready),
            None
        );
    }

    #[test]
    fn purchased_enroll_needs_all_three_new_work_flags() {
        let published = course("published");
        let access = access();
        assert!(can_enroll_purchased(&published, &access, None));
        assert!(can_enroll_purchased(&published, &access, Some(&granted())));
        let no_assignments = with_cap(CAP_ASSIGNMENTS, ctl(false, true));
        assert!(!can_enroll_purchased(&published, &access, Some(&no_assignments)));
        let no_courses = with_cap(CAP_COURSES, ctl(false, true));
        assert!(!can_enroll_purchased(&published, &access, Some(&no_courses)));
        let no_ref = without_cap(CAP_LEARNER_REF);
        assert!(!can_enroll_purchased(&published, &access, Some(&no_ref)));
        assert!(plan_enroll_purchased(
            &None,
            &published,
            &access,
            Some(&no_ref),
            "p1",
            "2026-02-01",
            "Required safety training"
        )
        .is_none());
        assert!(plan_enroll_purchased(
            &None,
            &published,
            &access,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training"
        )
        .is_some());
    }

    #[test]
    fn assign_pick_selects_only_published_courses_and_plans_enroll() {
        let published = course("published");
        let items = vec![course("draft"), published.clone()];
        assert_eq!(published_courses(&items), vec![published.clone()]);
        assert_eq!(assign_course_of(&items, "c1"), Some(published.clone()));
        assert_eq!(assign_course_of(&items, " c1 "), Some(published.clone()));
        assert_eq!(assign_course_of(&items, ""), None);
        assert_eq!(assign_course_of(&items, "missing"), None);
        let mut retired = course("retired");
        retired.id = "c9".to_owned();
        assert_eq!(assign_course_of(&[retired], "c9"), None);
        let full_access = access();
        let picked = assign_course_of(&items, "c1").expect("published pick");
        let planned = plan_enroll_purchased(
            &None,
            &picked,
            &full_access,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .expect("reviewer assign plans");
        assert_eq!(planned.course_id, "c1");
        assert_eq!(planned.request.course_version, 2);
        let denied = without_cap(CAP_LEARNER_REF);
        assert!(plan_enroll_purchased(
            &None,
            &picked,
            &full_access,
            Some(&denied),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .is_none());
        let mut learner_only = access();
        learner_only.can_review = false;
        assert!(plan_enroll_purchased(
            &None,
            &picked,
            &learner_only,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .is_none());
    }

    #[test]
    fn purchased_course_gates_split_publish_from_settle() {
        let access = access();
        assert!(can_create_course_purchased(&access, None));
        let no_new = with_cap(CAP_COURSES, ctl(false, true));
        assert!(!can_create_course_purchased(&access, Some(&no_new)));
        assert!(plan_create_course_purchased(
            &None,
            &access,
            Some(&no_new),
            "New course",
            "A new course description",
            "Internal",
            "60",
            ""
        )
        .is_none());
        let draft = course("draft");
        assert_eq!(
            course_actions_for_purchased(&draft, &access, Some(&no_new)),
            vec![CourseAction::Reject]
        );
        assert_eq!(
            course_actions_for_purchased(&draft, &access, Some(&granted())),
            vec![CourseAction::Publish, CourseAction::Reject]
        );
        let published = course("published");
        let no_settle = with_cap(CAP_COURSES, ctl(true, false));
        assert!(course_actions_for_purchased(&published, &access, Some(&no_settle)).is_empty());
        assert_eq!(
            course_actions_for_purchased(&published, &access, Some(&granted())),
            vec![CourseAction::Retire]
        );
        assert!(plan_course_change_purchased(
            &None,
            &published,
            &access,
            Some(&no_settle),
            CourseAction::Retire,
            "Course superseded by a newer version"
        )
        .is_none());
    }

    #[test]
    fn purchased_plan_draft_rejects_package_denied_action() {
        let own = detail("assigned", "", true, false);
        let denied = with_cap(CAP_ASSIGNMENTS, ctl(true, false));
        assert!(plan_draft_purchased(
            &None,
            &own,
            Some(&denied),
            AssignmentAction::Start,
            "",
            "",
            "",
            "Started the safety course",
            "",
            "",
            ""
        )
        .is_none());
        assert!(plan_draft_purchased(
            &None,
            &own,
            Some(&granted()),
            AssignmentAction::Start,
            "",
            "",
            "",
            "Started the safety course",
            "",
            "",
            ""
        )
        .is_some());
        assert_eq!(
            effective_pick_purchased(&own, Some(&denied), AssignmentAction::Start),
            AssignmentAction::Start
        );
    }

    #[test]
    fn held_resume_requires_current_permission_version_and_facts() {
        let err = LearnError::Unavailable("down".to_owned());
        let in_progress = detail("in_progress", "", true, false);
        let held_change = plan_draft_purchased(
            &None,
            &in_progress,
            Some(&granted()),
            AssignmentAction::Complete,
            "attended",
            "90",
            "Evidence of completion",
            "Completed the course",
            "",
            "",
            "",
        )
        .expect("complete plans");
        assert!(change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            Some(&in_progress),
            Some(&granted())
        ));
        let mut revoked = in_progress.clone();
        revoked.can_write = false;
        assert!(!change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            Some(&revoked),
            Some(&granted())
        ));
        let no_results = with_cap(CAP_RESULTS, ctl(true, false));
        assert!(!change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            Some(&in_progress),
            Some(&no_results)
        ));
        let mut bumped = in_progress.clone();
        bumped.version = 3;
        assert!(!change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            Some(&bumped),
            Some(&granted())
        ));
        assert!(change_stale(
            &Some(held_change.clone()),
            Some(&err),
            Some(&bumped),
            Some(&granted())
        ));
        assert!(!change_stale(
            &Some(held_change.clone()),
            Some(&err),
            Some(&in_progress),
            Some(&granted())
        ));
        assert!(!change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            None,
            Some(&granted())
        ));
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!change_stale(
            &Some(held_change.clone()),
            Some(&conflict),
            Some(&bumped),
            Some(&granted())
        ));
        assert!(!change_resumable(
            &Some(held_change),
            Some(&conflict),
            Some(&in_progress),
            Some(&granted())
        ));
        let mut done = detail("completed", "", true, true);
        done.certificate = Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "ELIG-1".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: "2027-01-10".to_owned(),
            evidence_ref: "evidence-1".to_owned(),
            source_assignment_version: 2,
            revocation_id: String::new(),
        });
        let held_revoke = plan_revoke_purchased(
            &None,
            &done,
            Some(&granted()),
            "Certificate issued in error",
        )
        .expect("revoke plans");
        assert!(revoke_resumable(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&done),
            Some(&granted())
        ));
        let mut no_review = done.clone();
        no_review.can_review = false;
        assert!(!revoke_resumable(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&no_review),
            Some(&granted())
        ));
        let mut stale_version = done.clone();
        if let Some(cert) = stale_version.certificate.as_mut() {
            cert.source_assignment_version = 1;
        }
        assert!(can_revoke_purchased(&stale_version, Some(&granted())));
        assert!(!revoke_resumable(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&stale_version),
            Some(&granted())
        ));
        assert!(revoke_stale(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&stale_version),
            Some(&granted())
        ));
        assert!(!revoke_stale(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&done),
            Some(&granted())
        ));
        let no_certs = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(!revoke_resumable(
            &Some(held_revoke),
            Some(&err),
            Some(&done),
            Some(&no_certs)
        ));
        let mut owned = detail("completed", "", true, false);
        owned.benefit_code = Some("BC1".to_owned());
        let facts = EligibilityFacts {
            person_id: "p1".to_owned(),
            eligibility_code: "BC1".to_owned(),
            effective_date: "2026-02-01".to_owned(),
            eligible: true,
            certificates: Vec::new(),
        };
        let held_consume = plan_consume_purchased(
            &None,
            &owned,
            Some(&granted()),
            Some(&facts),
            "e1",
            "2026-02-01",
        )
        .expect("consume plans");
        assert!(consume_resumable(
            &Some(held_consume.clone()),
            Some(&err),
            Some(&owned),
            Some(&granted()),
            Some(&facts)
        ));
        let mut no_write = owned.clone();
        no_write.can_write = false;
        assert!(!consume_resumable(
            &Some(held_consume.clone()),
            Some(&err),
            Some(&no_write),
            Some(&granted()),
            Some(&facts)
        ));
        assert!(consume_stale(
            &Some(held_consume.clone()),
            Some(&err),
            Some(&no_write),
            Some(&granted()),
            Some(&facts)
        ));
        assert!(!consume_stale(
            &Some(held_consume.clone()),
            Some(&err),
            Some(&owned),
            Some(&granted()),
            Some(&facts)
        ));
        assert!(!consume_resumable(
            &Some(held_consume),
            Some(&err),
            Some(&owned),
            Some(&granted()),
            None
        ));
    }

    fn hist(cap: &str, history: bool) -> PurchaseControls {
        let mut map = granted();
        map.insert(
            cap.to_owned(),
            PurchaseControl {
                new_work: true,
                settle_existing: true,
                history,
                revision: "rev-1".to_owned(),
            },
        );
        map
    }

    #[test]
    fn purchased_metric_history_gates() {
        let completions = ExecutiveMetricKind::Completions;
        let overdue = ExecutiveMetricKind::OverdueRequired;
        assert!(metric_allowed(completions, None));
        assert!(metric_allowed(overdue, None));
        assert!(metric_allowed(completions, Some(&granted())));
        assert!(metric_allowed(overdue, Some(&granted())));
        let no_assignments = hist(CAP_ASSIGNMENTS, false);
        assert!(!metric_allowed(completions, Some(&no_assignments)));
        assert!(!metric_allowed(overdue, Some(&no_assignments)));
        let no_results = hist(CAP_RESULTS, false);
        assert!(!metric_allowed(completions, Some(&no_results)));
        assert!(metric_allowed(overdue, Some(&no_results)));
        let absent = without_cap(CAP_RESULTS);
        assert!(!metric_allowed(completions, Some(&absent)));
        assert!(metric_allowed(overdue, Some(&absent)));
        assert!(plan_metric_purchased(
            &None,
            Some(&no_results),
            completions,
            MetricBreakdown::Month,
            "2026-01-01",
            "2026-04-01"
        )
        .is_none());
        assert!(plan_metric_purchased(
            &None,
            Some(&no_results),
            overdue,
            MetricBreakdown::Default,
            "",
            ""
        )
        .is_some());
        assert!(plan_metric_purchased(
            &None,
            Some(&granted()),
            completions,
            MetricBreakdown::Month,
            "2026-04-01",
            "2026-01-01"
        )
        .is_none());
    }

    #[test]
    fn purchased_document_history_gates() {
        let course = course("published");
        assert!(can_read_course_documents_purchased(&course, None));
        assert!(can_read_course_documents_purchased(
            &course,
            Some(&granted())
        ));
        let no_courses = hist(CAP_COURSES, false);
        assert!(!can_read_course_documents_purchased(
            &course,
            Some(&no_courses)
        ));
        let absent = without_cap(CAP_COURSES);
        assert!(!can_read_course_documents_purchased(
            &course,
            Some(&absent)
        ));
        let done = detail("completed", "", true, false);
        assert!(can_read_certificate_documents_purchased(&done, None));
        assert!(can_read_certificate_documents_purchased(
            &done,
            Some(&granted())
        ));
        let no_certs = hist(CAP_CERTIFICATES, false);
        assert!(!can_read_certificate_documents_purchased(
            &done,
            Some(&no_certs)
        ));
        let mut not_own = detail("completed", "", false, false);
        not_own.can_read_documents = false;
        assert!(!can_read_certificate_documents_purchased(
            &not_own,
            Some(&granted())
        ));
        let mut no_course_read = course.clone();
        no_course_read.can_read_documents = false;
        assert!(!can_read_course_documents_purchased(
            &no_course_read,
            Some(&granted())
        ));
    }

    #[test]
    fn assignment_queue_query_of_trims_and_maps() {
        let plain = assignment_queue_query_of("  safety  ", None, None, true);
        assert_eq!(plain.search.as_deref(), Some("safety"));
        assert_eq!(plain.status, None);
        assert!(plain.personal);
        assert_eq!(plain.limit, ASSIGNMENT_QUEUE_DEFAULT_LIMIT);
        assert_eq!(plain.cursor, None);
        let empty = assignment_queue_query_of(
            "   ",
            Some("assigned".into()),
            Some(AssignmentQueueCursor {
                updated_at: 7,
                id: "a1".into(),
            }),
            false,
        );
        assert_eq!(empty.search, None);
        assert_eq!(empty.status.as_deref(), Some("assigned"));
        assert!(!empty.personal);
        assert_eq!(
            empty.cursor,
            Some(AssignmentQueueCursor {
                updated_at: 7,
                id: "a1".into(),
            })
        );
    }

    #[test]
    fn assignment_queue_merge_appends_page_and_refreshes_seen() {
        let item = |id: &str| Assignment {
            id: id.to_owned(),
            course_id: "c1".to_owned(),
            course_title: "Safety".to_owned(),
            learner_name: "Niran".to_owned(),
            due_date: "2026-01-15".to_owned(),
            state: "assigned".to_owned(),
            score_bps: None,
        };
        let mut done = item("a2");
        done.state = "completed".to_owned();
        done.score_bps = Some(9000);
        let merged = assignment_queue_merge(&[item("a1"), item("a2")], &[done, item("a3")]);
        assert_eq!(
            merged.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["a1", "a2", "a3"]
        );
        assert_eq!(merged[1].state, "completed");
        assert_eq!(merged[1].score_bps, Some(9000));
        assert_eq!(assignment_queue_merge(&[], &[item("a1")]).len(), 1);
        assert!(assignment_queue_merge(&[item("a1")], &[]).len() == 1);
    }

    #[test]
    fn progress_of_saturates_score_sum() {
        let item = |score_bps: i64| Assignment {
            id: "a1".to_owned(),
            course_id: "c1".to_owned(),
            course_title: "Safety basics".to_owned(),
            learner_name: "Niran".to_owned(),
            due_date: "2026-01-15".to_owned(),
            state: "completed".to_owned(),
            score_bps: Some(score_bps),
        };
        let progress = progress_of(&[item(i64::MAX), item(i64::MAX)]);
        assert_eq!(progress.avg_bps, Some(i64::MAX / 2));
        assert_eq!(progress.completed, 2);
    }

    #[test]
    fn purchases_state_fails_closed_until_ready() {
        let waiting: Option<Result<Option<PurchaseControls>, LearnError>> = None;
        assert_eq!(
            purchases_state(view(waiting.as_ref())),
            (Some(PurchaseControls::new()), false)
        );
        let failed = Some(Err(LearnError::Unauthorized));
        assert_eq!(
            purchases_state(view(failed.as_ref())),
            (Some(PurchaseControls::new()), false)
        );
        let absent = Some(Ok(None));
        assert_eq!(purchases_state(view(absent.as_ref())), (None, true));
        let ready = Some(Ok(Some(granted())));
        assert_eq!(
            purchases_state(view(ready.as_ref())),
            (Some(granted()), true)
        );
    }

    #[test]
    fn metric_breakdown_matrix_matches_server_kinds() {
        assert_eq!(
            metric_breakdowns_for(ExecutiveMetricKind::Completions),
            vec![
                MetricBreakdown::Default,
                MetricBreakdown::Month,
                MetricBreakdown::Branch,
                MetricBreakdown::Department,
            ]
        );
        assert_eq!(
            metric_breakdowns_for(ExecutiveMetricKind::OverdueRequired),
            vec![
                MetricBreakdown::Default,
                MetricBreakdown::Status,
                MetricBreakdown::Branch,
                MetricBreakdown::Department,
            ]
        );
        assert!(!metric_breakdowns_for(ExecutiveMetricKind::Completions)
            .contains(&MetricBreakdown::Status));
        assert!(!metric_breakdowns_for(ExecutiveMetricKind::OverdueRequired)
            .contains(&MetricBreakdown::Month));
    }

    #[test]
    fn effective_breakdown_keeps_valid_pick_and_clamps_stale_pick() {
        assert_eq!(
            effective_breakdown(ExecutiveMetricKind::Completions, MetricBreakdown::Branch),
            MetricBreakdown::Branch
        );
        assert_eq!(
            effective_breakdown(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Status),
            MetricBreakdown::Status
        );
        assert_eq!(
            effective_breakdown(ExecutiveMetricKind::Completions, MetricBreakdown::Status),
            MetricBreakdown::Default
        );
        assert_eq!(
            effective_breakdown(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Month),
            MetricBreakdown::Default
        );
    }

    #[test]
    fn every_advertised_breakdown_plans_a_server_query() {
        for breakdown in metric_breakdowns_for(ExecutiveMetricKind::Completions) {
            let planned = plan_metric(
                &None,
                ExecutiveMetricKind::Completions,
                breakdown,
                "2026-01-01",
                "2026-04-01",
            )
            .expect("completions breakdown must plan with a range");
            assert_eq!(planned.breakdown, breakdown);
            assert!(planned.from_ms.is_some() && planned.to_ms.is_some());
        }
        for breakdown in metric_breakdowns_for(ExecutiveMetricKind::OverdueRequired) {
            let planned = plan_metric(
                &None,
                ExecutiveMetricKind::OverdueRequired,
                breakdown,
                "",
                "",
            )
            .expect("overdue breakdown must plan without a range");
            assert_eq!(planned.breakdown, breakdown);
            assert!(planned.from_ms.is_none() && planned.to_ms.is_none());
        }
        assert!(plan_metric(
            &None,
            ExecutiveMetricKind::Completions,
            MetricBreakdown::Status,
            "2026-01-01",
            "2026-04-01",
        )
        .is_none());
        assert!(plan_metric(
            &None,
            ExecutiveMetricKind::OverdueRequired,
            MetricBreakdown::Month,
            "",
            "",
        )
        .is_none());
    }

    #[test]
    fn metric_titles_and_labels_cover_the_matrix() {
        assert_eq!(breakdown_label(MetricBreakdown::Default), "Overall");
        assert_eq!(breakdown_label(MetricBreakdown::Month), "Month");
        assert_eq!(breakdown_label(MetricBreakdown::Branch), "Branch");
        assert_eq!(breakdown_label(MetricBreakdown::Department), "Department");
        assert_eq!(breakdown_label(MetricBreakdown::Status), "Status");
        assert_eq!(
            metric_title(ExecutiveMetricKind::Completions, MetricBreakdown::Default),
            "Completions"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::Completions, MetricBreakdown::Month),
            "Completions by month"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::Completions, MetricBreakdown::Branch),
            "Completions by branch"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::Completions, MetricBreakdown::Department),
            "Completions by department"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Default),
            "Overdue required learning"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Status),
            "Overdue required learning by status"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Branch),
            "Overdue required learning by branch"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Department),
            "Overdue required learning by department"
        );
    }

    fn overdue_row() -> EvidenceRow {
        EvidenceRow {
            id: "a1".to_owned(),
            assignment_id: None,
            event_version: None,
            version: Some(3),
            status: "assigned".to_owned(),
            created_at: None,
            due_date: Some("2026-11-25".to_owned()),
            updated_at: Some(1700000000000),
            course_title: "Safety".to_owned(),
            required_for: Some("Staff".to_owned()),
        }
    }

    fn completion_evidence_row() -> EvidenceRow {
        EvidenceRow {
            id: "event-1".to_owned(),
            assignment_id: Some("a1".to_owned()),
            event_version: Some(2),
            version: None,
            status: "completed".to_owned(),
            created_at: Some(1700000000000),
            due_date: None,
            updated_at: None,
            course_title: "Safety".to_owned(),
            required_for: None,
        }
    }

    #[test]
    fn evidence_gate_matches_metric_gate() {
        let all = granted();
        assert!(can_read_evidence(ExecutiveMetricKind::Completions, Some(&all)));
        assert!(can_read_evidence(
            ExecutiveMetricKind::OverdueRequired,
            Some(&all)
        ));
        let no_results = without_cap(CAP_RESULTS);
        assert!(!can_read_evidence(
            ExecutiveMetricKind::Completions,
            Some(&no_results)
        ));
        assert!(can_read_evidence(
            ExecutiveMetricKind::OverdueRequired,
            Some(&no_results)
        ));
        let no_assignments = without_cap(CAP_ASSIGNMENTS);
        assert!(!can_read_evidence(
            ExecutiveMetricKind::Completions,
            Some(&no_assignments)
        ));
        assert!(!can_read_evidence(
            ExecutiveMetricKind::OverdueRequired,
            Some(&no_assignments)
        ));
        assert!(plan_evidence_search(
            &None,
            ExecutiveMetricKind::OverdueRequired,
            Some(&no_assignments),
            "",
            "",
            "",
            None,
        )
        .is_none());
        assert!(plan_evidence_detail(
            ExecutiveMetricKind::Completions,
            Some(&no_results),
            "event-1",
            "2026-01-01",
            "2026-04-01",
        )
        .is_none());
    }

    #[test]
    fn plan_evidence_search_ranges_and_bounds() {
        let all = granted();
        let completions = plan_evidence_search(
            &None,
            ExecutiveMetricKind::Completions,
            Some(&all),
            " saf ",
            "2026-01-01",
            "2026-04-01",
            None,
        )
        .expect("completions search plans");
        assert_eq!(completions.query, "saf");
        assert_eq!(completions.limit, EVIDENCE_LIMIT);
        assert!(completions.from_ms.is_some() && completions.to_ms.is_some());
        assert!(completions.from_ms < completions.to_ms);
        assert!(plan_evidence_search(
            &None,
            ExecutiveMetricKind::Completions,
            Some(&all),
            "",
            "2026-04-01",
            "2026-01-01",
            None,
        )
        .is_none());
        assert!(plan_evidence_search(
            &None,
            ExecutiveMetricKind::Completions,
            Some(&all),
            "",
            "",
            "",
            None,
        )
        .is_none());
        let overdue = plan_evidence_search(
            &None,
            ExecutiveMetricKind::OverdueRequired,
            Some(&all),
            "",
            "2026-01-01",
            "2026-04-01",
            None,
        )
        .expect("overdue search plans without a range");
        assert!(overdue.from_ms.is_none() && overdue.to_ms.is_none());
        assert!(plan_evidence_search(
            &None,
            ExecutiveMetricKind::OverdueRequired,
            Some(&all),
            &"x".repeat(101),
            "",
            "",
            None,
        )
        .is_none());
    }

    #[test]
    fn plan_evidence_detail_bounds() {
        let all = granted();
        let detail = plan_evidence_detail(
            ExecutiveMetricKind::OverdueRequired,
            Some(&all),
            " assignment-1 ",
            "",
            "",
        )
        .expect("overdue detail plans");
        assert_eq!(detail.id, "assignment-1");
        assert!(detail.from_ms.is_none() && detail.to_ms.is_none());
        assert!(plan_evidence_detail(
            ExecutiveMetricKind::OverdueRequired,
            Some(&all),
            "  ",
            "",
            "",
        )
        .is_none());
        assert!(plan_evidence_detail(
            ExecutiveMetricKind::Completions,
            Some(&all),
            "event-1",
            "",
            "",
        )
        .is_none());
    }

    #[test]
    fn evidence_cursors_follow_kind_shape() {
        let completion = evidence_cursor_for(
            ExecutiveMetricKind::Completions,
            &completion_evidence_row(),
        )
        .expect("completion cursor");
        assert_eq!(completion.created_at, Some(1700000000000));
        assert_eq!(completion.due_date, None);
        assert_eq!(completion.id, "event-1");
        assert!(evidence_cursor_for(
            ExecutiveMetricKind::OverdueRequired,
            &completion_evidence_row(),
        )
        .is_none());
        let overdue = evidence_cursor_for(
            ExecutiveMetricKind::OverdueRequired,
            &overdue_row(),
        )
        .expect("overdue cursor");
        assert_eq!(overdue.created_at, None);
        assert_eq!(overdue.due_date.as_deref(), Some("2026-11-25"));
        assert!(evidence_cursor_for(
            ExecutiveMetricKind::Completions,
            &overdue_row(),
        )
        .is_none());
        let rows = vec![overdue_row()];
        assert_eq!(
            next_evidence_cursor(ExecutiveMetricKind::OverdueRequired, &rows),
            Some(overdue.clone())
        );
        assert_eq!(
            next_evidence_cursor(ExecutiveMetricKind::OverdueRequired, &[]),
            None
        );
        let mut bad_due = overdue_row();
        bad_due.due_date = Some("not-a-date".to_owned());
        assert!(evidence_cursor_for(ExecutiveMetricKind::OverdueRequired, &bad_due).is_none());
    }

    #[test]
    fn evidence_probe_row_is_not_shown_and_next_cursor_uses_page_end() {
        let rows: Vec<EvidenceRow> = (0..=EVIDENCE_LIMIT)
            .map(|index| {
                let mut row = overdue_row();
                row.id = format!("a{index}");
                row
            })
            .collect();
        assert!(evidence_has_more(&rows));
        let page = evidence_page_rows(&rows);
        assert_eq!(page.len(), EVIDENCE_LIMIT as usize);
        assert_eq!(page.last().expect("page end").id, "a24");
        let cursor = next_evidence_cursor(ExecutiveMetricKind::OverdueRequired, &page)
            .expect("page-end cursor");
        assert_eq!(cursor.id, "a24");
        assert_eq!(cursor.due_date.as_deref(), Some("2026-11-25"));
        let exact = &rows[..EVIDENCE_LIMIT as usize];
        assert!(!evidence_has_more(exact));
        assert_eq!(evidence_page_rows(exact), exact);
        assert_eq!(evidence_page_rows(&rows[..2]), rows[..2]);
        assert!(!evidence_has_more(&rows[..2]));
    }

    #[test]
    fn evidence_lines_render_real_row_fields() {
        assert_eq!(
            evidence_lines(&[overdue_row()]),
            vec!["Safety · Assigned · Due 2026-11-25 · Staff".to_owned()]
        );
        assert_eq!(
            evidence_lines(&[completion_evidence_row()]),
            vec!["Safety · Completed".to_owned()]
        );
        assert!(evidence_lines(&[]).is_empty());
    }

    fn document_file() -> UploadFile {
        UploadFile::new(
            "material.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"bytes".to_vec(),
        )
        .expect("valid document file")
    }

    fn document_page(state: &str, source: &str, link_state: &str) -> DocumentPage {
        DocumentPage {
            items: vec![crate::port::DocumentSet {
                id: "set-1".to_owned(),
                state: state.to_owned(),
                required_count: 0,
                expected_target_version: 2,
                links: vec![DocumentLink {
                    id: "link-1".to_owned(),
                    filename: "material.pdf".to_owned(),
                    media_type: "application/pdf".to_owned(),
                    bytes: Some(12),
                    source_state: Some(source.to_owned()),
                    link_state: link_state.to_owned(),
                    preview_available: false,
                    created_at: 10,
                    expires_at: 99,
                }],
            }],
        }
    }

    #[test]
    fn document_open_gates_match_file_states() {
        fn link(id: &str, source: Option<&str>, state: &str, preview: bool) -> DocumentLink {
            DocumentLink {
                id: id.to_owned(),
                filename: "material.pdf".to_owned(),
                media_type: "application/pdf".to_owned(),
                bytes: Some(12),
                source_state: source.map(str::to_owned),
                link_state: state.to_owned(),
                preview_available: preview,
                created_at: 10,
                expires_at: 99,
            }
        }
        let ready = link("link-1", Some("available"), "bound", true);
        assert!(document_preview_ok(&ready));
        assert!(document_download_ok(&ready));
        let scanning = link("link-1", Some("quarantined"), "bound", true);
        assert!(document_preview_ok(&scanning));
        assert!(!document_download_ok(&scanning));
        let no_preview = link("link-1", Some("available"), "bound", false);
        assert!(!document_preview_ok(&no_preview));
        assert!(document_download_ok(&no_preview));
        let draft = link("link-1", Some("available"), "draft", true);
        assert!(document_preview_ok(&draft));
        assert!(document_download_ok(&draft));
        for state in ["withdrawn", "expired"] {
            let gone = link("link-1", Some("available"), state, true);
            assert!(!document_active(&gone));
            assert!(!document_preview_ok(&gone));
            assert!(!document_download_ok(&gone));
        }
        let no_source = link("link-1", None, "bound", true);
        assert!(document_preview_ok(&no_source));
        assert!(!document_download_ok(&no_source));
        let blank = link("  ", Some("available"), "bound", true);
        assert!(!document_preview_ok(&blank));
        assert!(!document_download_ok(&blank));
    }

    #[test]
    fn document_manage_gates_match_roles_and_purchases() {
        let published = course("published");
        assert!(can_manage_course_documents(
            &published,
            Some(&access()),
            Some(&granted())
        ));
        assert!(can_manage_course_documents(&published, Some(&access()), None));
        assert!(!can_manage_course_documents(
            &published,
            None,
            Some(&granted())
        ));
        let no_new = with_cap(CAP_COURSES, ctl(false, true));
        assert!(!can_manage_course_documents(
            &published,
            Some(&access()),
            Some(&no_new)
        ));
        let mut reviewer_course = course("published");
        reviewer_course.can_manage_documents = false;
        assert!(!can_manage_course_documents(
            &reviewer_course,
            Some(&access()),
            Some(&granted())
        ));
        let mut manager_access = access();
        manager_access.can_write = false;
        manager_access.can_review = false;
        assert!(can_manage_course_documents(
            &published,
            Some(&manager_access),
            Some(&granted())
        ));
        let own_done = detail("completed", "", true, false);
        assert!(can_manage_certificate_documents(&own_done, Some(&granted())));
        let manager_done = detail("completed", "", false, true);
        assert!(can_manage_certificate_documents(
            &manager_done,
            Some(&granted())
        ));
        let mut other_done = detail("completed", "", false, false);
        other_done.can_manage_documents = false;
        assert!(!can_manage_certificate_documents(
            &other_done,
            Some(&granted())
        ));
        let own_active = detail("in_progress", "", true, false);
        assert!(can_manage_certificate_documents(
            &own_active,
            Some(&granted())
        ));
        let no_settle = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(!can_manage_certificate_documents(
            &own_done,
            Some(&no_settle)
        ));
        let mut revoked_done = detail("completed", "", false, true);
        revoked_done.certificate = Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "ELIG-1".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: "2027-01-10".to_owned(),
            evidence_ref: "evidence-1".to_owned(),
            source_assignment_version: 2,
            revocation_id: "rev-1".to_owned(),
        });
        assert!(!can_manage_certificate_documents(
            &revoked_done,
            Some(&granted())
        ));
        let mut active_done = revoked_done.clone();
        active_done
            .certificate
            .as_mut()
            .expect("active certificate")
            .revocation_id = String::new();
        assert!(can_manage_certificate_documents(
            &active_done,
            Some(&granted())
        ));
    }

    #[test]
    fn can_bind_document_set_requires_draft_ready_links() {
        assert_eq!(
            can_bind_document_set(&document_page("draft", "available", "draft")),
            Some("set-1".to_owned())
        );
        assert_eq!(
            can_bind_document_set(&document_page("draft", "quarantined", "draft")),
            None
        );
        assert_eq!(
            can_bind_document_set(&document_page("bound", "available", "bound")),
            None
        );
        assert_eq!(can_bind_document_set(&DocumentPage { items: vec![] }), None);
    }

    #[test]
    fn plan_document_add_and_bind_reuse_keys_for_same_input() {
        let file = document_file();
        let planned =
            plan_document_add(&None, "c1", 2, &file).expect("valid document add");
        let replayed =
            plan_document_add(&Some(planned.clone()), "c1", 2, &file).expect("replayed add");
        assert_eq!(replayed.key, planned.key);
        let other = UploadFile::new(
            "other.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"bytes".to_vec(),
        )
        .expect("valid other file");
        let replanned =
            plan_document_add(&Some(planned.clone()), "c1", 2, &other).expect("new add");
        assert_ne!(replanned.key, planned.key);
        let fresh =
            plan_document_add(&None, "c1", 2, &file).expect("fresh add");
        assert_ne!(fresh.key, planned.key);
        let same_size = UploadFile::new(
            "material.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"byteX".to_vec(),
        )
        .expect("valid same-size file");
        let replaced =
            plan_document_add(&Some(planned.clone()), "c1", 2, &same_size).expect("replaced add");
        assert_ne!(replaced.key, planned.key);
        assert!(plan_document_add(&None, "c1", 0, &file).is_none());
        let bad = UploadFile {
            name: "notes.txt".to_owned(),
            media_type: "text/plain".to_owned(),
            bytes: Arc::new(vec![1]),
        };
        assert!(plan_document_add(&None, "c1", 2, &bad).is_none());
        let ready = document_page("draft", "available", "draft");
        let bind = plan_document_bind(&None, &ready, "c1", 2).expect("valid bind");
        assert_eq!(bind.set_id, "set-1");
        let bind_replay =
            plan_document_bind(&Some(bind.clone()), &ready, "c1", 2).expect("replayed bind");
        assert_eq!(bind_replay.key, bind.key);
        let bind_fresh = plan_document_bind(&None, &ready, "c1", 2).expect("fresh bind");
        assert_ne!(bind_fresh.key, bind.key);
        let bind_replanned =
            plan_document_bind(&Some(bind.clone()), &ready, "c1", 3).expect("replanned bind");
        assert_ne!(bind_replanned.key, bind.key);
        let bind_replayed =
            plan_document_bind(&Some(bind_replanned.clone()), &ready, "c1", 3)
                .expect("replayed replanned bind");
        assert_eq!(bind_replayed.key, bind_replanned.key);
        assert!(plan_document_bind(&None, &ready, "c1", 0).is_none());
        let waiting = document_page("draft", "quarantined", "draft");
        assert!(plan_document_bind(&None, &waiting, "c1", 2).is_none());
    }

    #[test]
    fn doc_resume_requires_current_target_version_key_and_retryable_error() {
        let file = document_file();
        let planned =
            plan_document_add(&None, "a1", 2, &file).expect("valid document add");
        let down = LearnError::Unavailable("down".to_owned());
        assert!(doc_add_resumable(&Some(planned.clone()), "a1", 2, Some(&down)));
        assert!(!doc_add_resumable(&Some(planned.clone()), "a2", 2, Some(&down)));
        assert!(!doc_add_resumable(&Some(planned.clone()), "a1", 3, Some(&down)));
        assert!(!doc_add_resumable(&Some(planned.clone()), "a1", 2, None));
        assert!(!doc_add_stale(&Some(planned.clone()), "a1", 2, Some(&down)));
        assert!(doc_add_stale(&Some(planned.clone()), "a2", 2, Some(&down)));
        assert!(!doc_add_stale(&Some(planned.clone()), "a2", 2, None));
        assert!(!doc_add_resumable(
            &Some(planned.clone()),
            "a1",
            2,
            Some(&LearnError::Conflict("stale".to_owned()))
        ));
        assert!(!doc_add_resumable(&None, "a1", 2, Some(&down)));
        let mut no_key = planned.clone();
        no_key.key = String::new();
        assert!(!doc_add_resumable(&Some(no_key.clone()), "a1", 2, Some(&down)));
        let replanned = plan_document_add(&Some(no_key), "a1", 2, &file)
            .expect("empty held key is not reused");
        assert!(!replanned.key.is_empty());
        assert_ne!(replanned.key, planned.key);
        let ready = document_page("draft", "available", "draft");
        let bind = plan_document_bind(&None, &ready, "a1", 2).expect("valid bind");
        assert!(doc_bind_resumable(
            &Some(bind.clone()),
            "set-1",
            "a1",
            2,
            Some(&down)
        ));
        assert!(!doc_bind_resumable(
            &Some(bind.clone()),
            "set-2",
            "a1",
            2,
            Some(&down)
        ));
        assert!(doc_bind_stale(
            &Some(bind.clone()),
            "set-2",
            "a1",
            2,
            Some(&down)
        ));
        assert!(!doc_bind_stale(
            &Some(bind.clone()),
            "set-1",
            "a1",
            2,
            Some(&down)
        ));
        assert!(!doc_bind_stale(
            &Some(bind.clone()),
            "set-2",
            "a1",
            2,
            Some(&LearnError::Conflict("stale".to_owned()))
        ));
        assert!(!doc_bind_resumable(
            &Some(bind.clone()),
            "set-1",
            "a2",
            2,
            Some(&down)
        ));
        assert!(!doc_bind_resumable(
            &Some(bind),
            "set-1",
            "a1",
            3,
            Some(&down)
        ));
    }

    #[test]
    fn course_search_matches_title_case_insensitively() {
        let mut draft = course("draft");
        draft.title = "Privacy basics".to_owned();
        let items = vec![course("published"), draft];
        assert_eq!(filter_courses(&items, "").len(), 2);
        assert_eq!(filter_courses(&items, "  ").len(), 2);
        let hits = filter_courses(&items, "SAFETY");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Safety basics");
        assert_eq!(filter_courses(&items, "privacy").len(), 1);
        assert!(filter_courses(&items, "missing").is_empty());
    }

    #[test]
    fn course_search_ignores_provider_and_state() {
        let items = vec![course("published")];
        assert!(filter_courses(&items, "Internal").is_empty());
        assert!(filter_courses(&items, "published").is_empty());
        assert!(course_matches(&items[0], "safety bas"));
    }

    #[test]
    fn assignment_search_matches_title_or_learner_case_insensitively() {
        let mut mali = detail("assigned", "", false, false).assignment;
        mali.course_title = "Privacy".to_owned();
        mali.learner_name = "Mali".to_owned();
        let items = vec![detail("in_progress", "", true, false).assignment, mali];
        assert_eq!(search_assignments(&items, "").len(), 2);
        assert_eq!(search_assignments(&items, "safety").len(), 1);
        assert_eq!(search_assignments(&items, "MALI").len(), 1);
        assert_eq!(search_assignments(&items, "niran").len(), 1);
        assert!(search_assignments(&items, "nobody").is_empty());
        assert!(assignment_matches(&items[0], "  SAFETY  "));
    }

    #[test]
    fn assignment_search_combines_with_state_filter() {
        let items = vec![
            detail("assigned", "", true, false).assignment,
            detail("completed", "", true, false).assignment,
        ];
        let assigned = filter_assignments(&items, Some("assigned"));
        assert_eq!(assigned.len(), 1);
        assert_eq!(search_assignments(&assigned, "safety").len(), 1);
        assert!(search_assignments(&assigned, "privacy").is_empty());
        assert_eq!(
            search_assignments(&filter_assignments(&items, None), " ").len(),
            2
        );
    }

    use dioxus::prelude::{Element, Props, VirtualDom};

    struct CountPort(Arc<std::sync::atomic::AtomicUsize>);

    impl CountPort {
        fn tick(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl LearnPort for CountPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            self.tick();
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            self.tick();
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            self.tick();
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<Assignment>> {
            self.tick();
            Box::pin(async move { Ok(None) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            self.tick();
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false))) })
        }

        fn get_worker_startup<'a>(
            &'a self,
            _selection: &'a WorkerSelection,
        ) -> crate::port::Fut<'a, WorkerView> {
            self.tick();
            Box::pin(async move {
                Err(LearnError::Unavailable(
                    "Learning worker setup is not available in this workspace.".into(),
                ))
            })
        }
    }

    #[derive(Clone)]
    struct Wrap(Arc<dyn LearnPort>);

    impl PartialEq for Wrap {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SectionProps {
        port: Wrap,
        holding_slug: String,
        id: String,
        section: Option<String>,
    }

    fn course_section_root(props: SectionProps) -> Element {
        CourseRecordSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn assignment_section_root(props: SectionProps) -> Element {
        AssignmentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn pane_root(props: SectionProps) -> Element {
        LearnerRecordPane(props.port.0, props.holding_slug, props.id)
    }

    fn learner_settings_root(props: SectionProps) -> Element {
        LearnerSettings(props.port.0, props.holding_slug, None)
    }

    fn course_pane_root(props: SectionProps) -> Element {
        CourseRecordPane(props.port.0, props.holding_slug, props.id)
    }

    fn course_pane_section_root(props: SectionProps) -> Element {
        CourseRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn assignment_pane_root(props: SectionProps) -> Element {
        AssignmentRecordPane(props.port.0, props.holding_slug, props.id)
    }

    fn assignment_pane_section_root(props: SectionProps) -> Element {
        AssignmentRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn learner_pane_section_root(props: SectionProps) -> Element {
        LearnerRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn learn_index_root(props: SectionProps) -> Element {
        LearnIndex(props.port.0, props.holding_slug)
    }

    fn learn_home_root(props: SectionProps) -> Element {
        LearnHome(props.port.0, props.holding_slug)
    }

    fn mine_root(props: SectionProps) -> Element {
        MineList(props.port.0, props.holding_slug, None, None)
    }

    fn assignment_list_root(props: SectionProps) -> Element {
        AssignmentList(props.port.0, props.holding_slug)
    }

    struct IndexDenyPort;

    impl LearnPort for IndexDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct IndexAccessDenyPort;

    impl LearnPort for IndexAccessDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct IndexBothDenyPort;

    impl LearnPort for IndexBothDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct IndexPackagePort;

    impl LearnPort for IndexPackagePort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::PackageRequired) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct IndexPurchasesFailPort;

    impl LearnPort for IndexPurchasesFailPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Ok(access()) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move {
                Err(LearnError::Unavailable(
                    "purchase controls unavailable".to_owned(),
                ))
            })
        }
    }

    struct DenyCoursePort;

    impl LearnPort for DenyCoursePort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct DenyAssignmentPort;

    impl LearnPort for DenyAssignmentPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct DenyLearnerPort;

    impl LearnPort for DenyLearnerPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_worker_startup<'a>(
            &'a self,
            _selection: &'a WorkerSelection,
        ) -> crate::port::Fut<'a, WorkerView> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct MineDenyPort;

    impl LearnPort for MineDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments_personal<'a>(
            &'a self,
            _personal: bool,
        ) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct MineOkPort;

    impl LearnPort for MineOkPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: vec![detail("assigned", "", true, false).assignment],
                })
            })
        }

        fn list_assignments_personal<'a>(
            &'a self,
            personal: bool,
        ) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                if personal {
                    Ok(AssignmentPage {
                        items: vec![detail("assigned", "", true, false).assignment],
                    })
                } else {
                    Err(LearnError::Unavailable(
                        "Personal assignment list is not available in this workspace.".into(),
                    ))
                }
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false).assignment)) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false))) })
        }
    }

    struct AssignmentAccessDenyPort;

    impl LearnPort for AssignmentAccessDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: vec![detail("assigned", "", true, false).assignment],
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false).assignment)) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct MinePurchasesDenyPort;

    impl LearnPort for MinePurchasesDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: vec![detail("assigned", "", true, false).assignment],
                })
            })
        }

        fn list_assignments_personal<'a>(
            &'a self,
            _personal: bool,
        ) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: vec![detail("assigned", "", true, false).assignment],
                })
            })
        }

        fn get_assignment<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false).assignment)) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct CourseAllDenyPort;

    impl LearnPort for CourseAllDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct AssignmentAllDenyPort;

    impl LearnPort for AssignmentAllDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct MineAllDenyPort;

    impl LearnPort for MineAllDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments_personal<'a>(
            &'a self,
            _personal: bool,
        ) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    fn render_texts<P: Clone + PartialEq + 'static>(
        root: fn(P) -> Element,
        props: P,
    ) -> Vec<String> {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        let mut dom = VirtualDom::new_with_props(root, props);
        let mut out = Vec::new();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    fn count_port() -> (CountPort, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        (CountPort(calls.clone()), calls)
    }

    fn section_props(port: CountPort, section: Option<String>) -> SectionProps {
        SectionProps {
            port: Wrap(Arc::new(port)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section,
        }
    }

    fn calls(calls: &Arc<std::sync::atomic::AtomicUsize>) -> usize {
        calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[test]
    fn learn_course_dirty_tracks_edits_held_and_saved_baseline() {
        let base = LearnCourseDraft::default();
        assert!(!learn_course_dirty(&base, &base, false));
        let mut enrolled = base.clone();
        enrolled.enroll_learner = "p1".to_owned();
        assert!(learn_course_dirty(&enrolled, &base, false));
        let mut due = base.clone();
        due.enroll_due = "2026-02-01".to_owned();
        assert!(learn_course_dirty(&due, &base, false));
        let mut reviewed = base.clone();
        reviewed.review_reason = "Needs work".to_owned();
        assert!(learn_course_dirty(&reviewed, &base, false));
        let mut picked = base.clone();
        picked.review_pick = CourseAction::Reject;
        assert!(learn_course_dirty(&picked, &base, false));
        let mut documented = base.clone();
        documented.doc_picked = true;
        assert!(learn_course_dirty(&documented, &base, false));
        assert!(learn_course_dirty(&base, &base, true));
        assert!(!learn_course_dirty(&enrolled, &enrolled, false));
    }

    #[test]
    fn learn_assignment_dirty_tracks_edits_held_and_saved_baseline() {
        let base = LearnAssignmentDraft::default();
        assert!(!learn_assignment_dirty(&base, &base, false));
        let mut scored = base.clone();
        scored.score = "9000".to_owned();
        assert!(learn_assignment_dirty(&scored, &base, false));
        let mut attended = base.clone();
        attended.attendance = "absent".to_owned();
        assert!(learn_assignment_dirty(&attended, &base, false));
        let mut acted = base.clone();
        acted.action = AssignmentAction::Complete;
        assert!(learn_assignment_dirty(&acted, &base, false));
        let mut revoked = base.clone();
        revoked.revoke_reason = "Issued in error".to_owned();
        assert!(learn_assignment_dirty(&revoked, &base, false));
        let mut elected = base.clone();
        elected.benefit_election = "course".to_owned();
        assert!(learn_assignment_dirty(&elected, &base, false));
        let mut documented = base.clone();
        documented.course_doc_picked = true;
        assert!(learn_assignment_dirty(&documented, &base, false));
        assert!(learn_assignment_dirty(&base, &base, true));
        assert!(!learn_assignment_dirty(&scored, &scored, false));
    }

    #[test]
    fn learn_learner_dirty_tracks_mode_form_held_and_selection() {
        let base = WorkerForm::default();
        assert!(!learn_learner_dirty(&base, &base, false, false, false));
        let mut edited = base.clone();
        edited.legal_name = "Niran Jaidee".to_owned();
        assert!(!learn_learner_dirty(&edited, &base, false, false, false));
        assert!(learn_learner_dirty(&edited, &base, true, false, false));
        assert!(learn_learner_dirty(&base, &base, true, true, false));
        assert!(learn_learner_dirty(&base, &base, false, true, false));
        assert!(learn_learner_dirty(&base, &base, false, false, true));
        assert!(!learn_learner_dirty(&edited, &edited, true, false, false));
    }

    fn worker_view() -> WorkerView {
        WorkerView {
            company_id: "co1".to_owned(),
            available: true,
            schema_available: true,
            context_key: Some("a".repeat(64)),
            account: Some(WorkerAccount {
                id: "acct-1".to_owned(),
                name: "Account".to_owned(),
                email: "a@example.test".to_owned(),
            }),
            person: Some(WorkerPersonRef {
                id: "p-1".to_owned(),
                legal_name: "Niran Jaidee".to_owned(),
                version: 2,
            }),
            engagement: Some(WorkerEngagement {
                id: "eng-1".to_owned(),
                version: 3,
                status: "active".to_owned(),
                branch_id: None,
                department_id: None,
                position_id: None,
                level_id: None,
                manager_person_id: None,
                start_date: "2026-01-01".to_owned(),
                currency: "THB".to_owned(),
                job_title: "Staff".to_owned(),
            }),
            placement: Some(WorkerPlacement {
                id: "place-1".to_owned(),
                status: "scheduled".to_owned(),
                version: 4,
                effective_at: 1_735_689_600_000,
            }),
            readiness: "ready".to_owned(),
            can_prepare: true,
            can_link: true,
            can_preview_placement: true,
            can_submit_placement: true,
            can_cancel_placement: true,
            branches: Vec::<WorkerNamed>::new(),
            departments: Vec::new(),
            levels: Vec::<WorkerNamed>::new(),
            positions: Vec::new(),
            managers: Vec::<WorkerNamed>::new(),
        }
    }

    #[test]
    fn held_course_resume_requires_current_access_version_and_purchase() {
        let err = LearnError::Unavailable("down".to_owned());
        let published = course("published");
        let access = access();
        let held_enroll = plan_enroll_purchased(
            &None,
            &published,
            &access,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .expect("enroll plans");
        assert!(enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&published),
            Some(&access),
            Some(&granted())
        ));
        let mut bumped = published.clone();
        bumped.version = 3;
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&bumped),
            Some(&access),
            Some(&granted())
        ));
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&course("draft")),
            Some(&access),
            Some(&granted())
        ));
        let mut no_write = access.clone();
        no_write.can_write = false;
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&published),
            Some(&no_write),
            Some(&granted())
        ));
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&published),
            Some(&access),
            Some(&without_cap(CAP_LEARNER_REF))
        ));
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!enroll_resumable(
            &Some(held_enroll),
            Some(&conflict),
            Some(&published),
            Some(&access),
            Some(&granted())
        ));
        let draft = course("draft");
        let held_review = plan_course_change_purchased(
            &None,
            &draft,
            &access,
            Some(&granted()),
            CourseAction::Publish,
            "Course ready to publish",
        )
        .expect("review plans");
        assert!(course_change_resumable(
            &Some(held_review.clone()),
            Some(&err),
            Some(&draft),
            Some(&access),
            Some(&granted())
        ));
        let mut bumped_draft = draft.clone();
        bumped_draft.version = 3;
        assert!(!course_change_resumable(
            &Some(held_review.clone()),
            Some(&err),
            Some(&bumped_draft),
            Some(&access),
            Some(&granted())
        ));
        assert!(course_change_stale(
            &Some(held_review.clone()),
            Some(&err),
            Some(&bumped_draft),
            Some(&access),
            Some(&granted())
        ));
        assert!(!course_change_stale(
            &Some(held_review.clone()),
            Some(&err),
            Some(&draft),
            Some(&access),
            Some(&granted())
        ));
        assert!(!course_change_stale(
            &Some(held_review.clone()),
            Some(&LearnError::Conflict("stale".to_owned())),
            Some(&bumped_draft),
            Some(&access),
            Some(&granted())
        ));
        let mut creator = access.clone();
        creator.actor_id = "u2".to_owned();
        assert!(!course_change_resumable(
            &Some(held_review.clone()),
            Some(&err),
            Some(&draft),
            Some(&creator),
            Some(&granted())
        ));
        let no_new = with_cap(CAP_COURSES, ctl(false, true));
        assert!(!course_change_resumable(
            &Some(held_review),
            Some(&err),
            Some(&draft),
            Some(&access),
            Some(&no_new)
        ));
        let held_create = plan_create_course_purchased(
            &None,
            &access,
            Some(&granted()),
            "New course",
            "A new course description",
            "Internal",
            "60",
            "",
        )
        .expect("create plans");
        assert!(create_resumable(
            &Some(held_create.clone()),
            Some(&err),
            Some(&access),
            Some(&granted())
        ));
        let mut other_actor = access.clone();
        other_actor.actor_id = "u9".to_owned();
        assert!(!create_resumable(
            &Some(held_create.clone()),
            Some(&err),
            Some(&other_actor),
            Some(&granted())
        ));
        assert!(!create_resumable(
            &Some(held_create.clone()),
            Some(&err),
            Some(&no_write),
            Some(&granted())
        ));
        assert!(!create_resumable(
            &Some(held_create),
            Some(&err),
            Some(&access),
            Some(&no_new)
        ));
    }

    #[test]
    fn uncertain_held_blocks_fresh_plan_after_scope_change() {
        let down = LearnError::Unavailable("down".to_owned());
        let published = course("published");
        let access = access();
        let held_enroll = plan_enroll_purchased(
            &None,
            &published,
            &access,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .expect("enroll plans");
        let mut bumped = published.clone();
        bumped.version = 3;
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&down),
            Some(&bumped),
            Some(&access),
            Some(&granted())
        ));
        assert!(replay_held(&Some(held_enroll.clone()), Some(&down)));
        assert!(replay_held(
            &Some(held_enroll.clone()),
            Some(&LearnError::Unauthorized)
        ));
        assert!(enroll_stale(
            &Some(held_enroll.clone()),
            Some(&down),
            Some(&bumped),
            Some(&access),
            Some(&granted())
        ));
        assert!(!enroll_stale(
            &Some(held_enroll.clone()),
            Some(&down),
            Some(&published),
            Some(&access),
            Some(&granted())
        ));
        let fresh = plan_enroll_purchased(
            &Some(held_enroll.clone()),
            &bumped,
            &access,
            Some(&granted()),
            "p1",
            "2026-03-01",
            "Edited reason after failure",
        )
        .expect("edited enroll replans with a fresh key");
        assert_ne!(fresh.key, held_enroll.key);
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!enroll_stale(
            &Some(held_enroll.clone()),
            Some(&conflict),
            Some(&bumped),
            Some(&access),
            Some(&granted())
        ));
        assert!(!replay_held(&Some(held_enroll), Some(&conflict)));
        let held_create = plan_create_course_purchased(
            &None,
            &access,
            Some(&granted()),
            "New course",
            "A new course description",
            "Internal",
            "60",
            "",
        )
        .expect("create plans");
        let mut other_actor = access.clone();
        other_actor.actor_id = "u9".to_owned();
        assert!(!create_resumable(
            &Some(held_create.clone()),
            Some(&down),
            Some(&other_actor),
            Some(&granted())
        ));
        assert!(replay_held(&Some(held_create.clone()), Some(&down)));
        assert!(create_stale(
            &Some(held_create.clone()),
            Some(&down),
            Some(&other_actor),
            Some(&granted())
        ));
        assert!(!create_stale(
            &Some(held_create.clone()),
            Some(&down),
            Some(&access),
            Some(&granted())
        ));
        assert!(!replay_held(&Some(held_create), Some(&conflict)));
    }

    #[test]
    fn course_create_list_refresh_runs_once_per_scope_and_course() {
        let saved = course("draft");
        let tag = course_create_list_refresh(&None, "scope-a", Some(&saved))
            .expect("first create refreshes the list");
        assert_eq!(
            course_create_list_refresh(&Some(tag.clone()), "scope-a", Some(&saved)),
            None
        );
        assert!(
            course_create_list_refresh(&Some(tag), "scope-b", Some(&saved)).is_some()
        );
        assert_eq!(course_create_list_refresh(&None, "scope-a", None), None);
    }

    #[test]
    fn row_pick_blocked_while_held_draft_unconfirmed() {
        let down = LearnError::Unavailable("down".to_owned());
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!pick_blocked(&[]));
        assert!(!pick_blocked(&[false, false]));
        assert!(pick_blocked(&[false, true]));
        let held = plan_enroll_purchased(
            &None,
            &course("published"),
            &access(),
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .expect("enroll plans");
        assert!(pick_blocked(&[replay_held(
            &Some(held.clone()),
            Some(&down)
        )]));
        assert!(pick_blocked(&[replay_held(
            &Some(held.clone()),
            Some(&LearnError::Unauthorized)
        )]));
        assert!(!pick_blocked(&[replay_held(
            &Some(held),
            Some(&conflict)
        )]));
        assert!(!pick_blocked(&[replay_held(
            &None::<EnrollDraft>,
            Some(&down)
        )]));
    }

    #[test]
    fn doc_retry_never_clears_unconfirmed_held_draft() {
        assert_eq!(
            doc_retry_action(false, true, true, true),
            DocRetry::Bind
        );
        assert_eq!(doc_retry_action(true, true, false, false), DocRetry::Bind);
        assert_eq!(doc_retry_action(true, false, true, true), DocRetry::Add);
        assert_eq!(
            doc_retry_action(false, false, true, false),
            DocRetry::RefreshOnly
        );
        assert_eq!(
            doc_retry_action(false, false, false, true),
            DocRetry::RefreshOnly
        );
        assert_eq!(
            doc_retry_action(false, false, false, false),
            DocRetry::Fresh
        );
    }

    #[test]
    fn worker_resume_requires_current_flags_source_and_preview() {
        let err = LearnError::Unavailable("down".to_owned());
        let view = worker_view();
        let source = worker_source_of(&view);
        let link = WorkerPrepareDraft {
            source: source.clone(),
            request: WorkerPrepare::Link {
                account_id: "acct-1".to_owned(),
                person_id: "p-1".to_owned(),
                expected_version: 2,
                expected_engagement_version: 3,
                context_key: "a".repeat(64),
                reason: "Link reviewed profile".to_owned(),
            },
            key: "key-1".to_owned(),
        };
        assert!(worker_prepare_resumable(
            &Some(link.clone()),
            Some(&err),
            Some(&view),
            WorkerMode::Link
        ));
        assert!(!worker_prepare_resumable(
            &Some(link.clone()),
            Some(&err),
            Some(&view),
            WorkerMode::Create
        ));
        let mut no_link = view.clone();
        no_link.can_link = false;
        assert!(!worker_prepare_resumable(
            &Some(link.clone()),
            Some(&err),
            Some(&no_link),
            WorkerMode::Link
        ));
        let mut bumped = view.clone();
        bumped.person.as_mut().expect("person").version = 3;
        assert!(!worker_prepare_resumable(
            &Some(link.clone()),
            Some(&err),
            Some(&bumped),
            WorkerMode::Link
        ));
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!worker_prepare_resumable(
            &Some(link),
            Some(&conflict),
            Some(&view),
            WorkerMode::Link
        ));
        let mut create_source = source.clone();
        create_source.person_id = None;
        create_source.person_version = None;
        create_source.engagement_version = None;
        let create = WorkerPrepareDraft {
            source: create_source,
            request: WorkerPrepare::Create {
                account_id: "acct-1".to_owned(),
                context_key: "a".repeat(64),
                profile: WorkerProfile {
                    legal_name: "Niran Jaidee".to_owned(),
                    preferred_name: String::new(),
                    email: "a@example.test".to_owned(),
                    phone: String::new(),
                    country_code: "TH".to_owned(),
                    branch_id: "branch-1".to_owned(),
                    department_id: None,
                    job_title: "Staff".to_owned(),
                    employment_type: "salaried".to_owned(),
                    start_date: "2026-01-01".to_owned(),
                    currency: "THB".to_owned(),
                    manager_person_id: None,
                    level_id: None,
                    reason: "Prepare reviewed learner".to_owned(),
                },
            },
            key: "key-1".to_owned(),
        };
        let mut after_create = view.clone();
        after_create.person = Some(WorkerPersonRef {
            id: "person-key-1".to_owned(),
            legal_name: "Niran Jaidee".to_owned(),
            version: 1,
        });
        after_create.engagement = None;
        assert!(worker_prepare_resumable(
            &Some(create.clone()),
            Some(&err),
            Some(&after_create),
            WorkerMode::Create
        ));
        let mut other_person = after_create.clone();
        other_person.person.as_mut().expect("person").id = "person-other".to_owned();
        assert!(!worker_prepare_resumable(
            &Some(create.clone()),
            Some(&err),
            Some(&other_person),
            WorkerMode::Create
        ));
        let mut new_context = after_create.clone();
        new_context.context_key = Some("b".repeat(64));
        assert!(!worker_prepare_resumable(
            &Some(create),
            Some(&err),
            Some(&new_context),
            WorkerMode::Create
        ));
        let request = WorkerPlacementRequest {
            position_id: "pos-1".to_owned(),
            manager_person_id: None,
            effective_at: 1_735_689_600_000,
            timezone: "Asia/Bangkok".to_owned(),
            reason: "Placement reviewed".to_owned(),
            context_key: "a".repeat(64),
        };
        let submit = WorkerSubmitDraft {
            source: source.clone(),
            person_id: "p-1".to_owned(),
            request: request.clone(),
            token: "tok-1".to_owned(),
            key: "key-2".to_owned(),
        };
        let preview = WorkerPreviewState {
            source: source.clone(),
            request: request.clone(),
            preview: WorkerPreview {
                token: "tok-1".to_owned(),
                ready: true,
                blockers: Vec::new(),
            },
        };
        assert!(worker_submit_resumable(
            &Some(submit.clone()),
            Some(&err),
            Some(&view),
            Some(&preview)
        ));
        let mut no_submit = view.clone();
        no_submit.can_submit_placement = false;
        assert!(!worker_submit_resumable(
            &Some(submit.clone()),
            Some(&err),
            Some(&no_submit),
            Some(&preview)
        ));
        let mut stale_preview = preview.clone();
        stale_preview.preview.token = "tok-2".to_owned();
        assert!(!worker_submit_resumable(
            &Some(submit.clone()),
            Some(&err),
            Some(&view),
            Some(&stale_preview)
        ));
        assert!(!worker_submit_resumable(
            &Some(submit.clone()),
            Some(&err),
            Some(&view),
            None
        ));
        let mut bumped_submit = view.clone();
        bumped_submit.person.as_mut().expect("person").version = 3;
        assert!(!worker_submit_resumable(
            &Some(submit),
            Some(&err),
            Some(&bumped_submit),
            Some(&preview)
        ));
        let cancel = WorkerCancelDraft {
            source,
            person_id: "p-1".to_owned(),
            case_id: "place-1".to_owned(),
            expected_version: 4,
            key: "key-3".to_owned(),
        };
        assert!(worker_cancel_resumable(
            &Some(cancel.clone()),
            Some(&err),
            Some(&view)
        ));
        let mut no_cancel = view.clone();
        no_cancel.can_cancel_placement = false;
        assert!(!worker_cancel_resumable(
            &Some(cancel.clone()),
            Some(&err),
            Some(&no_cancel)
        ));
        let mut bumped_cancel = view.clone();
        bumped_cancel.placement.as_mut().expect("placement").version = 5;
        assert!(!worker_cancel_resumable(
            &Some(cancel),
            Some(&err),
            Some(&bumped_cancel)
        ));
    }

    #[test]
    fn record_section_defaults_to_overview_and_rejects_unknown() {
        assert_eq!(record_section(None), Some("overview"));
        assert_eq!(record_section(Some("")), Some("overview"));
        assert_eq!(record_section(Some("overview")), Some("overview"));
        assert_eq!(record_section(Some("history")), None);
        assert_eq!(record_section(Some("Overview")), None);
        assert_eq!(record_section(Some(" overview")), None);
    }

    #[test]
    fn course_record_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            course_section_root,
            section_props(port, Some("history".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Course not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn assignment_record_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            assignment_section_root,
            section_props(port, Some("documents".to_owned())),
        );
        assert!(texts
            .iter()
            .any(|text| text.contains("Assignment not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn course_record_section_overview_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(course_section_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_section_explicit_overview_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(
            course_section_root,
            section_props(port, Some("overview".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_section_denied_shows_sign_in_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(DenyCoursePort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(course_section_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Enroll a learner")));
    }

    #[test]
    fn assignment_record_section_overview_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(assignment_section_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn assignment_record_section_explicit_overview_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(
            assignment_section_root,
            section_props(port, Some("overview".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn assignment_record_section_denied_shows_sign_in_without_assignment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(DenyAssignmentPort)),
            holding_slug: "acme".to_owned(),
            id: "a1".to_owned(),
            section: Some("overview".to_owned()),
        };
        let texts = render_texts(assignment_section_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
    }

    #[test]
    fn mine_list_denied_shows_sign_in_without_enrollment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(MineDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(mine_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("No enrollments yet")));
        assert!(!texts.iter().any(|text| text.contains("Search my learning")));
    }

    #[test]
    fn mine_list_shows_personal_enrollments_with_search() {
        let props = SectionProps {
            port: Wrap(Arc::new(MineOkPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(mine_root, props);
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(texts.iter().any(|text| text.contains("Niran")));
        assert!(texts.iter().any(|text| text.contains("Search my learning")));
        assert!(!texts.iter().any(|text| text.contains("No enrollments yet")));
    }

    #[test]
    fn assignment_list_access_denied_shows_sign_in_without_assignment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(AssignmentAccessDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(assignment_list_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Niran")));
        assert!(!texts.iter().any(|text| text.contains("Search assignments")));
        assert!(!texts.iter().any(|text| text.contains("Filter by state")));
        assert!(!texts.iter().any(|text| text.contains("No assignments yet")));
        assert!(!texts.iter().any(|text| text.contains("Assign course")));
    }

    #[test]
    fn mine_list_purchases_denied_shows_sign_in_without_enrollment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(MinePurchasesDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(mine_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Niran")));
        assert!(!texts.iter().any(|text| text.contains("Search my learning")));
        assert!(!texts.iter().any(|text| text.contains("Filter by state")));
        assert!(!texts.iter().any(|text| text.contains("No enrollments yet")));
    }

    #[test]
    fn course_list_all_denied_shows_single_sign_in_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(CourseAllDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Search courses")));
        assert!(!texts.iter().any(|text| text.contains("No courses yet")));
        assert!(!texts.iter().any(|text| text.contains("Create a course")));
    }

    #[test]
    fn assignment_list_all_denied_shows_single_sign_in_without_assignment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(AssignmentAllDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(assignment_list_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Niran")));
        assert!(!texts.iter().any(|text| text.contains("Search assignments")));
        assert!(!texts.iter().any(|text| text.contains("No assignments yet")));
        assert!(!texts.iter().any(|text| text.contains("Assign course")));
    }

    #[test]
    fn mine_list_all_denied_shows_single_sign_in_without_enrollment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(MineAllDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(mine_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Niran")));
        assert!(!texts.iter().any(|text| text.contains("Search my learning")));
        assert!(!texts.iter().any(|text| text.contains("No enrollments yet")));
    }

    #[test]
    fn learner_record_pane_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(pane_root, section_props(port, None));
        assert!(texts
            .iter()
            .any(|text| text.contains("Prepare a Learning learner")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn learner_record_pane_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            learner_pane_section_root,
            section_props(port, Some("history".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Learner not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn learner_record_pane_section_overview_delegates_to_pane() {
        let (port, count) = count_port();
        let texts = render_texts(learner_pane_section_root, section_props(port, None));
        assert!(texts
            .iter()
            .any(|text| text.contains("Prepare a Learning learner")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn learner_settings_denied_shows_sign_in_without_settings_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(DenyLearnerPort)),
            holding_slug: "acme".to_owned(),
            id: "p1".to_owned(),
            section: None,
        };
        let texts = render_texts(learner_settings_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert!(!texts.iter().any(|text| text.contains("Search eligible accounts")));
        assert!(!texts
            .iter()
            .any(|text| text.contains("Review selected Account and Person")));
        assert!(!texts.iter().any(|text| text.contains("Prepare employee profile")));
        assert!(!texts.iter().any(|text| text.contains("Refresh worker status")));
        assert!(!texts
            .iter()
            .any(|text| text.contains("Choose and review an actual Company account")));
    }

    #[test]
    fn course_record_pane_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(course_pane_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_pane_supplement_suppresses_enroll_form() {
        let (port, count) = count_port();
        let texts = render_texts(course_pane_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Enroll a learner")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_standalone_retains_scoped_enroll_form() {
        let (port, count) = count_port();
        let texts = render_texts(course_section_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(texts.iter().any(|text| text.contains("Enroll a learner")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_pane_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            course_pane_section_root,
            section_props(port, Some("history".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Course not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn course_record_pane_section_overview_delegates_to_pane() {
        let (port, count) = count_port();
        let texts = render_texts(course_pane_section_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn assignment_record_pane_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(assignment_pane_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn assignment_record_pane_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            assignment_pane_section_root,
            section_props(port, Some("documents".to_owned())),
        );
        assert!(texts
            .iter()
            .any(|text| text.contains("Assignment not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn assignment_record_pane_section_overview_delegates_to_pane() {
        let (port, count) = count_port();
        let texts = render_texts(
            assignment_pane_section_root,
            section_props(port, None),
        );
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    struct FailAssignmentPort;

    impl LearnPort for FailAssignmentPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unavailable("load failed".to_owned())) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unavailable("load failed".to_owned())) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unavailable("load failed".to_owned())) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            Box::pin(async move { Err(LearnError::Unavailable("load failed".to_owned())) })
        }
    }

    fn pane_section_props(port: Arc<dyn LearnPort>) -> SectionProps {
        SectionProps {
            port: Wrap(port),
            holding_slug: "acme".to_owned(),
            id: "a1".to_owned(),
            section: Some("overview".to_owned()),
        }
    }

    #[test]
    fn assignment_record_pane_section_unauthorized_shows_sign_in_without_detail() {
        let texts = render_texts(
            assignment_pane_section_root,
            pane_section_props(Arc::new(DenyAssignmentPort)),
        );
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
    }

    #[test]
    fn assignment_record_pane_section_failure_shows_error_without_partial_detail() {
        let texts = render_texts(
            assignment_pane_section_root,
            pane_section_props(Arc::new(FailAssignmentPort)),
        );
        assert!(texts.iter().any(|text| text.contains("load failed")));
        assert!(texts.iter().any(|text| text.contains("Try again")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
    }

    struct DocFake {
        course: Course,
        detail: AssignmentDetail,
        page: DocumentPage,
        controls: Option<PurchaseControls>,
        upload_ok: bool,
        versions: Arc<std::sync::Mutex<Vec<i64>>>,
        cert_page: DocumentPage,
        cert_versions: Arc<std::sync::Mutex<Vec<i64>>>,
    }

    impl LearnPort for DocFake {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            let course = self.course.clone();
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            let course = self.course.clone();
            Box::pin(async move { Ok(Some(course)) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            let detail = self.detail.clone();
            Box::pin(async move { Ok(Some(detail)) })
        }

        fn list_course_documents<'a>(
            &'a self,
            _course_id: &'a str,
            expected_version: i64,
        ) -> crate::port::Fut<'a, DocumentPage> {
            self.versions
                .lock()
                .expect("versions lock")
                .push(expected_version);
            let page = self.page.clone();
            Box::pin(async move { Ok(page) })
        }

        fn list_certificate_documents<'a>(
            &'a self,
            _assignment_id: &'a str,
            expected_version: i64,
        ) -> crate::port::Fut<'a, DocumentPage> {
            self.cert_versions
                .lock()
                .expect("cert versions lock")
                .push(expected_version);
            let page = self.cert_page.clone();
            Box::pin(async move { Ok(page) })
        }

        fn document_upload_available<'a>(&'a self) -> crate::port::Fut<'a, bool> {
            let available = self.upload_ok;
            Box::pin(async move { Ok(available) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Ok(access()) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            let controls = self.controls.clone();
            Box::pin(async move { Ok(controls) })
        }
    }

    struct SummaryFake;

    impl LearnPort for SummaryFake {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Ok(CoursePage { items: Vec::new() }) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(
            &'a self,
            id: &'a str,
        ) -> crate::port::Fut<'a, Option<Assignment>> {
            let item = detail("assigned", "", true, false).assignment;
            let found = (id == item.id).then_some(item);
            Box::pin(async move { Ok(found) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            Box::pin(async move {
                Err(LearnError::Unavailable(
                    "Assignment detail is not available in this workspace.".to_owned(),
                ))
            })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Ok(access()) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn assignment_record_root(props: SectionProps) -> Element {
        AssignmentRecord(props.port.0, props.holding_slug, props.id)
    }

    fn doc_page() -> DocumentPage {
        DocumentPage {
            items: vec![crate::port::DocumentSet {
                id: "set-1".to_owned(),
                state: "bound".to_owned(),
                required_count: 0,
                expected_target_version: 2,
                links: vec![DocumentLink {
                    id: "link-1".to_owned(),
                    filename: "workbook.pdf".to_owned(),
                    media_type: "application/pdf".to_owned(),
                    bytes: Some(2048),
                    source_state: Some("available".to_owned()),
                    link_state: "bound".to_owned(),
                    preview_available: true,
                    created_at: 10,
                    expires_at: 999,
                }],
            }],
        }
    }

    fn doc_fake(
        course: Course,
        controls: Option<PurchaseControls>,
        upload_ok: bool,
    ) -> SectionProps {
        let mut shown = detail("in_progress", "", true, false);
        shown.can_read_documents = false;
        shown.can_manage_documents = false;
        SectionProps {
            port: Wrap(Arc::new(DocFake {
                course,
                detail: shown,
                page: doc_page(),
                controls,
                upload_ok,
                versions: Arc::new(std::sync::Mutex::new(Vec::new())),
                cert_page: DocumentPage { items: Vec::new() },
                cert_versions: Arc::new(std::sync::Mutex::new(Vec::new())),
            })),
            holding_slug: "acme".to_owned(),
            id: "a1".to_owned(),
            section: None,
        }
    }

    fn has_text(texts: &[String], needle: &str) -> bool {
        texts.iter().any(|text| text.contains(needle))
    }

    #[test]
    fn assignment_record_renders_readable_course_material_with_manage_form() {
        let texts = render_texts(
            assignment_record_root,
            doc_fake(course("published"), None, true),
        );
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(has_text(&texts, "workbook.pdf"), "{texts:?}");
        assert!(has_text(&texts, "Ready"), "{texts:?}");
        assert!(
            has_text(&texts, "Document (PDF or image, up to 10 MB)"),
            "{texts:?}"
        );
        assert!(has_text(&texts, "Add document"), "{texts:?}");
        assert!(!has_text(&texts, "Completion certificate"), "{texts:?}");
    }

    #[test]
    fn assignment_record_hides_course_material_without_document_read() {
        let mut shown = course("published");
        shown.can_read_documents = false;
        shown.can_manage_documents = false;
        let texts = render_texts(assignment_record_root, doc_fake(shown, None, true));
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Course material"), "{texts:?}");
        assert!(!has_text(&texts, "workbook.pdf"), "{texts:?}");
    }

    #[test]
    fn assignment_record_falls_back_to_assignment_summary_without_detail() {
        let texts = render_texts(
            assignment_record_root,
            SectionProps {
                port: Wrap(Arc::new(SummaryFake)),
                holding_slug: "acme".to_owned(),
                id: "a1".to_owned(),
                section: None,
            },
        );
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(has_text(&texts, "Summary only"), "{texts:?}");
        assert!(!has_text(&texts, "Progress history"), "{texts:?}");
    }

    #[test]
    fn assignment_record_blocks_course_material_without_courses_history() {
        let texts = render_texts(
            assignment_record_root,
            doc_fake(
                course("published"),
                Some(hist(CAP_COURSES, false)),
                false,
            ),
        );
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(
            has_text(&texts, "does not include this Learning command"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "workbook.pdf"), "{texts:?}");
    }

    #[test]
    fn assignment_record_reads_course_material_without_manage_form_for_readers() {
        let mut shown = course("published");
        shown.can_manage_documents = false;
        let texts = render_texts(assignment_record_root, doc_fake(shown, None, true));
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(has_text(&texts, "workbook.pdf"), "{texts:?}");
        assert!(!has_text(&texts, "Add document"), "{texts:?}");
    }

    #[test]
    fn doc_target_version_follows_returned_page_over_stale_course() {
        let mut page = doc_page();
        assert_eq!(doc_target_version(Some(&page), 2), 2);
        page.items[0].expected_target_version = 7;
        assert_eq!(doc_target_version(Some(&page), 2), 7);
        assert_eq!(doc_target_version(None, 2), 2);
        page.items[0].expected_target_version = 0;
        assert_eq!(doc_target_version(Some(&page), 2), 2);
        assert_eq!(
            course_doc_target_at(Some(&course("published")), None, true, 7),
            Some(("c1".to_owned(), 7))
        );
        assert_eq!(
            course_doc_target_at(Some(&course("published")), None, true, 0),
            None
        );
    }

    fn doc_fake_versioned(
        id: &str,
    ) -> (SectionProps, Arc<std::sync::Mutex<Vec<i64>>>) {
        let versions = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut shown = detail("in_progress", "", true, false);
        shown.can_read_documents = false;
        shown.can_manage_documents = false;
        let mut page = doc_page();
        page.items[0].expected_target_version = 7;
        (
            SectionProps {
                port: Wrap(Arc::new(DocFake {
                    course: course("published"),
                    detail: shown,
                    page,
                    controls: None,
                    upload_ok: false,
                    versions: versions.clone(),
                    cert_page: DocumentPage { items: Vec::new() },
                    cert_versions: Arc::new(std::sync::Mutex::new(Vec::new())),
                })),
                holding_slug: "acme".to_owned(),
                id: id.to_owned(),
                section: None,
            },
            versions,
        )
    }

    fn course_record_root(props: SectionProps) -> Element {
        CourseRecord(props.port.0, props.holding_slug, props.id)
    }

    #[test]
    fn assignment_record_follows_returned_course_document_version() {
        let (props, versions) = doc_fake_versioned("a1");
        let texts = render_texts(assignment_record_root, props);
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(has_text(&texts, "workbook.pdf"), "{texts:?}");
        assert_eq!(*versions.lock().expect("versions lock"), vec![2, 7]);
    }

    #[test]
    fn course_record_follows_returned_course_document_version() {
        let (props, versions) = doc_fake_versioned("c1");
        let texts = render_texts(course_record_root, props);
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(has_text(&texts, "workbook.pdf"), "{texts:?}");
        assert_eq!(*versions.lock().expect("versions lock"), vec![2, 7]);
    }

    struct CourseCountFake {
        course: Course,
        gets: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl LearnPort for CourseCountFake {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            let course = self.course.clone();
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            self.gets
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let course = self.course.clone();
            Box::pin(async move { Ok(Some(course)) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[derive(Clone)]
    struct CourseSwitchProps {
        first: Wrap,
        second: Wrap,
        gate: Arc<std::sync::atomic::AtomicBool>,
    }

    impl PartialEq for CourseSwitchProps {
        fn eq(&self, other: &Self) -> bool {
            self.first == other.first
                && self.second == other.second
                && Arc::ptr_eq(&self.gate, &other.gate)
        }
    }

    fn course_switch_root(props: CourseSwitchProps) -> Element {
        if props.gate.load(std::sync::atomic::Ordering::Relaxed) {
            CourseRecord(props.second.0, "other".to_owned(), "c1".to_owned())
        } else {
            CourseRecord(props.first.0, "acme".to_owned(), "c1".to_owned())
        }
    }

    #[test]
    fn course_record_deep_link_selects_requested_course_once_per_company() {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        use std::sync::atomic::{AtomicBool, Ordering};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        fn settle(dom: &mut VirtualDom, out: &mut Vec<String>) {
            for _ in 0..48 {
                dom.process_events();
                collect(out, &dom.render_immediate_to_vec());
            }
        }
        let gets_first = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let gets_second = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut second_course = course("published");
        second_course.title = "Privacy".to_owned();
        let gate = Arc::new(AtomicBool::new(false));
        let mut dom = VirtualDom::new_with_props(
            course_switch_root,
            CourseSwitchProps {
                first: Wrap(Arc::new(CourseCountFake {
                    course: course("published"),
                    gets: gets_first.clone(),
                })),
                second: Wrap(Arc::new(CourseCountFake {
                    course: second_course,
                    gets: gets_second.clone(),
                })),
                gate: gate.clone(),
            },
        );
        let mut texts = Vec::new();
        collect(&mut texts, &dom.rebuild_to_vec());
        settle(&mut dom, &mut texts);
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert_eq!(gets_first.load(Ordering::SeqCst), 1);
        assert_eq!(gets_second.load(Ordering::SeqCst), 0);
        gate.store(true, Ordering::Relaxed);
        dom.mark_all_dirty();
        let mut switched = Vec::new();
        settle(&mut dom, &mut switched);
        assert!(has_text(&switched, "Privacy"), "{switched:?}");
        assert!(!has_text(&switched, "Safety basics"), "{switched:?}");
        assert_eq!(gets_second.load(Ordering::SeqCst), 1);
        assert_eq!(gets_first.load(Ordering::SeqCst), 1);
    }

    struct IdFake {
        course_gets: Arc<std::sync::Mutex<Vec<String>>>,
        assignment_gets: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl LearnPort for IdFake {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: Vec::new(),
                })
            })
        }

        fn get_course<'a>(&'a self, id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            self.course_gets
                .lock()
                .expect("course gets lock")
                .push(id.to_owned());
            let mut found = course("published");
            found.id = id.to_owned();
            found.title = format!("Course {id}");
            Box::pin(async move { Ok(Some(found)) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            self.assignment_gets
                .lock()
                .expect("assignment gets lock")
                .push(id.to_owned());
            let mut found = detail("assigned", "", true, false);
            found.assignment.id = id.to_owned();
            found.assignment.course_title = format!("Course {id}");
            Box::pin(async move { Ok(Some(found)) })
        }
    }

    #[derive(Clone)]
    struct IdSwitchProps {
        port: Wrap,
        gate: Arc<std::sync::atomic::AtomicBool>,
    }

    impl PartialEq for IdSwitchProps {
        fn eq(&self, other: &Self) -> bool {
            self.port == other.port && Arc::ptr_eq(&self.gate, &other.gate)
        }
    }

    fn course_id_switch_root(props: IdSwitchProps) -> Element {
        if props.gate.load(std::sync::atomic::Ordering::Relaxed) {
            CourseRecord(props.port.0, "acme".to_owned(), "c2".to_owned())
        } else {
            CourseRecord(props.port.0, "acme".to_owned(), "c1".to_owned())
        }
    }

    fn assignment_id_switch_root(props: IdSwitchProps) -> Element {
        if props.gate.load(std::sync::atomic::Ordering::Relaxed) {
            AssignmentRecord(props.port.0, "acme".to_owned(), "a2".to_owned())
        } else {
            AssignmentRecord(props.port.0, "acme".to_owned(), "a1".to_owned())
        }
    }

    #[test]
    fn course_record_id_switch_refetches_new_course() {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        use std::sync::atomic::{AtomicBool, Ordering};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        fn settle(dom: &mut VirtualDom, out: &mut Vec<String>) {
            for _ in 0..48 {
                dom.process_events();
                collect(out, &dom.render_immediate_to_vec());
            }
        }
        let course_gets = Arc::new(std::sync::Mutex::new(Vec::new()));
        let gate = Arc::new(AtomicBool::new(false));
        let mut dom = VirtualDom::new_with_props(
            course_id_switch_root,
            IdSwitchProps {
                port: Wrap(Arc::new(IdFake {
                    course_gets: course_gets.clone(),
                    assignment_gets: Arc::new(std::sync::Mutex::new(Vec::new())),
                })),
                gate: gate.clone(),
            },
        );
        let mut texts = Vec::new();
        collect(&mut texts, &dom.rebuild_to_vec());
        settle(&mut dom, &mut texts);
        assert!(has_text(&texts, "Course c1"), "{texts:?}");
        assert_eq!(
            *course_gets.lock().expect("course gets lock"),
            vec!["c1".to_owned()]
        );
        gate.store(true, Ordering::Relaxed);
        dom.mark_all_dirty();
        let mut switched = Vec::new();
        settle(&mut dom, &mut switched);
        assert!(has_text(&switched, "Course c2"), "{switched:?}");
        assert!(!has_text(&switched, "Course c1"), "{switched:?}");
        let gets = course_gets.lock().expect("course gets lock");
        assert!(
            gets.len() >= 2 && gets[0] == "c1" && gets[1..].iter().all(|get| get == "c2"),
            "{gets:?}"
        );
    }

    #[test]
    fn assignment_record_id_switch_refetches_new_assignment() {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        use std::sync::atomic::{AtomicBool, Ordering};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        fn settle(dom: &mut VirtualDom, out: &mut Vec<String>) {
            for _ in 0..48 {
                dom.process_events();
                collect(out, &dom.render_immediate_to_vec());
            }
        }
        let assignment_gets = Arc::new(std::sync::Mutex::new(Vec::new()));
        let gate = Arc::new(AtomicBool::new(false));
        let mut dom = VirtualDom::new_with_props(
            assignment_id_switch_root,
            IdSwitchProps {
                port: Wrap(Arc::new(IdFake {
                    course_gets: Arc::new(std::sync::Mutex::new(Vec::new())),
                    assignment_gets: assignment_gets.clone(),
                })),
                gate: gate.clone(),
            },
        );
        let mut texts = Vec::new();
        collect(&mut texts, &dom.rebuild_to_vec());
        settle(&mut dom, &mut texts);
        assert!(has_text(&texts, "Course a1"), "{texts:?}");
        assert_eq!(
            *assignment_gets.lock().expect("assignment gets lock"),
            vec!["a1".to_owned()]
        );
        gate.store(true, Ordering::Relaxed);
        dom.mark_all_dirty();
        let mut switched = Vec::new();
        settle(&mut dom, &mut switched);
        assert!(has_text(&switched, "Course a2"), "{switched:?}");
        assert!(!has_text(&switched, "Course a1"), "{switched:?}");
        let gets = assignment_gets.lock().expect("assignment gets lock");
        assert!(
            gets.len() >= 2 && gets[0] == "a1" && gets[1..].iter().all(|get| get == "a2"),
            "{gets:?}"
        );
    }

    #[test]
    fn certificate_doc_target_at_follows_returned_version() {
        let shown = detail("completed", "", true, false);
        assert_eq!(
            certificate_doc_target_at(&shown, None, true, 9),
            Some(("a1".to_owned(), 9))
        );
        assert_eq!(certificate_doc_target_at(&shown, None, true, 0), None);
        assert_eq!(certificate_doc_target_at(&shown, None, false, 9), None);
        let denied = hist(CAP_CERTIFICATES, false);
        assert_eq!(
            certificate_doc_target_at(&shown, Some(&denied), true, 9),
            None
        );
    }

    fn doc_fake_cert_versioned() -> (SectionProps, Arc<std::sync::Mutex<Vec<i64>>>) {
        let cert_versions = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut shown_course = course("published");
        shown_course.can_read_documents = false;
        shown_course.can_manage_documents = false;
        let mut page = doc_page();
        page.items[0].expected_target_version = 9;
        page.items[0].links[0].filename = "certificate.pdf".to_owned();
        (
            SectionProps {
                port: Wrap(Arc::new(DocFake {
                    course: shown_course,
                    detail: detail("completed", "All staff", true, false),
                    page: doc_page(),
                    controls: None,
                    upload_ok: false,
                    versions: Arc::new(std::sync::Mutex::new(Vec::new())),
                    cert_page: page,
                    cert_versions: cert_versions.clone(),
                })),
                holding_slug: "acme".to_owned(),
                id: "a1".to_owned(),
                section: None,
            },
            cert_versions,
        )
    }

    #[test]
    fn assignment_record_follows_returned_certificate_document_version() {
        let (props, versions) = doc_fake_cert_versioned();
        let texts = render_texts(assignment_record_root, props);
        assert!(has_text(&texts, "Completion certificate"), "{texts:?}");
        assert!(has_text(&texts, "certificate.pdf"), "{texts:?}");
        assert!(!has_text(&texts, "Course material"), "{texts:?}");
        assert_eq!(
            *versions.lock().expect("cert versions lock"),
            vec![2, 9]
        );
    }

    fn held_docs_root(props: SectionProps) -> Element {
        let port = props.port.0.clone();
        documents_block(
            "Course material",
            None,
            false,
            false,
            None,
            Callback::new(|_: ()| {}),
            Some(DocumentManageView {
                input_id: "lrn-held-doc-file".to_owned(),
                available: true,
                file_name: Some("workbook.pdf · 2048 bytes".to_owned()),
                pick_error: None,
                busy: false,
                held: true,
                stale: false,
                saved: false,
                bindable_set: None,
                error: None,
                handlers: DocumentManageHandlers {
                    pick: Callback::new(|_| {}),
                    submit: Callback::new(|_: ()| {}),
                    bind: Callback::new(|_| {}),
                    retry: Callback::new(|_: ()| {}),
                    dismiss: Callback::new(|_: ()| {}),
                },
            }),
            &port,
        )
    }

    #[test]
    fn learn_index_opens_courses_landing() {
        let (port, _) = count_port();
        let texts = render_texts(learn_index_root, section_props(port, None));
        assert!(has_text(&texts, "Courses"), "{texts:?}");
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Learn home"), "{texts:?}");
    }

    #[test]
    fn learn_index_unauthorized_shows_sign_in_denial() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexDenyPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "Loading course options"), "{texts:?}");
    }

    #[test]
    fn learn_index_access_denied_shows_sign_in_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexAccessDenyPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "No courses yet"), "{texts:?}");
    }

    #[test]
    fn learn_index_both_denied_shows_single_sign_in_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexBothDenyPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "No courses yet"), "{texts:?}");
    }

    #[test]
    fn learn_index_package_required_shows_package_denial_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexPackagePort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(
            has_text(&texts, "does not include this Learning command"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "No courses yet"), "{texts:?}");
    }

    #[test]
    fn learn_index_access_failure_shows_error_without_create_loading() {
        let (port, _) = count_port();
        let texts = render_texts(learn_index_root, section_props(port, None));
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(
            has_text(&texts, "Learning workspace access is not available"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Loading course options"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
    }

    #[test]
    fn learn_index_purchases_failure_shows_error_without_package_denial() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexPurchasesFailPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(
            has_text(&texts, "purchase controls unavailable"),
            "{texts:?}"
        );
        assert!(
            !has_text(&texts, "does not include this Learning command"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "Loading course options"), "{texts:?}");
    }

    #[test]
    fn course_record_section_denied_hides_enrollment_progress() {
        let props = SectionProps {
            port: Wrap(Arc::new(DenyCoursePort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(course_section_root, props);
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Enrollment progress"), "{texts:?}");
        assert!(!has_text(&texts, "No enrollments for this course yet"), "{texts:?}");
        assert!(!has_text(&texts, "Loading enrollment progress"), "{texts:?}");
    }

    #[test]
    fn learn_home_purchases_failure_shows_error_without_package_denial() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexPurchasesFailPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_home_root, props);
        assert!(
            has_text(&texts, "purchase controls unavailable"),
            "{texts:?}"
        );
        assert!(
            !has_text(&texts, "does not include this Learning command"),
            "{texts:?}"
        );
    }

    #[test]
    fn held_document_action_offers_retry_without_dismiss() {
        let (port, _) = count_port();
        let texts = render_texts(held_docs_root, section_props(port, None));
        assert!(
            has_text(&texts, "Retry submitted document action"),
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text == "Dismiss"), "{texts:?}");
    }

    #[test]
    fn submit_busy_blocks_rapid_second_activation() {
        assert!(submit_busy(true));
        assert!(!submit_busy(false));
    }

    #[derive(Clone, PartialEq)]
    struct RoleProps {
        valid_input: bool,
        notice_access_changed: bool,
        holding_routing: bool,
        audience: String,
        company_id: String,
        target: String,
        product_label: String,
        th: bool,
        choices: Option<Result<WorkRoleChoices, LearnError>>,
    }

    fn role_root(props: RoleProps) -> Element {
        ChooseWorkRole(
            props.valid_input,
            props.notice_access_changed,
            props.holding_routing,
            props.audience,
            props.company_id,
            props.target,
            props.product_label,
            props.th,
            props.choices,
        )
    }

    fn role_choices(target: Option<String>) -> WorkRoleChoices {
        WorkRoleChoices {
            company_name: "Acme Co".to_owned(),
            revision: 7,
            selected_id: None,
            target,
            options: vec![WorkRoleOption {
                assignment_id: "asg-1".to_owned(),
                assignment_version: 3,
                label: "Holding owner".to_owned(),
                purchase_purpose: "history".to_owned(),
                source_record: false,
            }],
        }
    }

    fn role_props(choices: Option<Result<WorkRoleChoices, LearnError>>) -> RoleProps {
        RoleProps {
            valid_input: true,
            notice_access_changed: false,
            holding_routing: true,
            audience: "learn".to_owned(),
            company_id: "co1".to_owned(),
            target: "/holdings/acme/learn".to_owned(),
            product_label: "Learn".to_owned(),
            th: false,
            choices,
        }
    }

    #[test]
    fn choose_work_role_ready_lists_versioned_choice() {
        let texts = render_texts(
            role_root,
            role_props(Some(Ok(role_choices(None)))),
        );
        assert!(has_text(&texts, "Choose a work role"), "{texts:?}");
        assert!(has_text(&texts, "Acme Co"), "{texts:?}");
        assert!(has_text(&texts, "Holding owner"), "{texts:?}");
        assert!(has_text(&texts, "History only"), "{texts:?}");
        assert!(has_text(&texts, "Use this role"), "{texts:?}");
        assert!(has_text(&texts, "/launch?app=learn"), "{texts:?}");
        assert!(has_text(&texts, "asg-1"), "{texts:?}");
        assert!(has_text(&texts, "companyId"), "{texts:?}");
        assert!(has_text(&texts, "co1"), "{texts:?}");
    }

    #[test]
    fn choose_work_role_unauthorized_grants_no_surface() {
        let texts = render_texts(
            role_root,
            role_props(Some(Err(LearnError::Unauthorized))),
        );
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Holding owner"), "{texts:?}");
        assert!(!has_text(&texts, "Use this role"), "{texts:?}");
    }

    #[test]
    fn choose_work_role_lookup_failure_grants_no_surface() {
        for error in [LearnError::NotFound, LearnError::PackageRequired] {
            let texts = render_texts(role_root, role_props(Some(Err(error))));
            assert!(
                has_text(&texts, "No current role and package can open this page"),
                "{texts:?}"
            );
            assert!(!has_text(&texts, "Use this role"), "{texts:?}");
        }
        let texts = render_texts(
            role_root,
            role_props(Some(Err(LearnError::Unavailable(
                "lookup down".to_owned(),
            )))),
        );
        assert!(has_text(&texts, "lookup down"), "{texts:?}");
        assert!(!has_text(&texts, "Use this role"), "{texts:?}");
    }

    #[test]
    fn choose_work_role_denies_invalid_input() {
        let mut props = role_props(Some(Ok(role_choices(None))));
        props.valid_input = false;
        let texts = render_texts(role_root, props);
        assert!(has_text(&texts, "That record was not found."), "{texts:?}");
        assert!(!has_text(&texts, "Holding owner"), "{texts:?}");
    }

    #[test]
    fn choose_work_role_live_target_redirects_unless_access_changed() {
        let texts = render_texts(
            role_root,
            role_props(Some(Ok(role_choices(Some(
                "/holdings/acme/learn".to_owned(),
            ))))),
        );
        assert!(has_text(&texts, "companyId=co1"), "{texts:?}");
        assert!(!has_text(&texts, "Use this role"), "{texts:?}");
        let mut props = role_props(Some(Ok(role_choices(Some(
            "/holdings/acme/learn".to_owned(),
        )))));
        props.notice_access_changed = true;
        let texts = render_texts(role_root, props);
        assert!(
            has_text(&texts, "Your access or selected role changed"),
            "{texts:?}"
        );
        assert!(has_text(&texts, "Use this role"), "{texts:?}");
    }

    #[test]
    fn work_role_access_label_follows_purpose() {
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
        assert_eq!(work_role_launch_action(false, "learn"), "/launch");
        assert_eq!(
            work_role_launch_action(true, "learn"),
            "/launch?app=learn"
        );
    }
}
