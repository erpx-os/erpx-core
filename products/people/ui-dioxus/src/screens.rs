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

pub fn is_restricted(person: &Person) -> bool {
    person.name.trim().is_empty()
        && person.email.trim().is_empty()
        && person.job_title.trim().is_empty()
        && person.branch.trim().is_empty()
        && person.state.trim().is_empty()
}

fn distinct(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let value = value.trim().to_owned();
        if !value.is_empty() && !out.contains(&value) {
            out.push(value);
        }
    }
    out.sort();
    out
}

pub fn branches_of(page: &PersonPage) -> Vec<String> {
    distinct(page.items.iter().map(|person| person.branch.clone()))
}

pub fn states_of(page: &PersonPage) -> Vec<String> {
    distinct(page.items.iter().map(|person| person.state.clone()))
}

pub fn filter_people(page: &PersonPage, query: &str, branch: &str, state: &str) -> Vec<Person> {
    let needle = query.trim().to_lowercase();
    let branch = branch.trim();
    let state = state.trim();
    page.items
        .iter()
        .filter(|person| branch.is_empty() || person.branch == branch)
        .filter(|person| state.is_empty() || person.state.eq_ignore_ascii_case(state))
        .filter(|person| {
            needle.is_empty()
                || [person.id.as_str(), person.name.as_str(), person.email.as_str(), person.job_title.as_str(), person.branch.as_str(), person.state.as_str()]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn run_states_of(page: &RunPage) -> Vec<String> {
    distinct(page.items.iter().map(|run| run.state.clone()))
}

pub fn filter_runs(page: &RunPage, query: &str, state: &str) -> Vec<Run> {
    let needle = query.trim().to_lowercase();
    let state = state.trim();
    page.items
        .iter()
        .filter(|run| state.is_empty() || run.state.eq_ignore_ascii_case(state))
        .filter(|run| {
            needle.is_empty()
                || [
                    run.id.as_str(),
                    run.period_start.as_str(),
                    run.period_end.as_str(),
                    run.pay_date.as_str(),
                    run.currency.as_str(),
                    run.state.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub const PAGE_SIZE: usize = 20;

pub fn page_count(total: usize) -> usize {
    if total == 0 {
        0
    } else {
        total.div_ceil(PAGE_SIZE)
    }
}

pub fn clamp_page(total: usize, page: usize) -> usize {
    let count = page_count(total);
    if count == 0 {
        0
    } else {
        page.min(count - 1)
    }
}

pub fn page_slice<T: Clone>(items: &[T], page: usize) -> Vec<T> {
    let page = clamp_page(items.len(), page);
    let start = page * PAGE_SIZE;
    if start >= items.len() {
        return Vec::new();
    }
    let end = (start + PAGE_SIZE).min(items.len());
    items[start..end].to_vec()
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

fn restricted_notice() -> Element {
    rsx! {
        div { class: "ppl-notice", role: "note",
            p { class: "ppl-notice-title", "Restricted profile" }
            p { class: "ppl-muted", "The full personnel record is restricted for your access. Only the personnel reference is available." }
        }
    }
}

fn directory_detail(person: &Person, note: &str, retry: Callback<()>, show_retry: bool) -> Element {
    rsx! {
        div {
            p { class: "ppl-notice-text", role: "note", "{note}" }
            if show_retry {
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try full record again"
                }
            }
            {person_detail(person)}
        }
    }
}

fn run_directory_detail(run: &Run, note: &str, retry: Callback<()>, show_retry: bool) -> Element {
    rsx! {
        div {
            p { class: "ppl-notice-text", role: "note", "{note}" }
            if show_retry {
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try full record again"
                }
            }
            {run_detail(run)}
        }
    }
}

fn pager(total: usize, page: usize, prev: Callback<()>, next: Callback<()>) -> Element {
    let count = page_count(total);
    let page = clamp_page(total, page);
    let label = page + 1;
    rsx! {
        if count > 1 {
            div { class: "ppl-pager",
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    disabled: page == 0,
                    onclick: move |_| prev.call(()),
                    "Previous"
                }
                span { class: "ppl-pager-label", aria_live: "polite", "Page {label} of {count}" }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    disabled: page + 1 >= count,
                    onclick: move |_| next.call(()),
                    "Next"
                }
            }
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
    let mut query = use_signal(String::new);
    let mut branch_pick = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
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
    let query_text = query.read().clone();
    let branch_text = branch_pick.read().clone();
    let state_text = state_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty()
        || !branch_text.trim().is_empty()
        || !state_text.trim().is_empty();
    let (page_people, branches, states) = match view((*got).as_ref()) {
        View::Ready(page) => (
            filter_people(page, &query_text, &branch_text, &state_text),
            branches_of(page),
            states_of(page),
        ),
        _ => (Vec::new(), Vec::new(), Vec::new()),
    };
    let total = match view((*got).as_ref()) {
        View::Ready(page) => page.items.len(),
        _ => 0,
    };
    let filtered_total = page_people.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(_) => (
            page_slice(&page_people, page_now)
                .iter()
                .map(person_row)
                .collect::<Vec<Row>>(),
            None,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let listed = match (&want, view((*got).as_ref())) {
        (Some(id), View::Ready(page)) => find_person(page, id).cloned(),
        _ => None,
    };
    let got_record = record.read();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        branch_pick.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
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
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "ppl-filters", role: "search",
                        div { class: "ppl-filter",
                            label { class: "ppl-label", r#for: "ppl-search", "Search people" }
                            input {
                                id: "ppl-search",
                                class: "ppl-input",
                                r#type: "search",
                                placeholder: "Name, email, job, branch or state",
                                value: "{query_text}",
                                oninput: move |event| {
                                    query.set(event.value());
                                    page_no.set(0);
                                },
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                        page_no.set(0);
                                    }
                                },
                            }
                        }
                        if branches.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-branch", "Branch" }
                                select {
                                    id: "ppl-branch",
                                    class: "ppl-input",
                                    value: "{branch_text}",
                                    onchange: move |event| {
                                        branch_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All branches" }
                                    for branch in branches.clone() {
                                        option { key: "{branch}", value: "{branch}", "{branch}" }
                                    }
                                }
                            }
                        }
                        if states.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-state", "State" }
                                select {
                                    id: "ppl-state",
                                    class: "ppl-input",
                                    value: "{state_text}",
                                    onchange: move |event| {
                                        state_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All states" }
                                    for state in states.clone() {
                                        option { key: "{state}", value: "{state}", "{state}" }
                                    }
                                }
                            }
                        }
                        if filtered_active {
                            button {
                                class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                onclick: move |_| clear_filters.call(()),
                                "Clear search"
                            }
                        }
                    }
                    p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} people" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No people yet" }
                        p { class: "ppl-muted", "People will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No people match" }
                        p { class: "ppl-muted", "Try a different search or clear the filters." }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| clear_filters.call(()),
                            "Clear search"
                        }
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
                if !waiting && list_error.is_none() {
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
            }
            if let Some(id) = &want {
                section { class: "ppl-card ppl-detail", aria_label: "Person record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Person {id}" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| picked.set(None),
                            "Close"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => match &listed {
                            Some(person) => directory_detail(person, "Loading full record…", retry_record, false),
                            None => rsx! { p { class: "ppl-muted", "Loading…" } },
                        },
                        View::Fail(error) => match (&listed, error) {
                            (Some(_), &PeopleError::Unauthorized) => fail_block(error, retry_record),
                            (Some(person), _) => directory_detail(person, "Full record unavailable. Showing directory details.", retry_record, true),
                            (None, _) => fail_block(error, retry_record),
                        },
                        View::Ready(Some(person)) => {
                            if is_restricted(person) {
                                rsx! {
                                    {restricted_notice()}
                                    dl { class: "ppl-fields",
                                        div { class: "ppl-field", dt { "Person ID" } dd { "{person.id}" } }
                                    }
                                }
                            } else {
                                person_detail(person)
                            }
                        }
                        View::Ready(None) => match &listed {
                            Some(person) => directory_detail(person, "Full record not found. Showing directory details.", retry_record, true),
                            None => not_found("Person not found"),
                        },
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
                    View::Ready(Some(person)) => {
                        if is_restricted(person) {
                            rsx! {
                                {restricted_notice()}
                                dl { class: "ppl-fields",
                                    div { class: "ppl-field", dt { "Person ID" } dd { "{person.id}" } }
                                }
                            }
                        } else {
                            person_detail(person)
                        }
                    }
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
    let mut query = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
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
    let query_text = query.read().clone();
    let state_text = state_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty() || !state_text.trim().is_empty();
    let (page_runs, state_options) = match view((*got).as_ref()) {
        View::Ready(page) => (filter_runs(page, &query_text, &state_text), run_states_of(page)),
        _ => (Vec::new(), Vec::new()),
    };
    let total = match view((*got).as_ref()) {
        View::Ready(page) => page.items.len(),
        _ => 0,
    };
    let filtered_total = page_runs.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(_) => (
            page_slice(&page_runs, page_now)
                .iter()
                .map(run_row)
                .collect::<Vec<Row>>(),
            None,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let listed = match (&want, view((*got).as_ref())) {
        (Some(id), View::Ready(page)) => find_run(page, id).cloned(),
        _ => None,
    };
    let got_record = record.read();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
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
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "ppl-filters", role: "search",
                        div { class: "ppl-filter",
                            label { class: "ppl-label", r#for: "ppl-run-search", "Search payroll runs" }
                            input {
                                id: "ppl-run-search",
                                class: "ppl-input",
                                r#type: "search",
                                placeholder: "Period, pay date, currency or state",
                                value: "{query_text}",
                                oninput: move |event| {
                                    query.set(event.value());
                                    page_no.set(0);
                                },
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                        page_no.set(0);
                                    }
                                },
                            }
                        }
                        if state_options.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-run-state", "State" }
                                select {
                                    id: "ppl-run-state",
                                    class: "ppl-input",
                                    value: "{state_text}",
                                    onchange: move |event| {
                                        state_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All states" }
                                    for state in state_options.clone() {
                                        option { key: "{state}", value: "{state}", "{state}" }
                                    }
                                }
                            }
                        }
                        if filtered_active {
                            button {
                                class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                onclick: move |_| clear_filters.call(()),
                                "Clear search"
                            }
                        }
                    }
                    p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} payroll runs" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No payroll runs yet" }
                        p { class: "ppl-muted", "New payroll runs will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No payroll runs match" }
                        p { class: "ppl-muted", "Try a different search or clear the filters." }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| clear_filters.call(()),
                            "Clear search"
                        }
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
                if !waiting && list_error.is_none() {
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
            }
            if let Some(id) = &want {
                section { class: "ppl-card ppl-detail", aria_label: "Payroll run record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Payroll run {id}" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| picked.set(None),
                            "Close"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => match &listed {
                            Some(run) => run_directory_detail(run, "Loading full record…", retry_record, false),
                            None => rsx! { p { class: "ppl-muted", "Loading…" } },
                        },
                        View::Fail(error) => match (&listed, error) {
                            (Some(_), &PeopleError::Unauthorized) => fail_block(error, retry_record),
                            (Some(run), _) => run_directory_detail(run, "Full record unavailable. Showing directory details.", retry_record, true),
                            (None, _) => fail_block(error, retry_record),
                        },
                        View::Ready(Some(run)) => run_detail(run),
                        View::Ready(None) => match &listed {
                            Some(run) => run_directory_detail(run, "Full record not found. Showing directory details.", retry_record, true),
                            None => not_found("Payroll run not found"),
                        },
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
