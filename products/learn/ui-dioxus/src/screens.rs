use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Assignment, AssignmentAction, AssignmentChange, AssignmentDetail, AssignmentPage,
    AssignmentRequest, BenefitConsumption, BenefitReceipt, CertificateRevocation, Course,
    CourseAction, CourseChange, CoursePage, CourseRequest, EligibilityCertificate,
    EligibilityFacts, EligibilityQuery, ExecutiveMetricKind, ExecutiveMetricQuery, LearnError,
    LearnPort, MetricBreakdown, MetricPage, Person, WorkspaceAccess,
};

const CSS: &str = include_str!("learn.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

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
        LearnError::NotFound => "That record was not found.".to_owned(),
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
            score_sum += bps;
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

pub fn actions_for(detail: &AssignmentDetail) -> Vec<AssignmentAction> {
    if !detail.can_write || detail.version < 1 {
        return Vec::new();
    }
    let state = detail.assignment.state.as_str();
    let own = !detail.actor_id.is_empty()
        && detail.learner_id == detail.actor_id
        && detail.learner_eligible;
    let mut out = Vec::new();
    if own && AssignmentAction::Start.allows(state) {
        out.push(AssignmentAction::Start);
    }
    if own && AssignmentAction::Complete.allows(state) {
        out.push(AssignmentAction::Complete);
    }
    if detail.can_review && AssignmentAction::Waive.allows(state) {
        out.push(AssignmentAction::Waive);
    }
    if detail.can_review && AssignmentAction::Cancel.allows(state) {
        out.push(AssignmentAction::Cancel);
    }
    out
}

pub fn effective_pick(detail: &AssignmentDetail, pick: AssignmentAction) -> AssignmentAction {
    let allowed = actions_for(detail);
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

pub fn change_ok(
    action: AssignmentAction,
    attendance: &str,
    score: &str,
    evidence: &str,
    reason: &str,
) -> bool {
    if !(3..=3000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action != AssignmentAction::Complete {
        return true;
    }
    matches!(attendance, "attended" | "absent")
        && score_bps_of(score).is_some()
        && (3..=3000).contains(&evidence.trim().chars().count())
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

pub fn plan_draft(
    current: &Option<ChangeDraft>,
    detail: &AssignmentDetail,
    action: AssignmentAction,
    attendance: &str,
    score: &str,
    evidence: &str,
    reason: &str,
) -> Option<ChangeDraft> {
    if !change_ok(action, attendance, score, evidence, reason)
        || !actions_for(detail).contains(&action)
    {
        return None;
    }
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

pub fn benefit_code_of(detail: &AssignmentDetail) -> Option<String> {
    if let Some(code) = detail
        .benefit_code
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(code.to_owned());
    }
    if let Some(handoff) = &detail.handoff {
        let code = handoff.eligibility_code.trim();
        if !code.is_empty() {
            return Some(code.to_owned());
        }
    }
    detail.certificate.as_ref().and_then(|certificate| {
        let code = certificate.eligibility_code.trim();
        if code.is_empty() {
            None
        } else {
            Some(code.to_owned())
        }
    })
}

pub fn can_check_eligibility(detail: &AssignmentDetail) -> bool {
    detail.version >= 1
        && !detail.learner_id.trim().is_empty()
        && benefit_code_of(detail).is_some()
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

pub fn metric_lines(page: &MetricPage) -> Vec<String> {
    page.rows
        .iter()
        .map(|row| format!("{}: {}", row.label, row.value))
        .collect()
}

pub fn can_enroll(course: &Course, access: &WorkspaceAccess) -> bool {
    access.can_write
        && access.can_review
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
    access.can_write && !access.actor_id.trim().is_empty()
}

pub fn course_actions_for(course: &Course, access: &WorkspaceAccess) -> Vec<CourseAction> {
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
        .filter(|action| action.allows(&course.state))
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

fn enrollment_detail(detail: &AssignmentDetail) -> Element {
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
                p { class: "lrn-muted", "Benefit handoff {handoff.status} · {handoff.eligibility_code}" }
            }
            if let Some(code) = &detail.benefit_code {
                p { class: "lrn-muted", "Benefit continuation available · {code}" }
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

#[allow(clippy::too_many_arguments)]
fn enrollment_actions(
    detail: &AssignmentDetail,
    pick: AssignmentAction,
    attendance: &str,
    score: &str,
    evidence: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&AssignmentDetail>,
    error: Option<&LearnError>,
    h: ActionHandlers,
) -> Element {
    let actions = actions_for(detail);
    let ready_ok =
        change_ok(pick, attendance, score, evidence, reason) && actions.contains(&pick);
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
                    p { class: "lrn-muted", "{empty_text(detail)}" }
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
                                    oninput: move |event| h.score.call(event.value()),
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
                            disabled: saving || !ready_ok,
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
                {fail_block(error, h.retry)}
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
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&AssignmentDetail>,
    error: Option<&LearnError>,
    h: RevokeHandlers,
) -> Element {
    let show = match &detail.certificate {
        Some(cert) => cert.revocation_id.is_empty() || saved.is_some(),
        None => false,
    };
    let ready = revoke_ok(reason) && can_revoke(detail);
    let revocable = can_revoke(detail);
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
                                disabled: saving || !ready,
                                onclick: move |_| h.submit.call(()),
                                if saving { "Revoking…" } else { "Revoke certificate" }
                            }
                            if saving {
                                span { class: "lrn-muted", role: "status", "Revoking…" }
                            }
                        }
                    }
                    if !revocable {
                        p { class: "lrn-muted", "Only a reviewer with write access can revoke this certificate." }
                    }
                }
                if let Some(error) = error {
                    {fail_block(error, h.retry)}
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
    date: &str,
    election: &str,
    checking: bool,
    facts: Option<&EligibilityFacts>,
    missing: bool,
    consuming: bool,
    locked: bool,
    saved: Option<&BenefitReceipt>,
    check_error: Option<&LearnError>,
    consume_error: Option<&LearnError>,
    h: BenefitHandlers,
) -> Element {
    let code = benefit_code_of(detail).unwrap_or_default();
    let checkable = can_check_eligibility(detail);
    let ready = checkable && eligibility_ok(date);
    let eligible = facts.is_some_and(|value| value.eligible);
    let consumable = can_consume(detail, facts, date, election);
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
                    if code.is_empty() {
                        p { class: "lrn-muted", "No benefit continuation code is available for this enrollment yet." }
                    }
                    if !code.is_empty() {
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
                    if detail.can_write {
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
                                disabled: consuming || checking || !consumable,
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
                }
                if facts.is_some() && !eligible {
                    p { class: "lrn-muted", "Recording unlocks after a check shows this learner is eligible on the entered date." }
                }
                if let Some(error) = consume_error {
                    {fail_block(error, h.retry_consume)}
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
    learner: &str,
    due: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Assignment>,
    error: Option<&LearnError>,
    h: EnrollHandlers,
) -> Element {
    let enrollable = match access {
        Some(value) => can_enroll(course, value),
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
                                disabled: saving || !ready,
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
                {fail_block(error, h.retry)}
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
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Course>,
    error: Option<&LearnError>,
    h: CourseCreateHandlers,
) -> Element {
    let createable = match access {
        Some(value) => can_create_course(value),
        None => false,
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
                        p { class: "lrn-muted", "Only a user with write access can create courses." }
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
                                disabled: saving || !ready,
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
                {fail_block(error, h.retry)}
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
    pick: CourseAction,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Course>,
    error: Option<&LearnError>,
    h: CourseReviewHandlers,
) -> Element {
    let actions = match access {
        Some(value) => course_actions_for(course, value),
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
                                disabled: saving || !ready,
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
                {fail_block(error, h.retry)}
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
pub fn LearnHome(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let courses = use_resource(move || {
        let p = first.clone();
        async move { p.list_courses().await }
    });
    let mut mine = use_signal(|| false);
    let second = port.clone();
    let assignments = use_resource(move || {
        let p = second.clone();
        async move {
            let flag = mine.read().clone();
            p.list_assignments_personal(flag).await
        }
    });
    let mut metric_from = use_signal(String::new);
    let mut metric_to = use_signal(String::new);
    let mut completions_plan = use_signal(|| None::<ExecutiveMetricQuery>);
    let mut overdue_plan = use_signal(|| None::<ExecutiveMetricQuery>);
    let mut metric_hint = use_signal(|| None::<String>);
    let third = port.clone();
    let completions_read = use_resource(move || {
        let p = third.clone();
        async move {
            let current = completions_plan.read().clone();
            match current {
                Some(want) => p.get_executive_metric(&want).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let overdue_read = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = overdue_plan.read().clone();
            match current {
                Some(want) => p.get_executive_metric(&want).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_courses = courses.read();
    let (course_value, course_caption) = tile(view((*got_courses).as_ref()), |page: &CoursePage| {
        page.items.len()
    });
    let got_assignments = assignments.read();
    let (assign_value, assign_caption) =
        tile(view((*got_assignments).as_ref()), |page: &AssignmentPage| {
            page.items.len()
        });
    let (progress, progress_error) = match view((*got_assignments).as_ref()) {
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
    let upcoming = match view((*got_assignments).as_ref()) {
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
    let course_error = match view((*got_courses).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let metric_from_now = metric_from.read().clone();
    let metric_to_now = metric_to.read().clone();
    let metric_hint_now = metric_hint.read().clone();
    let got_completions = completions_read.read();
    let completions_page = match view((*got_completions).as_ref()) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let completions_error = match view((*got_completions).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let completions_loading =
        completions_plan.read().is_some() && (*got_completions).is_none();
    let got_overdue = overdue_read.read();
    let overdue_page = match view((*got_overdue).as_ref()) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let overdue_error = match view((*got_overdue).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let overdue_loading = overdue_plan.read().is_some() && (*got_overdue).is_none();
    let load_completions = {
        let from_now = metric_from_now.clone();
        let to_now = metric_to_now.clone();
        let mut plan_for_load = completions_plan;
        let mut hint_for_load = metric_hint;
        let read_for_load = completions_read;
        Callback::new(move |_: ()| {
            let Some(planned) = plan_metric(
                &plan_for_load.read().clone(),
                ExecutiveMetricKind::Completions,
                MetricBreakdown::Month,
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
        let mut plan_for_load = overdue_plan;
        let read_for_load = overdue_read;
        Callback::new(move |_: ()| {
            let Some(planned) = plan_metric(
                &plan_for_load.read().clone(),
                ExecutiveMetricKind::OverdueRequired,
                MetricBreakdown::Default,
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
                p { class: "lrn-muted", "Completions by month and overdue required learning for this workspace. Reading these figures records nothing." }
                h3 { class: "lrn-h3", "Completions by month" }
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
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: completions_loading,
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
                h3 { class: "lrn-h3", "Overdue required learning" }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: overdue_loading,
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
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CourseList(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_courses().await }
    });
    let mut picked = use_signal(|| None::<String>);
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
    let mut review_pick = use_signal(|| CourseAction::Publish);
    let mut review_reason = use_signal(String::new);
    let mut review_draft = use_signal(|| None::<CourseChangeDraft>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_course(&id).await,
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let enroll = use_resource(move || {
        let p = third.clone();
        async move { p.list_assignments().await }
    });
    let fourth = port.clone();
    let access = use_resource(move || {
        let p = fourth.clone();
        async move { p.get_workspace_access().await }
    });
    let fifth = port.clone();
    let enroll_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = enroll_draft.read().clone();
            match current {
                Some(want) => p.create_assignment(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let sixth = port.clone();
    let create_write = use_resource(move || {
        let p = sixth.clone();
        async move {
            let current = create_draft.read().clone();
            match current {
                Some(want) => p.create_course(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let seventh = port.clone();
    let review_write = use_resource(move || {
        let p = seventh.clone();
        async move {
            let current = review_draft.read().clone();
            match current {
                Some(want) => {
                    p.change_course(&want.course_id, &want.change, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (course_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_enroll = enroll.read();
    let (enroll_items, enroll_error) = match view((*got_enroll).as_ref()) {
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
    let got_access = access.read();
    let shown_access = match view((*got_access).as_ref()) {
        View::Ready(value) => Some(value.clone()),
        _ => None,
    };
    let shown_course = match view((*got_record).as_ref()) {
        View::Ready(Some(course)) => Some(course.clone()),
        _ => None,
    };
    let got_enroll_write = enroll_write.read();
    let saved_assignment = match view((*got_enroll_write).as_ref()) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let enroll_fail = match view((*got_enroll_write).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let enroll_saving = enroll_draft.read().is_some() && (*got_enroll_write).is_none();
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
            let learner_for_submit = learner_now.clone();
            let due_for_submit = due_now.clone();
            let reason_for_submit = enroll_reason_now.clone();
            let error_for_submit = enroll_fail.clone();
            let write_for_submit = enroll_write;
            let mut draft_for_submit = enroll_draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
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
                let Some(planned) = plan_enroll(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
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
            let write_for_retry = enroll_write;
            Callback::new(move |_: ()| {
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
    let saved_review = match view((*got_review_write).as_ref()) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let review_fail = match view((*got_review_write).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_saving = review_draft.read().is_some() && (*got_review_write).is_none();
    let review_reason_now = review_reason.read().clone();
    let review_actions_now = match (&shown_course, &shown_access) {
        (Some(course), Some(value)) => course_actions_for(course, value),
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
            let pick_for_submit = review_pick_now;
            let reason_for_submit = review_reason_now.clone();
            let error_for_submit = review_fail.clone();
            let write_for_submit = review_write;
            let mut draft_for_submit = review_draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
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
                let Some(planned) = plan_course_change(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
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
            let write_for_retry = review_write;
            Callback::new(move |_: ()| {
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
    let saved_course = match view((*got_create_write).as_ref()) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let create_fail = match view((*got_create_write).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let create_saving = create_draft.read().is_some() && (*got_create_write).is_none();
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
            let title_for_submit = create_title_now.clone();
            let description_for_submit = create_description_now.clone();
            let provider_for_submit = create_provider_now.clone();
            let duration_for_submit = create_duration_now.clone();
            let required_for_submit = create_required_now.clone();
            let error_for_submit = create_fail.clone();
            let write_for_submit = create_write;
            let mut draft_for_submit = create_draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(value) = access_for_submit.clone() else {
                    return;
                };
                let Some(planned) = plan_create_course(
                    &draft_for_submit.read().clone(),
                    &value,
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
            let write_for_retry = create_write;
            Callback::new(move |_: ()| {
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
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Courses", &holding_slug)}
            section { class: "lrn-card", aria_label: "Courses",
                h2 { class: "lrn-h2", "Courses" }
                if waiting {
                    p { class: "lrn-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No courses yet" }
                        p { class: "lrn-muted", "New courses will appear here as soon as they arrive." }
                    }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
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
                {course_create_block(shown_access.as_ref(), &create_title_now, &create_description_now, &create_provider_now, &create_duration_now, &create_required_now, create_saving, replay_held(&create_draft.read().clone(), create_fail.as_ref()), saved_course.as_ref(), create_fail.as_ref(), create_handlers)}
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Course record",
                    h2 { class: "lrn-h2", "Course {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(course)) => rsx! {
                            {course_detail(course)}
                            {course_review_block(course, shown_access.as_ref(), review_pick_now, &review_reason_now, review_saving, replay_held(&review_draft.read().clone(), review_fail.as_ref()), saved_review.as_ref(), review_fail.as_ref(), review_handlers)}
                            {enroll_block(course, shown_access.as_ref(), &learner_now, &due_now, &enroll_reason_now, enroll_saving, replay_held(&enroll_draft.read().clone(), enroll_fail.as_ref()), saved_assignment.as_ref(), enroll_fail.as_ref(), enroll_handlers)}
                        },
                        View::Ready(None) => not_found("Course not found"),
                    }
                    if enroll_waiting {
                        p { class: "lrn-muted", "Loading enrollment progress…" }
                    }
                    if let Some(error) = &enroll_error {
                        {fail_block(error, retry_enroll)}
                    }
                    if !enroll_waiting && enroll_error.is_none() {
                        {course_progress_block(&enroll_items, id)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CourseRecord(port: Arc<dyn LearnPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_course(&want).await }
    });
    let second = port.clone();
    let enroll = use_resource(move || {
        let p = second.clone();
        async move { p.list_assignments().await }
    });
    let mut enroll_learner = use_signal(String::new);
    let mut enroll_due = use_signal(String::new);
    let mut enroll_reason = use_signal(String::new);
    let mut enroll_draft = use_signal(|| None::<EnrollDraft>);
    let mut review_pick = use_signal(|| CourseAction::Publish);
    let mut review_reason = use_signal(String::new);
    let mut review_draft = use_signal(|| None::<CourseChangeDraft>);
    let third = port.clone();
    let access = use_resource(move || {
        let p = third.clone();
        async move { p.get_workspace_access().await }
    });
    let fourth = port.clone();
    let enroll_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = enroll_draft.read().clone();
            match current {
                Some(want) => p.create_assignment(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let review_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = review_draft.read().clone();
            match current {
                Some(want) => {
                    p.change_course(&want.course_id, &want.change, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_enroll = enroll.read();
    let (enroll_items, enroll_error) = match view((*got_enroll).as_ref()) {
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
    let shown_access = match view((*got_access).as_ref()) {
        View::Ready(value) => Some(value.clone()),
        _ => None,
    };
    let shown_course = match view((*got).as_ref()) {
        View::Ready(Some(course)) => Some(course.clone()),
        _ => None,
    };
    let got_enroll_write = enroll_write.read();
    let saved_assignment = match view((*got_enroll_write).as_ref()) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let enroll_fail = match view((*got_enroll_write).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let enroll_saving = enroll_draft.read().is_some() && (*got_enroll_write).is_none();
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
            let learner_for_submit = learner_now.clone();
            let due_for_submit = due_now.clone();
            let reason_for_submit = enroll_reason_now.clone();
            let error_for_submit = enroll_fail.clone();
            let write_for_submit = enroll_write;
            let mut draft_for_submit = enroll_draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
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
                let Some(planned) = plan_enroll(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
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
            let write_for_retry = enroll_write;
            Callback::new(move |_: ()| {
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
    let saved_review = match view((*got_review_write).as_ref()) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let review_fail = match view((*got_review_write).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_saving = review_draft.read().is_some() && (*got_review_write).is_none();
    let review_reason_now = review_reason.read().clone();
    let review_actions_now = match (&shown_course, &shown_access) {
        (Some(course), Some(value)) => course_actions_for(course, value),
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
            let pick_for_submit = review_pick_now;
            let reason_for_submit = review_reason_now.clone();
            let error_for_submit = review_fail.clone();
            let write_for_submit = review_write;
            let mut draft_for_submit = review_draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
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
                let Some(planned) = plan_course_change(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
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
            let write_for_retry = review_write;
            Callback::new(move |_: ()| {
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
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Course", &holding_slug)}
            section { class: "lrn-card", aria_label: "Course record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(course)) => rsx! {
                            {course_detail(course)}
                            {course_review_block(course, shown_access.as_ref(), review_pick_now, &review_reason_now, review_saving, replay_held(&review_draft.read().clone(), review_fail.as_ref()), saved_review.as_ref(), review_fail.as_ref(), review_handlers)}
                            {enroll_block(course, shown_access.as_ref(), &learner_now, &due_now, &enroll_reason_now, enroll_saving, replay_held(&enroll_draft.read().clone(), enroll_fail.as_ref()), saved_assignment.as_ref(), enroll_fail.as_ref(), enroll_handlers)}
                        },
                    View::Ready(None) => not_found("Course not found"),
                }
                if enroll_waiting {
                    p { class: "lrn-muted", "Loading enrollment progress…" }
                }
                if let Some(error) = &enroll_error {
                    {fail_block(error, retry_enroll)}
                }
                if !enroll_waiting && enroll_error.is_none() {
                    {course_progress_block(&enroll_items, &id)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentList(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_assignments().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut filter = use_signal(|| None::<String>);
    let mut action_pick = use_signal(|| AssignmentAction::Start);
    let mut attendance = use_signal(|| "attended".to_owned());
    let mut score_text_in = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut draft = use_signal(|| None::<ChangeDraft>);
    let mut revoke_reason = use_signal(String::new);
    let mut revoke_draft = use_signal(|| None::<RevokeDraft>);
    let mut benefit_date = use_signal(String::new);
    let mut benefit_election = use_signal(String::new);
    let mut eligibility_draft = use_signal(|| None::<EligibilityQuery>);
    let mut benefit_draft = use_signal(|| None::<ConsumeDraft>);
    let fourth = port.clone();
    let write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .change_assignment(&want.id, &want.change, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let revoke_write = use_resource(move || {
        let p = fifth.clone();
        async move {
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
        }
    });
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_assignment_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let sixth = port.clone();
    let eligibility_read = use_resource(move || {
        let p = sixth.clone();
        async move {
            let current = eligibility_draft.read().clone();
            match current {
                Some(want) => p.get_eligibility_facts(&want).await,
                None => Ok(None),
            }
        }
    });
    let seventh = port.clone();
    let benefit_write = use_resource(move || {
        let p = seventh.clone();
        async move {
            let current = benefit_draft.read().clone();
            match current {
                Some(want) => p.consume_benefit(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (items, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let active_filter = filter.read().clone();
    let states = states_of(&items);
    let rows = filter_assignments(&items, active_filter.as_deref())
        .iter()
        .map(assignment_row)
        .collect::<Vec<Row>>();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_write = write.read();
    let saved_detail = match view((*got_write).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let write_error = match view((*got_write).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_write).is_none();
    let got_revoke = revoke_write.read();
    let revoke_saved = match view((*got_revoke).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let revoke_error = match view((*got_revoke).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let revoke_saving = revoke_draft.read().is_some() && (*got_revoke).is_none();
    let revoke_reason_now = revoke_reason.read().clone();
    let shown_detail = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let act_now = match &shown_detail {
        Some(detail) => effective_pick(detail, action_pick.read().clone()),
        None => action_pick.read().clone(),
    };
    let attendance_now = attendance.read().clone();
    let score_now = score_text_in.read().clone();
    let evidence_now = evidence_text.read().clone();
    let reason_now = reason.read().clone();
    let refresh_both = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        draft.set(None);
        reason.set(String::new());
        score_text_in.set(String::new());
        evidence_text.set(String::new());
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
    let retry_write = Callback::new(move |_: ()| {
        let mut r = write;
        r.restart();
    });
    let handlers = ActionHandlers {
        pick: Callback::new(move |act: AssignmentAction| action_pick.set(act)),
        attendance: Callback::new(move |value: String| attendance.set(value)),
        score: Callback::new(move |value: String| score_text_in.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let shown_for_submit = shown_detail.clone();
            let att_for_submit = attendance_now.clone();
            let score_for_submit = score_now.clone();
            let evidence_for_submit = evidence_now.clone();
            let reason_for_submit = reason_now.clone();
            let error_for_submit = write_error.clone();
            let write_for_submit = write;
            let mut draft_for_submit = draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_submit.clone() else {
                    return;
                };
                let Some(planned) = plan_draft(
                    &draft_for_submit.read().clone(),
                    &detail,
                    act_now,
                    &att_for_submit,
                    &score_for_submit,
                    &evidence_for_submit,
                    &reason_for_submit,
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
            Callback::new(move |_: ()| {
                draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let revoke_refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        draft.set(None);
        reason.set(String::new());
        score_text_in.set(String::new());
        evidence_text.set(String::new());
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
            let reason_for_revoke = revoke_reason_now.clone();
            let error_for_revoke = revoke_error.clone();
            let revoke_write_for_submit = revoke_write;
            let mut revoke_draft_for_submit = revoke_draft;
            Callback::new(move |_: ()| {
                if replay_held(&revoke_draft_for_submit.read().clone(), error_for_revoke.as_ref()) {
                    let mut r = revoke_write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_revoke.clone() else {
                    return;
                };
                let Some(planned) = plan_revoke(
                    &revoke_draft_for_submit.read().clone(),
                    &detail,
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
            let revoke_write_for_retry = revoke_write;
            Callback::new(move |_: ()| {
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
    let shown_facts = match view((*got_eligibility).as_ref()) {
        View::Ready(Some(facts)) => Some(facts.clone()),
        _ => None,
    };
    let facts_missing = matches!(view((*got_eligibility).as_ref()), View::Ready(None))
        && eligibility_draft.read().is_some();
    let check_error = match view((*got_eligibility).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let checking = eligibility_draft.read().is_some() && (*got_eligibility).is_none();
    let got_benefit = benefit_write.read();
    let saved_receipt = match view((*got_benefit).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let benefit_error = match view((*got_benefit).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let consuming = benefit_draft.read().is_some() && (*got_benefit).is_none();
    let benefit_date_now = benefit_date.read().clone();
    let benefit_election_now = benefit_election.read().clone();
    let benefit_handlers = BenefitHandlers {
        date: Callback::new(move |value: String| benefit_date.set(value)),
        election: Callback::new(move |value: String| benefit_election.set(value)),
        check: {
            let shown_for_check = shown_detail.clone();
            let date_for_check = benefit_date_now.clone();
            let read_for_check = eligibility_read;
            let mut draft_for_check = eligibility_draft;
            Callback::new(move |_: ()| {
                let Some(detail) = shown_for_check.clone() else {
                    return;
                };
                let Some(planned) = plan_eligibility(
                    &draft_for_check.read().clone(),
                    &detail,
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
            let facts_for_consume = shown_facts.clone();
            let election_for_consume = benefit_election_now.clone();
            let date_for_consume = benefit_date_now.clone();
            let error_for_consume = benefit_error.clone();
            let write_for_consume = benefit_write;
            let mut draft_for_consume = benefit_draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_consume.read().clone(), error_for_consume.as_ref()) {
                    let mut r = write_for_consume;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_consume.clone() else {
                    return;
                };
                let Some(planned) = plan_consume(
                    &draft_for_consume.read().clone(),
                    &detail,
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
            let write_for_retry = benefit_write;
            Callback::new(move |_: ()| {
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
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Assignments", &holding_slug)}
            section { class: "lrn-card", aria_label: "Assignments",
                h2 { class: "lrn-h2", "Assignments" }
                if waiting {
                    p { class: "lrn-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && !states.is_empty() {
                    div { class: "lrn-controls", role: "group", aria_label: "Filter by state",
                        button {
                            class: if active_filter.is_none() { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                            aria_pressed: if active_filter.is_none() { "true" } else { "false" },
                            onclick: move |_| filter.set(None),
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
                                        onclick: move |_| filter.set(Some(value.clone())),
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() && items.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No assignments yet" }
                        p { class: "lrn-muted", "New assignments will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && !items.is_empty() && rows.is_empty() {
                    p { class: "lrn-muted", "No enrollments in this state." }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                reason.set(String::new());
                                score_text_in.set(String::new());
                                evidence_text.set(String::new());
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
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Assignment record",
                    h2 { class: "lrn-h2", "Assignment {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! { {enrollment_detail(detail)} {enrollment_actions(detail, act_now, &attendance_now, &score_now, &evidence_now, &reason_now, saving, replay_held(&draft.read().clone(), write_error.as_ref()), saved_detail.as_ref(), write_error.as_ref(), handlers)} {certificate_revoke_block(detail, &revoke_reason_now, revoke_saving, replay_held(&revoke_draft.read().clone(), revoke_error.as_ref()), revoke_saved.as_ref(), revoke_error.as_ref(), revoke_handlers)} {benefit_block(detail, &benefit_date_now, &benefit_election_now, checking, shown_facts.as_ref(), facts_missing, consuming, replay_held(&benefit_draft.read().clone(), benefit_error.as_ref()), saved_receipt.as_ref(), check_error.as_ref(), benefit_error.as_ref(), benefit_handlers)} },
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_assignment_detail(&want).await }
    });
    let mut action_pick = use_signal(|| AssignmentAction::Start);
    let mut attendance = use_signal(|| "attended".to_owned());
    let mut score_text_in = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut draft = use_signal(|| None::<ChangeDraft>);
    let mut revoke_reason = use_signal(String::new);
    let mut revoke_draft = use_signal(|| None::<RevokeDraft>);
    let mut benefit_date = use_signal(String::new);
    let mut benefit_election = use_signal(String::new);
    let mut eligibility_draft = use_signal(|| None::<EligibilityQuery>);
    let mut benefit_draft = use_signal(|| None::<ConsumeDraft>);
    let second = port.clone();
    let write = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .change_assignment(&want.id, &want.change, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let revoke_write = use_resource(move || {
        let p = third.clone();
        async move {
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
        }
    });
    let fourth = port.clone();
    let eligibility_read = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = eligibility_draft.read().clone();
            match current {
                Some(want) => p.get_eligibility_facts(&want).await,
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let benefit_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = benefit_draft.read().clone();
            match current {
                Some(want) => p.consume_benefit(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_write = write.read();
    let saved_detail = match view((*got_write).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let write_error = match view((*got_write).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_write).is_none();
    let got_revoke = revoke_write.read();
    let revoke_saved = match view((*got_revoke).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let revoke_error = match view((*got_revoke).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let revoke_saving = revoke_draft.read().is_some() && (*got_revoke).is_none();
    let revoke_reason_now = revoke_reason.read().clone();
    let shown_detail = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let act_now = match &shown_detail {
        Some(detail) => effective_pick(detail, action_pick.read().clone()),
        None => action_pick.read().clone(),
    };
    let attendance_now = attendance.read().clone();
    let score_now = score_text_in.read().clone();
    let evidence_now = evidence_text.read().clone();
    let reason_now = reason.read().clone();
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
    let retry_write = Callback::new(move |_: ()| {
        let mut r = write;
        r.restart();
    });
    let handlers = ActionHandlers {
        pick: Callback::new(move |act: AssignmentAction| action_pick.set(act)),
        attendance: Callback::new(move |value: String| attendance.set(value)),
        score: Callback::new(move |value: String| score_text_in.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let shown_for_submit = shown_detail.clone();
            let att_for_submit = attendance_now.clone();
            let score_for_submit = score_now.clone();
            let evidence_for_submit = evidence_now.clone();
            let reason_for_submit = reason_now.clone();
            let error_for_submit = write_error.clone();
            let write_for_submit = write;
            let mut draft_for_submit = draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_submit.clone() else {
                    return;
                };
                let Some(planned) = plan_draft(
                    &draft_for_submit.read().clone(),
                    &detail,
                    act_now,
                    &att_for_submit,
                    &score_for_submit,
                    &evidence_for_submit,
                    &reason_for_submit,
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
            let reason_for_revoke = revoke_reason_now.clone();
            let error_for_revoke = revoke_error.clone();
            let revoke_write_for_submit = revoke_write;
            let mut revoke_draft_for_submit = revoke_draft;
            Callback::new(move |_: ()| {
                if replay_held(&revoke_draft_for_submit.read().clone(), error_for_revoke.as_ref()) {
                    let mut r = revoke_write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_revoke.clone() else {
                    return;
                };
                let Some(planned) = plan_revoke(
                    &revoke_draft_for_submit.read().clone(),
                    &detail,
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
            let revoke_write_for_retry = revoke_write;
            Callback::new(move |_: ()| {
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
    let shown_facts = match view((*got_eligibility).as_ref()) {
        View::Ready(Some(facts)) => Some(facts.clone()),
        _ => None,
    };
    let facts_missing = matches!(view((*got_eligibility).as_ref()), View::Ready(None))
        && eligibility_draft.read().is_some();
    let check_error = match view((*got_eligibility).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let checking = eligibility_draft.read().is_some() && (*got_eligibility).is_none();
    let got_benefit = benefit_write.read();
    let saved_receipt = match view((*got_benefit).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let benefit_error = match view((*got_benefit).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let consuming = benefit_draft.read().is_some() && (*got_benefit).is_none();
    let benefit_date_now = benefit_date.read().clone();
    let benefit_election_now = benefit_election.read().clone();
    let benefit_handlers = BenefitHandlers {
        date: Callback::new(move |value: String| benefit_date.set(value)),
        election: Callback::new(move |value: String| benefit_election.set(value)),
        check: {
            let shown_for_check = shown_detail.clone();
            let date_for_check = benefit_date_now.clone();
            let read_for_check = eligibility_read;
            let mut draft_for_check = eligibility_draft;
            Callback::new(move |_: ()| {
                let Some(detail) = shown_for_check.clone() else {
                    return;
                };
                let Some(planned) = plan_eligibility(
                    &draft_for_check.read().clone(),
                    &detail,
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
            let facts_for_consume = shown_facts.clone();
            let election_for_consume = benefit_election_now.clone();
            let date_for_consume = benefit_date_now.clone();
            let error_for_consume = benefit_error.clone();
            let write_for_consume = benefit_write;
            let mut draft_for_consume = benefit_draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_consume.read().clone(), error_for_consume.as_ref()) {
                    let mut r = write_for_consume;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_consume.clone() else {
                    return;
                };
                let Some(planned) = plan_consume(
                    &draft_for_consume.read().clone(),
                    &detail,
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
            let write_for_retry = benefit_write;
            Callback::new(move |_: ()| {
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
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Assignment", &holding_slug)}
            section { class: "lrn-card", aria_label: "Assignment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! { {enrollment_detail(detail)} {enrollment_actions(detail, act_now, &attendance_now, &score_now, &evidence_now, &reason_now, saving, replay_held(&draft.read().clone(), write_error.as_ref()), saved_detail.as_ref(), write_error.as_ref(), handlers)} {certificate_revoke_block(detail, &revoke_reason_now, revoke_saving, replay_held(&revoke_draft.read().clone(), revoke_error.as_ref()), revoke_saved.as_ref(), revoke_error.as_ref(), revoke_handlers)} {benefit_block(detail, &benefit_date_now, &benefit_election_now, checking, shown_facts.as_ref(), facts_missing, consuming, replay_held(&benefit_draft.read().clone(), benefit_error.as_ref()), saved_receipt.as_ref(), check_error.as_ref(), benefit_error.as_ref(), benefit_handlers)} },
                    View::Ready(None) => not_found("Assignment not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn MineList(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_assignments_personal(true).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut filter = use_signal(|| None::<String>);
    let mut action_pick = use_signal(|| AssignmentAction::Start);
    let mut attendance = use_signal(|| "attended".to_owned());
    let mut score_text_in = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut draft = use_signal(|| None::<ChangeDraft>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_assignment_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let write = use_resource(move || {
        let p = third.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .change_assignment(&want.id, &want.change, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (items, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let active_filter = filter.read().clone();
    let states = states_of(&items);
    let rows = filter_assignments(&items, active_filter.as_deref())
        .iter()
        .map(assignment_row)
        .collect::<Vec<Row>>();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_write = write.read();
    let saved_detail = match view((*got_write).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let write_error = match view((*got_write).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_write).is_none();
    let shown_detail = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let act_now = match &shown_detail {
        Some(detail) => effective_pick(detail, action_pick.read().clone()),
        None => action_pick.read().clone(),
    };
    let attendance_now = attendance.read().clone();
    let score_now = score_text_in.read().clone();
    let evidence_now = evidence_text.read().clone();
    let reason_now = reason.read().clone();
    let handlers = ActionHandlers {
        pick: Callback::new(move |act: AssignmentAction| action_pick.set(act)),
        attendance: Callback::new(move |value: String| attendance.set(value)),
        score: Callback::new(move |value: String| score_text_in.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let shown_for_submit = shown_detail.clone();
            let att_for_submit = attendance_now.clone();
            let score_for_submit = score_now.clone();
            let evidence_for_submit = evidence_now.clone();
            let reason_for_submit = reason_now.clone();
            let error_for_submit = write_error.clone();
            let write_for_submit = write;
            let mut draft_for_submit = draft;
            Callback::new(move |_: ()| {
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(detail) = shown_for_submit.clone() else {
                    return;
                };
                let Some(planned) = plan_draft(
                    &draft_for_submit.read().clone(),
                    &detail,
                    act_now,
                    &att_for_submit,
                    &score_for_submit,
                    &evidence_for_submit,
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
            let mut l = list;
            l.restart();
            draft.set(None);
            reason.set(String::new());
            score_text_in.set(String::new());
            evidence_text.set(String::new());
            let mut w = write;
            w.restart();
        }),
        retry: Callback::new(move |_: ()| {
            let mut r = write;
            r.restart();
        }),
        dismiss: {
            let write_for_dismiss = write;
            Callback::new(move |_: ()| {
                draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("My learning", &holding_slug)}
            section { class: "lrn-card", aria_label: "My learning",
                h2 { class: "lrn-h2", "My learning" }
                p { class: "lrn-muted", "Only your own enrollments are shown here." }
                if waiting {
                    p { class: "lrn-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && !states.is_empty() {
                    div { class: "lrn-controls", role: "group", aria_label: "Filter by state",
                        button {
                            class: if active_filter.is_none() { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                            aria_pressed: if active_filter.is_none() { "true" } else { "false" },
                            onclick: move |_| filter.set(None),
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
                                        onclick: move |_| filter.set(Some(value.clone())),
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() && items.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No enrollments yet" }
                        p { class: "lrn-muted", "Your enrollments will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && !items.is_empty() && rows.is_empty() {
                    p { class: "lrn-muted", "No enrollments in this state." }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                reason.set(String::new());
                                score_text_in.set(String::new());
                                evidence_text.set(String::new());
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
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Enrollment record",
                    h2 { class: "lrn-h2", "Enrollment {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! { {enrollment_detail(detail)} {enrollment_actions(detail, act_now, &attendance_now, &score_now, &evidence_now, &reason_now, saving, replay_held(&draft.read().clone(), write_error.as_ref()), saved_detail.as_ref(), write_error.as_ref(), handlers)} },
                        View::Ready(None) => not_found("Enrollment not found"),
                    }
                }
            }
        }
    }
}
