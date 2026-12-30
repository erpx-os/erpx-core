use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{Application, ApplicationAction, ApplicationDetail, ApplicationDocumentContext, ApplicationEvent, ApplicationPage, ApplicationReceipt, Candidate, Offer, OfferAction, Owner, ProposalAction, Recommendation, RecruitError, RecruitPort, Requisition, Workspace};
use crate::candidates::{CandidateCreateDraft, CandidateCreateHandlers, active_candidates, can_create_candidate, candidate_create_key, candidate_create_view, candidate_draft_ok, open_requisitions};
use crate::documents::{DocumentKind, DocumentSection, can_manage_candidate_documents, can_manage_offer_documents, can_read_candidate_documents, can_read_offer_documents};
use crate::hire::{HireWorkspaceActions, handoff_line, hire_delivery_notice};
use crate::offers::{OfferChangeDraft, OfferChangeHandlers, OfferCreateDraft, OfferHandlers, can_draft_offer, legal_offer_actions, offer_change_error_for, offer_change_key, offer_change_ok, offer_change_saved_for, offer_change_view, offer_create_key, offer_draft_ok, offer_error_for, offer_saved_for, offer_view};
use crate::pipeline::{filter_applications, pipeline_jobs, stage_counts};
use crate::proposals::{ProposalCreateDraft, ProposalHandlers, ProposalReviewDraft, ReviewHandlers, can_review_proposal, can_submit_proposal, proposal_create_key, proposal_ok, proposal_review_key, proposal_view, review_ok, review_purchase_ok, review_view};
use crate::shared::{CSS, RecPort, Row, View, action_label, can_reject, candidate_current, conflict_blocked, error_line, fail_block, flight_stamp, head, held_locked, held_uncertain, held_without_error, hide_pending, legal_actions_for, mint_proposal_key, next_step, not_found, schedule_of, scope_key, score_of, stage_label, stamp_guard, view};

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

pub fn application_row(app: &Application) -> Row {
    Row {
        id: app.id.clone(),
        title: app.title.clone(),
        sub: app.candidate.clone(),
        amount: app.state.clone(),
    }
}

pub fn application_rows(page: &ApplicationPage) -> Vec<Row> {
    page.items.iter().map(application_row).collect()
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

pub fn application_change_key() -> Option<String> {
    mint_proposal_key("rec-application-")
}

pub fn application_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn application_event_line(event: &ApplicationEvent) -> String {
    format!(
        "Version {} · {} · {}",
        event.version, event.action, event.reason
    )
}

pub fn application_handoff_id(detail: &ApplicationDetail) -> Option<&str> {
    detail
        .handoff
        .as_ref()
        .map(|handoff| handoff.id.as_str())
        .filter(|id| !id.trim().is_empty())
}

pub fn application_create_key() -> Option<String> {
    mint_proposal_key("rec-application-create-")
}

pub fn can_create_application(workspace: &Workspace) -> bool {
    workspace.can_write == Some(true)
        && (!workspace.purchases_present || workspace.application_new_work)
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

pub(crate) fn application_detail_full(detail: &ApplicationDetail) -> Element {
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
