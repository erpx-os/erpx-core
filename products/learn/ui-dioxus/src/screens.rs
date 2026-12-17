use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Assignment, AssignmentAction, AssignmentChange, AssignmentDetail, AssignmentPage, Course,
    CoursePage, LearnError, LearnPort,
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

pub fn find_course<'a>(page: &'a CoursePage, id: &str) -> Option<&'a Course> {
    page.items.iter().find(|course| course.id == id)
}

pub fn find_assignment<'a>(page: &'a AssignmentPage, id: &str) -> Option<&'a Assignment> {
    page.items.iter().find(|item| item.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_course(page: &CoursePage, id: &str) -> Pick {
    match find_course(page, id) {
        Some(course) => Pick::Show(course.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_assignment(page: &AssignmentPage, id: &str) -> Pick {
    match find_assignment(page, id) {
        Some(assignment) => Pick::Show(assignment.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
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

fn mint_key(id: &str, version: i64, action: AssignmentAction) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let suffix = format!(":v{version}:{}:{nonce}", action.wire());
    let budget = 180usize.checked_sub("learn:".len() + suffix.len())?;
    let mut clean = String::new();
    for byte in id.bytes() {
        if clean.len() >= budget {
            break;
        }
        if byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-') {
            clean.push(byte as char);
        } else {
            clean.push('-');
        }
    }
    if clean.is_empty() {
        return None;
    }
    let key = format!("learn:{clean}{suffix}");
    if !(8..=180).contains(&key.len())
        || !key.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
        })
    {
        return None;
    }
    Some(key)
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
            div { class: "lrn-bar", role: "progressbar", aria_label: "Course progress",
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
                                disabled: saving,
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
                                    disabled: saving,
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
                                    disabled: saving,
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
                                    disabled: saving,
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
                                disabled: saving,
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
                            onclick: move |_| picked.set(Some(row.id.clone())),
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
                section { class: "lrn-card", aria_label: "Course record",
                    h2 { class: "lrn-h2", "Course {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(course)) => course_detail(course),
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
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Course", &holding_slug)}
            section { class: "lrn-card", aria_label: "Course record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(course)) => course_detail(course),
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
    let act_now = action_pick.read().clone();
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
        let mut w = write;
        w.restart();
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
            let write_for_submit = write;
            let mut draft_for_submit = draft;
            Callback::new(move |_: ()| {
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
                section { class: "lrn-card", aria_label: "Assignment record",
                    h2 { class: "lrn-h2", "Assignment {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! { {enrollment_detail(detail)} {enrollment_actions(detail, act_now, &attendance_now, &score_now, &evidence_now, &reason_now, saving, saved_detail.as_ref(), write_error.as_ref(), handlers)} },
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
    let shown_detail = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let act_now = action_pick.read().clone();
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
        let mut w = write;
        w.restart();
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
            let write_for_submit = write;
            let mut draft_for_submit = draft;
            Callback::new(move |_: ()| {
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
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Assignment", &holding_slug)}
            section { class: "lrn-card", aria_label: "Assignment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! { {enrollment_detail(detail)} {enrollment_actions(detail, act_now, &attendance_now, &score_now, &evidence_now, &reason_now, saving, saved_detail.as_ref(), write_error.as_ref(), handlers)} },
                    View::Ready(None) => not_found("Assignment not found"),
                }
            }
        }
    }
}
