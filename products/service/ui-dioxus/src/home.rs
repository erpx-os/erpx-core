use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{ExceptionPage, JobPage, ServiceError, ServicePort};
use crate::shared::{CSS, SvcPort, View, error_line, fail_block, head, scope_key, tile, view};
use crate::jobs::{queue_counts};
use crate::parts::{PartsPrerequisitesBodyView, PartsSetupBodyView};
use crate::initial::{InitialCountBodyView};

pub(crate) fn home_failed<'a>(
    jobs: Option<&'a Result<JobPage, ServiceError>>,
    exceptions: Option<&'a Result<ExceptionPage, ServiceError>>,
) -> (Option<&'a ServiceError>, Option<&'a ServiceError>) {
    let jobs_error = match view(jobs) {
        View::Fail(error) => Some(error),
        _ => None,
    };
    let exceptions_error = match view(exceptions) {
        View::Fail(error) => Some(error),
        _ => None,
    };
    (jobs_error, exceptions_error)
}

pub(crate) fn home_queue(jobs: Option<&Result<JobPage, ServiceError>>) -> [(String, String); 3] {
    match view(jobs) {
        View::Ready(page) => {
            let (open, scheduled, dispatched) = queue_counts(page);
            [
                (open.to_string(), "Open jobs".to_owned()),
                (scheduled.to_string(), "Scheduled jobs".to_owned()),
                (dispatched.to_string(), "On the way".to_owned()),
            ]
        }
        View::Fail(error) => {
            let line = error_line(error);
            [
                ("!".to_owned(), line.clone()),
                ("!".to_owned(), line.clone()),
                ("!".to_owned(), line),
            ]
        }
        View::Wait => [
            ("…".to_owned(), "Loading".to_owned()),
            ("…".to_owned(), "Loading".to_owned()),
            ("…".to_owned(), "Loading".to_owned()),
        ],
    }
}

pub fn ServiceHome(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}home", scope_key(&holding_slug, &port));
    rsx! {
        ServiceHomeBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ServiceHomeBodyView(port: SvcPort, holding_slug: String) -> Element {
    service_home_body(port.0, holding_slug)
}

fn service_home_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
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
    let (exc_value, exc_caption) =
        tile(view((*got_exceptions).as_ref()), |page: &ExceptionPage| {
            page.items.len()
        });
    let (jobs_error, exceptions_error) =
        home_failed((*got_jobs).as_ref(), (*got_exceptions).as_ref());
    let queue = home_queue((*got_jobs).as_ref());
    let retry_jobs = Callback::new(move |_: ()| {
        let mut r = jobs;
        r.restart();
    });
    let retry_exceptions = Callback::new(move |_: ()| {
        let mut r = exceptions;
        r.restart();
    });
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
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Awaiting scheduling" }
                    span { class: "svc-tile-value", "{queue[0].0}" }
                    span { class: "svc-tile-caption", "{queue[0].1}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Ready to dispatch" }
                    span { class: "svc-tile-value", "{queue[1].0}" }
                    span { class: "svc-tile-caption", "{queue[1].1}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Dispatched" }
                    span { class: "svc-tile-value", "{queue[2].0}" }
                    span { class: "svc-tile-caption", "{queue[2].1}" }
                }
            }
            if let Some(error) = jobs_error {
                {fail_block(error, retry_jobs)}
            }
            if let Some(error) = exceptions_error {
                {fail_block(error, retry_exceptions)}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ServiceSettingsScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}service-settings", scope_key(&holding_slug, &port));
    rsx! {
        ServiceSettingsBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ServiceSettingsBodyView(port: SvcPort, holding_slug: String) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Service settings",
            h2 { class: "svc-h2", "Service settings" }
            p { class: "svc-muted", "Prepare the Service parts prerequisites, review or save the accounts mapping, then create the actual warehouse and stock item here. Each step keeps its own Company Finance and Stock permissions and drafts; steps without permission stay read-only." }
            PartsPrerequisitesBodyView { port: SvcPort(port.0.clone()), holding_slug: holding_slug.clone() }
            PartsSetupBodyView { port: SvcPort(port.0.clone()), holding_slug: holding_slug.clone() }
            InitialCountBodyView { port: SvcPort(port.0.clone()), holding_slug: holding_slug }
        }
    }
}
