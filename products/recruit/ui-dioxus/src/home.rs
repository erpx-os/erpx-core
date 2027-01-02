use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{Application, ApplicationPage, Candidate, ERASED_CANDIDATE_LABEL, RecruitPort, RequisitionPage, Workspace};
use crate::applications::{application_detail_full, application_view};
use crate::candidates::{candidate_detail, candidate_rows};
use crate::hire::{HireWorkspaceActions, embedded_handoff_denied, hire_handoff_row};
use crate::shared::{CSS, RecPort, Row, View, entry_blocked, entry_error, fail_block, flight_stamp, head, next_step, read_error, scope_key, stage_label, stamp_guard, tile, view};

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
