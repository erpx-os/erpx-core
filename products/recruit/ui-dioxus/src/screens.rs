use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Application, ApplicationPage, RecruitError, RecruitPort, Requisition, RequisitionPage,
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

fn application_detail(app: &Application) -> Element {
    rsx! {
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Job title" } dd { "{app.title}" } }
            div { class: "rec-field", dt { "Candidate" } dd { "{app.candidate}" } }
            div { class: "rec-field", dt { "State" } dd { "{app.state}" } }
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
pub fn RequisitionRecord(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
) -> Element {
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
pub fn ApplicationList(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_applications().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_application(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (application_rows(page), None),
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
            {head("Applications", &holding_slug)}
            section { class: "rec-card", aria_label: "Applications",
                h2 { class: "rec-h2", "Applications" }
                if waiting {
                    p { class: "rec-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No applications yet" }
                        p { class: "rec-muted", "New applications will appear here as soon as they arrive." }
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
                section { class: "rec-card", aria_label: "Application record",
                    h2 { class: "rec-h2", "Application {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(app)) => application_detail(app),
                        View::Ready(None) => not_found("Application not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ApplicationRecord(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_application(&want).await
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
            {head("Application", &holding_slug)}
            section { class: "rec-card", aria_label: "Application record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(app)) => application_detail(app),
                    View::Ready(None) => not_found("Application not found"),
                }
            }
        }
    }
}
