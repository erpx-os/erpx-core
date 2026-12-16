use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Assignment, AssignmentPage, Entry, EntryDetail, EntryPage, ItError, ItPort,
};

const CSS: &str = include_str!("it.css");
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
    Fail(&'a ItError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, ItError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &ItError) -> String {
    match error {
        ItError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ItError::NotFound => "That record was not found.".to_owned(),
        ItError::Unavailable(message) => message.clone(),
        ItError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &ItError) -> bool {
    matches!(
        error,
        ItError::Unauthorized | ItError::Unavailable(_)
    )
}

pub fn state_line(active: bool) -> &'static str {
    if active { "active" } else { "inactive" }
}

pub fn entry_row(entry: &Entry) -> Row {
    Row {
        id: entry.id.clone(),
        title: entry.label.clone(),
        sub: join_bits(&[&entry.kind, &entry.status]),
        tag: if entry.sync.is_empty() {
            entry.account.clone()
        } else {
            entry.sync.clone()
        },
    }
}

pub fn assignment_row(assignment: &Assignment) -> Row {
    Row {
        id: assignment.id.clone(),
        title: assignment.role.clone(),
        sub: join_bits(&[&assignment.user_id, &assignment.scope_kind]),
        tag: state_line(assignment.active).to_owned(),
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

pub fn entry_rows(page: &EntryPage) -> Vec<Row> {
    page.items.iter().map(entry_row).collect()
}

pub fn assignment_rows(page: &AssignmentPage) -> Vec<Row> {
    page.items.iter().map(assignment_row).collect()
}

pub fn find_entry<'a>(page: &'a EntryPage, id: &str) -> Option<&'a Entry> {
    page.items.iter().find(|entry| entry.id == id)
}

pub fn find_assignment<'a>(page: &'a AssignmentPage, id: &str) -> Option<&'a Assignment> {
    page.items.iter().find(|item| item.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_entry(page: &EntryPage, id: &str) -> Pick {
    match find_entry(page, id) {
        Some(entry) => Pick::Show(entry.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_assignment(page: &AssignmentPage, id: &str) -> Pick {
    match find_assignment(page, id) {
        Some(assignment) => Pick::Show(assignment.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "it-head",
            p { class: "it-eyebrow", "Technology · {slug}" }
            h1 { class: "it-title", "{title}" }
        }
    }
}

fn fail_block(error: &ItError, retry: Callback<()>) -> Element {
    if *error == ItError::Unauthorized {
        rsx! {
            div { class: "it-signin", role: "alert",
                p { class: "it-signin-title", "Sign-in required" }
                p { class: "it-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "it-btn it-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn entry_detail(detail: &EntryDetail) -> Element {
    let entry = &detail.entry;
    rsx! {
        dl { class: "it-fields",
            div { class: "it-field", dt { "Kind" } dd { "{entry.kind}" } }
            div { class: "it-field", dt { "Status" } dd { "{entry.status}" } }
            div { class: "it-field", dt { "Email" } dd { "{entry.email}" } }
            div { class: "it-field", dt { "Source" } dd { "{entry.source}" } }
            div { class: "it-field", dt { "Sync" } dd { "{entry.sync}" } }
            div { class: "it-field", dt { "Account" } dd { "{entry.account}" } }
            div { class: "it-field", dt { "Assignments" } dd { "{detail.assignments.len()}" } }
            div { class: "it-field", dt { "Linked" } dd { "{detail.linked.len()}" } }
        }
    }
}

fn assignment_detail(assignment: &Assignment) -> Element {
    rsx! {
        dl { class: "it-fields",
            div { class: "it-field", dt { "Role" } dd { "{assignment.role}" } }
            div { class: "it-field", dt { "User" } dd { "{assignment.user_id}" } }
            div { class: "it-field", dt { "Scope" } dd { "{assignment.scope_kind}" } }
            div { class: "it-field", dt { "Source" } dd { "{assignment.source}" } }
            div { class: "it-field", dt { "Version" } dd { "{assignment.version}" } }
            div { class: "it-field", dt { "State" } dd { "{state_line(assignment.active)}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn ItHome(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let entries = use_resource(move || {
        let p = first.clone();
        async move { p.list_entries(None).await }
    });
    let second = port.clone();
    let assignments = use_resource(move || {
        let p = second.clone();
        async move { p.list_assignments().await }
    });
    let got_entries = entries.read();
    let (ent_value, ent_caption) = tile(view((*got_entries).as_ref()), |page: &EntryPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_assignments = assignments.read();
    let (asg_value, asg_caption) =
        tile(view((*got_assignments).as_ref()), |page: &AssignmentPage| {
            (page.items.len(), false)
        });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Technology home", &holding_slug)}
            section { class: "it-tiles", aria_label: "Technology summary",
                div { class: "it-tile",
                    span { class: "it-tile-label", "Access entries" }
                    span { class: "it-tile-value", "{ent_value}" }
                    span { class: "it-tile-caption", "{ent_caption}" }
                }
                div { class: "it-tile",
                    span { class: "it-tile-label", "Assignments" }
                    span { class: "it-tile-value", "{asg_value}" }
                    span { class: "it-tile-caption", "{asg_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "it-empty",
            p { class: "it-empty-title", "{title}" }
            p { class: "it-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn EntryList(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_entries(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_entry(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (entry_rows(page), None),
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
        div { class: "it-root",
            style { "{CSS}" }
            {head("Access entries", &holding_slug)}
            section { class: "it-card", aria_label: "Access entries",
                h2 { class: "it-h2", "Access entries" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No access entries yet" }
                        p { class: "it-muted", "People, accounts and directory groups will appear here as soon as they arrive." }
                    }
                }
                div { class: "it-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "it-row-title", "{row.title}" }
                                span { class: "it-row-sub", "{row.sub}" }
                            }
                            span { class: "it-row-amount", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "it-card", aria_label: "Access entry record",
                    h2 { class: "it-h2", "Entry {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => entry_detail(detail),
                        View::Ready(None) => not_found("Entry not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn EntryRecord(
    port: Arc<dyn ItPort>,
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
                p.get_entry(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Access entry", &holding_slug)}
            section { class: "it-card", aria_label: "Access entry record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => entry_detail(detail),
                    View::Ready(None) => not_found("Entry not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentList(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_assignments().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_assignment(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (assignment_rows(page), None),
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
        div { class: "it-root",
            style { "{CSS}" }
            {head("Assignments", &holding_slug)}
            section { class: "it-card", aria_label: "Assignments",
                h2 { class: "it-h2", "Assignments" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No assignments yet" }
                        p { class: "it-muted", "Role assignments will appear here as soon as they arrive." }
                    }
                }
                div { class: "it-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "it-row-title", "{row.title}" }
                                span { class: "it-row-sub", "{row.sub}" }
                            }
                            span { class: "it-row-amount", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "it-card", aria_label: "Assignment record",
                    h2 { class: "it-h2", "Assignment {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(assignment)) => assignment_detail(assignment),
                        View::Ready(None) => not_found("Assignment not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentRecord(
    port: Arc<dyn ItPort>,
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
                p.get_assignment(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Assignment", &holding_slug)}
            section { class: "it-card", aria_label: "Assignment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(assignment)) => assignment_detail(assignment),
                    View::Ready(None) => not_found("Assignment not found"),
                }
            }
        }
    }
}
