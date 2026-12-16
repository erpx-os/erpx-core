use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Exception, ExceptionPage, Job, JobPage, ServiceError, ServicePort,
};

const CSS: &str = include_str!("service.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub tag: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a ServiceError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, ServiceError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &ServiceError) -> String {
    match error {
        ServiceError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ServiceError::NotFound => "That record was not found.".to_owned(),
        ServiceError::Unavailable(message) => message.clone(),
        ServiceError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &ServiceError) -> bool {
    matches!(
        error,
        ServiceError::Unauthorized | ServiceError::Unavailable(_)
    )
}

pub fn stamp(at: &Option<i64>) -> String {
    match at {
        Some(value) => value.to_string(),
        None => "—".to_owned(),
    }
}

pub fn job_title(job: &Job) -> String {
    let issue = job.issue.trim();
    if issue.is_empty() {
        job.id.clone()
    } else {
        issue.to_owned()
    }
}

pub fn job_row(job: &Job) -> Row {
    Row {
        id: job.id.clone(),
        title: job_title(job),
        sub: join_bits(&[&job.site, &job.technician]),
        tag: job.status.clone(),
    }
}

pub fn exception_title(exc: &Exception) -> String {
    let title = exc.title.trim();
    if title.is_empty() {
        exc.id.clone()
    } else {
        title.to_owned()
    }
}

pub fn exception_row(exc: &Exception) -> Row {
    Row {
        id: exc.id.clone(),
        title: exception_title(exc),
        sub: join_bits(&[&exc.issue, &exc.area, &exc.status]),
        tag: exc.priority.clone(),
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

pub fn job_rows(page: &JobPage) -> Vec<Row> {
    page.items.iter().map(job_row).collect()
}

pub fn exception_rows(page: &ExceptionPage) -> Vec<Row> {
    page.items.iter().map(exception_row).collect()
}

pub fn find_job<'a>(page: &'a JobPage, id: &str) -> Option<&'a Job> {
    page.items.iter().find(|job| job.id == id)
}

pub fn find_exception<'a>(page: &'a ExceptionPage, id: &str) -> Option<&'a Exception> {
    page.items.iter().find(|exc| exc.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_job(page: &JobPage, id: &str) -> Pick {
    match find_job(page, id) {
        Some(job) => Pick::Show(job.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_exception(page: &ExceptionPage, id: &str) -> Pick {
    match find_exception(page, id) {
        Some(exc) => Pick::Show(exc.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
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
        div { class: "svc-head",
            p { class: "svc-eyebrow", "Service · {slug}" }
            h1 { class: "svc-title", "{title}" }
        }
    }
}

fn fail_block(error: &ServiceError, retry: Callback<()>) -> Element {
    if *error == ServiceError::Unauthorized {
        rsx! {
            div { class: "svc-signin", role: "alert",
                p { class: "svc-signin-title", "Sign-in required" }
                p { class: "svc-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "svc-btn svc-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "svc-load-error",
                p { class: "svc-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "svc-btn svc-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn job_detail(job: &Job) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Issue" } dd { "{job_title(job)}" } }
            div { class: "svc-field", dt { "Site" } dd { "{job.site}" } }
            div { class: "svc-field", dt { "Status" } dd { "{job.status}" } }
            div { class: "svc-field", dt { "Technician" } dd { "{job.technician}" } }
            div { class: "svc-field", dt { "Scheduled" } dd { "{stamp(&job.scheduled_at)}" } }
            div { class: "svc-field", dt { "Version" } dd { "{job.version}" } }
            div { class: "svc-field", dt { "Exception" } dd { "{job.exception_reason}" } }
        }
    }
}

fn exception_detail(exc: &Exception) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Title" } dd { "{exception_title(exc)}" } }
            div { class: "svc-field", dt { "Issue" } dd { "{exc.issue}" } }
            div { class: "svc-field", dt { "Area" } dd { "{exc.area}" } }
            div { class: "svc-field", dt { "Status" } dd { "{exc.status}" } }
            div { class: "svc-field", dt { "Priority" } dd { "{exc.priority}" } }
            div { class: "svc-field", dt { "Source" } dd { "{exc.source_id}" } }
            div { class: "svc-field", dt { "Version" } dd { "{exc.version}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn ServiceHome(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let jobs = use_resource(move || {
        let p = first.clone();
        async move { p.list_jobs().await }
    });
    let second = port.clone();
    let exceptions = use_resource(move || {
        let p = second.clone();
        async move { p.list_exceptions().await }
    });
    let got_jobs = jobs.read();
    let (job_value, job_caption) = tile(view((*got_jobs).as_ref()), |page: &JobPage| {
        page.items.len()
    });
    let got_exceptions = exceptions.read();
    let (exc_value, exc_caption) = tile(
        view((*got_exceptions).as_ref()),
        |page: &ExceptionPage| page.items.len(),
    );
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Service home", &holding_slug)}
            section { class: "svc-tiles", aria_label: "Service summary",
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Jobs" }
                    span { class: "svc-tile-value", "{job_value}" }
                    span { class: "svc-tile-caption", "{job_caption}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Exceptions" }
                    span { class: "svc-tile-value", "{exc_value}" }
                    span { class: "svc-tile-caption", "{exc_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "svc-empty",
            p { class: "svc-empty-title", "{title}" }
            p { class: "svc-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn JobList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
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
            match want {
                Some(id) => p.get_job(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (job_rows(page), None),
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
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Jobs", &holding_slug)}
            section { class: "svc-card", aria_label: "Jobs",
                h2 { class: "svc-h2", "Jobs" }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No jobs yet" }
                        p { class: "svc-muted", "New jobs will appear here as soon as they arrive." }
                    }
                }
                div { class: "svc-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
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
                        View::Ready(Some(job)) => job_detail(job),
                        View::Ready(None) => not_found("Job not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn JobRecord(
    port: Arc<dyn ServicePort>,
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
                p.get_job(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Job", &holding_slug)}
            section { class: "svc-card", aria_label: "Job record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(job)) => job_detail(job),
                    View::Ready(None) => not_found("Job not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExceptionList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_exceptions().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_exception(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (exception_rows(page), None),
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
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Exceptions", &holding_slug)}
            section { class: "svc-card", aria_label: "Exceptions",
                h2 { class: "svc-h2", "Exceptions" }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No exceptions yet" }
                        p { class: "svc-muted", "New exceptions will appear here as soon as they arrive." }
                    }
                }
                div { class: "svc-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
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
                section { class: "svc-card", aria_label: "Exception record",
                    h2 { class: "svc-h2", "Exception {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(exc)) => exception_detail(exc),
                        View::Ready(None) => not_found("Exception not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExceptionRecord(
    port: Arc<dyn ServicePort>,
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
                p.get_exception(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Exception", &holding_slug)}
            section { class: "svc-card", aria_label: "Exception record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(exc)) => exception_detail(exc),
                    View::Ready(None) => not_found("Exception not found"),
                }
            }
        }
    }
}

