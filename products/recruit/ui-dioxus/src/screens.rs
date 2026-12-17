use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Application, ApplicationAction, ApplicationDetail, ApplicationPage, ApplicationReceipt, Owner,
    RecruitError, RecruitPort, Requisition, RequisitionPage,
};

const CSS: &str = include_str!("recruit.css");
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

pub fn find_requisition<'a>(page: &'a RequisitionPage, id: &str) -> Option<&'a Requisition> {
    page.items.iter().find(|req| req.id == id)
}

pub fn find_application<'a>(page: &'a ApplicationPage, id: &str) -> Option<&'a Application> {
    page.items.iter().find(|app| app.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_requisition(page: &RequisitionPage, id: &str) -> Pick {
    match find_requisition(page, id) {
        Some(req) => Pick::Show(req.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_application(page: &ApplicationPage, id: &str) -> Pick {
    match find_application(page, id) {
        Some(app) => Pick::Show(app.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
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

pub fn change_key(id: &str, version: i64, attempts: u64) -> String {
    format!("rec:{id}:{version}:{attempts}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeDraft {
    pub id: String,
    pub action: ApplicationAction,
    pub expected_version: i64,
    pub reason: String,
    pub owner_id: Option<String>,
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
        .filter(|app| job.is_none_or(|job| !job.is_empty() && app.title == job))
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
            div { class: "rec-field", dt { "State" } dd { "{req.state}" } }
            div { class: "rec-field", dt { "Version" } dd { "{req.version}" } }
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
    let actions = legal_actions(
        &app.state,
        detail.owner_eligible,
        detail.proposal_status.as_deref(),
    );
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
                        disabled: saving || !ready_ok,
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
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Requisitions", &holding_slug)}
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
                        View::Ready(Some(req)) => requisition_detail(req),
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
                p.get_requisition(&want).await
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
            {head("Requisition", &holding_slug)}
            section { class: "rec-card", aria_label: "Requisition record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(req)) => requisition_detail(req),
                    View::Ready(None) => not_found("Requisition not found"),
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
    let mut attempts = use_signal(|| 0_u64);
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
    let listed = match (&want, view((*got).as_ref())) {
        (Some(id), View::Ready(ready)) => find_application(ready, id).cloned(),
        _ => None,
    };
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
    let saving = draft.read().is_some() && (*got_change).is_none();
    let actions_now = detail_now
        .as_ref()
        .map(|detail| {
            legal_actions(
                &detail.application.state,
                detail.owner_eligible,
                detail.proposal_status.as_deref(),
            )
        })
        .unwrap_or_default();
    let action_now = action_pick
        .read()
        .clone()
        .filter(|act| actions_now.contains(act))
        .or_else(|| actions_now.first().copied());
    let reason_now = reason_pick.read().clone();
    let owner_now = owner_pick.read().clone();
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
    });
    let submit_change = {
        let detail_for_submit = detail_now.clone();
        Callback::new(move |_: ()| {
            let (Some(detail), Some(act)) = (&detail_for_submit, action_now) else {
                return;
            };
            let next = attempts.read().saturating_add(1);
            attempts.set(next);
            let version = detail.version.unwrap_or(0);
            draft.set(Some(ChangeDraft {
                id: detail.application.id.clone(),
                action: act,
                expected_version: version,
                reason: reason_pick.read().clone().trim().to_owned(),
                owner_id: if act == ApplicationAction::Reassign {
                    Some(owner_pick.read().clone().trim().to_owned())
                } else {
                    None
                },
                key: change_key(&detail.application.id, version, next),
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
                            if let Some(app) = &listed {
                                "Application · {app.candidate}"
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
    let mut attempts = use_signal(|| 0_u64);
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
    let saving = draft.read().is_some() && (*got_change).is_none();
    let actions_now = detail_now
        .as_ref()
        .map(|detail| {
            legal_actions(
                &detail.application.state,
                detail.owner_eligible,
                detail.proposal_status.as_deref(),
            )
        })
        .unwrap_or_default();
    let action_now = action_pick
        .read()
        .clone()
        .filter(|act| actions_now.contains(act))
        .or_else(|| actions_now.first().copied());
    let reason_now = reason_pick.read().clone();
    let owner_now = owner_pick.read().clone();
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
    });
    let submit_change = {
        let detail_for_submit = detail_now.clone();
        Callback::new(move |_: ()| {
            let (Some(detail), Some(act)) = (&detail_for_submit, action_now) else {
                return;
            };
            let next = attempts.read().saturating_add(1);
            attempts.set(next);
            let version = detail.version.unwrap_or(0);
            draft.set(Some(ChangeDraft {
                id: detail.application.id.clone(),
                action: act,
                expected_version: version,
                reason: reason_pick.read().clone().trim().to_owned(),
                owner_id: if act == ApplicationAction::Reassign {
                    Some(owner_pick.read().clone().trim().to_owned())
                } else {
                    None
                },
                key: change_key(&detail.application.id, version, next),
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
                    },
                    View::Ready(None) => not_found("Application not found"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        change_key, change_ok, filter_applications, legal_actions, next_step, pipeline_jobs,
        stage_counts, stage_label,
    };
    use crate::port::{Application, ApplicationAction, ApplicationPage, Owner};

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
        assert_eq!(change_key("app1", 3, 2), "rec:app1:3:2");
    }

    #[test]
    fn next_steps_follow_pipeline() {
        assert_eq!(next_step("applied"), Some("Schedule interview"));
        assert_eq!(next_step("interview"), Some("Record proposal"));
        assert_eq!(next_step("selected"), Some("Complete offer"));
        assert_eq!(next_step("offered"), Some("Complete offer"));
        assert_eq!(next_step("accepted"), Some("Hired"));
        assert_eq!(next_step("rejected"), None);
        assert_eq!(next_step("withdrawn"), None);
    }
}
