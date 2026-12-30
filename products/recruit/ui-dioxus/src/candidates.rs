use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{Candidate, CandidateReceipt, ERASED_CANDIDATE_LABEL, RecruitError, RecruitPort, Requisition, Workspace};
use crate::shared::{CSS, RecPort, Row, View, conflict_blocked, date_ok, error_line, fail_block, flight_stamp, head, join_bits, mint_proposal_key, not_found, privacy_status_label, retention_current, retention_future, scope_key, stamp_guard, view};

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

pub fn candidate_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn candidate_record_section_is_index(section: &str) -> bool {
    candidate_record_section_ok(section)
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

pub fn candidate_create_key() -> Option<String> {
    mint_proposal_key("rec-candidate-")
}

pub fn can_create_candidate(workspace: &Workspace) -> bool {
    workspace.can_write == Some(true)
        && (!workspace.purchases_present || workspace.candidate_new_work)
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

pub(crate) fn candidate_detail(candidate: &Candidate) -> Element {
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn candidate_create_view(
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
