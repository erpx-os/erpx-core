use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{DispatchAction, DispatchRoster, Job, JobDetail, JobPage, BillingReleaseReceipt, ServiceError, ServicePort};
use crate::shared::{CSS, Row, SvcPort, View, billing_section, consumptions_section, epoch_at, error_line, fail_block, fresh_or_none, head, history_section, job_reload, join_bits, not_found, parts_section, retryable, scope_key, section, selection_current, stamp, stamp_at, view};
use crate::agreements::{CustomerPreparationScreen};
use crate::issue::{IssuePanel, ReserveDraft, ReserveHandlers, intent_key, issue_choices, issue_open, quantity_milli_of, reserve_draft_ok, reserve_open, reserve_replay_held, reserve_view, spare_choice_of, spare_choices, spare_pick_of};
use crate::visits::{VisitFilesPanel};
use crate::exceptions::{OpenDraft, OpenHandlers, open_draft_ok, open_receipt_matches, open_replay_held, open_view};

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

pub fn job_rows(page: &JobPage) -> Vec<Row> {
    page.items.iter().map(job_row).collect()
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
