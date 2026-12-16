use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{PeopleError, PeoplePort, Person, PersonPage, Run, RunPage};

const CSS: &str = include_str!("people.css");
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
    Fail(&'a PeopleError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, PeopleError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &PeopleError) -> String {
    match error {
        PeopleError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        PeopleError::NotFound => "That record was not found.".to_owned(),
        PeopleError::Unavailable(message) => message.clone(),
        PeopleError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &PeopleError) -> bool {
    matches!(
        error,
        PeopleError::Unauthorized | PeopleError::Unavailable(_)
    )
}

pub fn person_row(person: &Person) -> Row {
    Row {
        id: person.id.clone(),
        title: person.name.clone(),
        sub: join_bits(&[&person.job_title, &person.branch, &person.state]),
        amount: person.email.clone(),
    }
}

pub fn run_range(run: &Run) -> String {
    if run.period_start.is_empty() {
        String::new()
    } else if run.period_end.is_empty() || run.period_end == run.period_start {
        run.period_start.clone()
    } else {
        format!("{} – {}", run.period_start, run.period_end)
    }
}

pub fn run_title(run: &Run) -> String {
    if !run.pay_date.trim().is_empty() {
        run.pay_date.clone()
    } else {
        let range = run_range(run);
        if range.is_empty() {
            run.id.clone()
        } else {
            range
        }
    }
}

pub fn net_text(run: &Run) -> String {
    run.net_minor
        .map(|value| money(value, &run.currency))
        .unwrap_or_default()
}

pub fn run_row(run: &Run) -> Row {
    let title = run_title(run);
    let range = run_range(run);
    let sub = if range.is_empty() || range == title {
        run.state.clone()
    } else {
        join_bits(&[&run.state, &range])
    };
    Row {
        id: run.id.clone(),
        title,
        sub,
        amount: net_text(run),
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

pub fn person_rows(page: &PersonPage) -> Vec<Row> {
    page.items.iter().map(person_row).collect()
}

pub fn run_rows(page: &RunPage) -> Vec<Row> {
    page.items.iter().map(run_row).collect()
}

pub fn find_person<'a>(page: &'a PersonPage, id: &str) -> Option<&'a Person> {
    page.items.iter().find(|person| person.id == id)
}

pub fn find_run<'a>(page: &'a RunPage, id: &str) -> Option<&'a Run> {
    page.items.iter().find(|run| run.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_person(page: &PersonPage, id: &str) -> Pick {
    match find_person(page, id) {
        Some(person) => Pick::Show(person.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_run(page: &RunPage, id: &str) -> Pick {
    match find_run(page, id) {
        Some(run) => Pick::Show(run.id.clone()),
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
        div { class: "ppl-head",
            p { class: "ppl-eyebrow", "People · {slug}" }
            h1 { class: "ppl-title", "{title}" }
        }
    }
}

fn fail_block(error: &PeopleError, retry: Callback<()>) -> Element {
    if *error == PeopleError::Unauthorized {
        rsx! {
            div { class: "ppl-signin", role: "alert",
                p { class: "ppl-signin-title", "Sign-in required" }
                p { class: "ppl-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "ppl-load-error",
                p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn person_detail(person: &Person) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Name" } dd { "{person.name}" } }
            div { class: "ppl-field", dt { "Email" } dd { "{person.email}" } }
            div { class: "ppl-field", dt { "Job title" } dd { "{person.job_title}" } }
            div { class: "ppl-field", dt { "Branch" } dd { "{person.branch}" } }
            div { class: "ppl-field", dt { "State" } dd { "{person.state}" } }
        }
    }
}

fn run_detail(run: &Run) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Period" } dd { "{run_range(run)}" } }
            div { class: "ppl-field", dt { "Pay date" } dd { "{run.pay_date}" } }
            div { class: "ppl-field", dt { "Net pay" } dd { "{net_text(run)}" } }
            div { class: "ppl-field", dt { "State" } dd { "{run.state}" } }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "ppl-empty",
            p { class: "ppl-empty-title", "{title}" }
            p { class: "ppl-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn PeopleHome(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let people = use_resource(move || {
        let p = first.clone();
        async move { p.list_people().await }
    });
    let second = port.clone();
    let runs = use_resource(move || {
        let p = second.clone();
        async move { p.list_runs().await }
    });
    let got_people = people.read();
    let (people_value, people_caption) = tile(view((*got_people).as_ref()), |page: &PersonPage| {
        page.items.len()
    });
    let got_runs = runs.read();
    let (run_value, run_caption) = tile(view((*got_runs).as_ref()), |page: &RunPage| {
        page.items.len()
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("People home", &holding_slug)}
            section { class: "ppl-tiles", aria_label: "People summary",
                div { class: "ppl-tile",
                    span { class: "ppl-tile-label", "People" }
                    span { class: "ppl-tile-value", "{people_value}" }
                    span { class: "ppl-tile-caption", "{people_caption}" }
                }
                div { class: "ppl-tile",
                    span { class: "ppl-tile-label", "Payroll runs" }
                    span { class: "ppl-tile-value", "{run_value}" }
                    span { class: "ppl-tile-caption", "{run_caption}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PersonList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_people().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_person(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (person_rows(page), None),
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
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("People", &holding_slug)}
            section { class: "ppl-card", aria_label: "People",
                h2 { class: "ppl-h2", "People" }
                if waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No people yet" }
                        p { class: "ppl-muted", "People will appear here as soon as they arrive." }
                    }
                }
                div { class: "ppl-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ppl-row ppl-row-active" } else { "ppl-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ppl-row-title", "{row.title}" }
                                span { class: "ppl-row-sub", "{row.sub}" }
                            }
                            span { class: "ppl-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "ppl-card", aria_label: "Person record",
                    h2 { class: "ppl-h2", "Person {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(person)) => person_detail(person),
                        View::Ready(None) => not_found("Person not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PersonRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_person(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Person", &holding_slug)}
            section { class: "ppl-card", aria_label: "Person record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(person)) => person_detail(person),
                    View::Ready(None) => not_found("Person not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RunList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_runs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_run(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (run_rows(page), None),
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
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll runs", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll runs",
                h2 { class: "ppl-h2", "Payroll runs" }
                if waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No payroll runs yet" }
                        p { class: "ppl-muted", "New payroll runs will appear here as soon as they arrive." }
                    }
                }
                div { class: "ppl-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ppl-row ppl-row-active" } else { "ppl-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ppl-row-title", "{row.title}" }
                                span { class: "ppl-row-sub", "{row.sub}" }
                            }
                            span { class: "ppl-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "ppl-card", aria_label: "Payroll run record",
                    h2 { class: "ppl-h2", "Payroll run {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(run)) => run_detail(run),
                        View::Ready(None) => not_found("Payroll run not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RunRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_run(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll run", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll run record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(run)) => run_detail(run),
                    View::Ready(None) => not_found("Payroll run not found"),
                }
            }
        }
    }
}
