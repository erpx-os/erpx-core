use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    BenefitDependent, BenefitDetail, BenefitElection, BenefitPlan, BenefitPurchase,
    BenefitWindow, BenefitWorkspace, LEAVE_DECIDE_ACTIONS, LeaveCancel, LeaveCommand,
    LeaveCreate, LeaveDetail, LeaveItem, LeavePreview, LeavePreviewRequest, LeaveSummary,
    OvertimeCommand, OvertimeDetails, OvertimeItem, OvertimePage, OvertimePreview,
    OvertimePreviewRequest, PayslipDetail, PayslipItem, PayslipPage, PeopleError, PeoplePort,
    Person, PersonPage, PersonProfile, ProfileFields, Run, RunPage, date_span, key_ok,
    segment_ok, valid_date, valid_local_time,
};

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

pub fn is_restricted(person: &Person) -> bool {
    person.name.trim().is_empty()
        && person.email.trim().is_empty()
        && person.job_title.trim().is_empty()
        && person.branch.trim().is_empty()
        && person.state.trim().is_empty()
}

pub fn selected_person(person: &Person, id: &str) -> bool {
    person.id == id
}

pub fn selected_run(run: &Run, id: &str) -> bool {
    run.id == id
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

pub fn profile_rows(fields: &ProfileFields) -> Vec<(String, String)> {
    [
        ("Name", &fields.name),
        ("Email", &fields.email),
        ("Work email", &fields.work_email),
        ("Phone", &fields.phone),
        ("Work phone", &fields.work_phone),
        ("Job title", &fields.job_title),
        ("Worker type", &fields.worker_type),
        ("Employment type", &fields.employment_type),
        ("Level", &fields.level_name),
        ("Start date", &fields.start_date),
        ("End date", &fields.end_date),
        ("Engagement status", &fields.engagement_status),
    ]
    .into_iter()
    .filter(|(_, value)| !value.trim().is_empty())
    .map(|(label, value)| (label.to_owned(), value.clone()))
    .collect()
}

fn profile_view(profile: &PersonProfile) -> Element {
    let tabs = profile.tabs.join(" · ");
    match &profile.fields {
        Some(fields) => rsx! {
            div {
                p { class: "ppl-label ppl-section-label", "Full profile" }
                dl { class: "ppl-fields",
                    for (label, value) in profile_rows(fields) {
                        div { class: "ppl-field", key: "{label}", dt { "{label}" } dd { "{value}" } }
                    }
                }
                p { class: "ppl-muted", "Sections: {tabs}" }
            }
        },
        None => rsx! {
            div {
                {restricted_notice()}
                p { class: "ppl-muted", "Sections: {tabs}" }
            }
        },
    }
}

fn profile_block(
    id: &str,
    asked: &Option<String>,
    paired: &Option<(String, Result<PersonProfile, PeopleError>)>,
    ready: bool,
    open: Callback<String>,
    retry: Callback<()>,
) -> Element {
    if !ready {
        return rsx! {};
    }
    match (asked.as_deref(), paired) {
        (Some(asked_id), Some((pid, Ok(profile))))
            if asked_id == id && pid.as_str() == id =>
        {
            profile_view(profile)
        }
        (Some(asked_id), Some((pid, Err(error)))) if asked_id == id && pid.as_str() == id => {
            fail_block(error, retry)
        }
        (Some(asked_id), None) if asked_id == id => {
            rsx! { p { class: "ppl-muted", "Loading full profile…" } }
        }
        _ => {
            let owned = id.to_owned();
            rsx! {
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| open.call(owned.clone()),
                        "View full profile"
                    }
                }
            }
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
    let mut profile_for = use_signal(|| None::<String>);
    let third = port.clone();
    let profile = use_resource(move || {
        let p = third.clone();
        async move {
            match profile_for.read().clone() {
                Some(pid) => Some((pid.clone(), p.get_person_profile(&pid).await)),
                None => None,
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
    let asked = profile_for.read().clone();
    let got_profile = profile.read();
    let profile_paired = (*got_profile).clone().flatten();
    let profile_ready = match (&want, view((*got_record).as_ref())) {
        (Some(pid), View::Ready(Some(person))) => selected_person(person, pid),
        _ => false,
    };
    let view_profile = {
        let prof = profile;
        Callback::new(move |pid: String| {
            profile_for.set(Some(pid));
            let mut r = prof;
            r.restart();
        })
    };
    let retry_profile = Callback::new(move |_: ()| {
        let mut r = profile;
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
                        View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(person)) => {
                            if !selected_person(person, id) {
                                rsx! { p { class: "ppl-muted", "Loading…" } }
                            } else if is_restricted(person) {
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
                    {profile_block(id, &asked, &profile_paired, profile_ready, view_profile, retry_profile)}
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
        async move { p.get_person(&want).await }
    });
    let mut profile_for = use_signal(|| None::<String>);
    let second = port.clone();
    let want_profile = id.clone();
    let profile = use_resource(move || {
        let p = second.clone();
        let want_profile = want_profile.clone();
        async move {
            match profile_for.read().clone() {
                Some(pid) if pid == want_profile => {
                    Some((pid.clone(), p.get_person_profile(&pid).await))
                }
                _ => None,
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let asked = profile_for.read().clone();
    let got_profile = profile.read();
    let profile_paired = (*got_profile).clone().flatten();
    let profile_ready = match view((*got).as_ref()) {
        View::Ready(Some(person)) => selected_person(person, &id),
        _ => false,
    };
    let view_profile = {
        let prof = profile;
        let target = id.clone();
        Callback::new(move |pid: String| {
            if pid == target {
                profile_for.set(Some(pid));
                let mut r = prof;
                r.restart();
            }
        })
    };
    let retry_profile = Callback::new(move |_: ()| {
        let mut r = profile;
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
                        if !selected_person(person, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else if is_restricted(person) {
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
                {profile_block(&id, &asked, &profile_paired, profile_ready, view_profile, retry_profile)}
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
                        View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(run)) => {
                            if !selected_run(run, id) {
                                rsx! { p { class: "ppl-muted", "Loading…" } }
                            } else {
                                run_detail(run)
                            }
                        }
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
        async move { p.get_run(&want).await }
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
                    View::Ready(Some(run)) => {
                        if !selected_run(run, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else {
                            run_detail(run)
                        }
                    }
                    View::Ready(None) => not_found("Payroll run not found"),
                }
            }
        }
    }
}

pub const SEGMENTS: [&str; 3] = ["full", "first_half", "second_half"];

pub fn segment_label(segment: &str) -> String {
    match segment {
        "full" => "Full day".to_owned(),
        "first_half" => "First half".to_owned(),
        "second_half" => "Second half".to_owned(),
        other => other.to_owned(),
    }
}

pub fn units_text(units: f64) -> String {
    if units.fract() == 0.0 {
        format!("{}", units as i64)
    } else {
        format!("{units}")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeaveForm {
    pub leave_type_id: String,
    pub start_date: String,
    pub end_date: String,
    pub start_segment: String,
    pub end_segment: String,
    pub handover_note: String,
}

impl LeaveForm {
    pub fn new() -> Self {
        Self {
            leave_type_id: String::new(),
            start_date: String::new(),
            end_date: String::new(),
            start_segment: "full".to_owned(),
            end_segment: "full".to_owned(),
            handover_note: String::new(),
        }
    }

    pub fn request(&self) -> LeavePreviewRequest {
        LeavePreviewRequest {
            leave_type_id: self.leave_type_id.trim().to_owned(),
            start_date: self.start_date.trim().to_owned(),
            end_date: self.end_date.trim().to_owned(),
            start_segment: self.start_segment.trim().to_owned(),
            end_segment: self.end_segment.trim().to_owned(),
        }
    }

    pub fn error(&self, summary: &LeaveSummary) -> Option<String> {
        if summary.setup_required {
            return Some(
                summary
                    .setup_message
                    .clone()
                    .unwrap_or_else(|| "Leave setup is required before you can request leave.".to_owned()),
            );
        }
        if self.leave_type_id.trim().is_empty() {
            return Some("Choose a leave type.".to_owned());
        }
        if !summary
            .balances
            .iter()
            .any(|balance| balance.id == self.leave_type_id.trim())
        {
            return Some("Choose a leave type that is available to you.".to_owned());
        }
        if !valid_date(self.start_date.trim()) || !valid_date(self.end_date.trim()) {
            return Some("Use valid first and last days.".to_owned());
        }
        if self.end_date.trim() < self.start_date.trim() {
            return Some("Last day must be on or after the first day.".to_owned());
        }
        match date_span(self.start_date.trim(), self.end_date.trim()) {
            Some(span) if span <= 365 => {}
            _ => {
                return Some("A request can cover at most 366 calendar dates.".to_owned());
            }
        }
        if !segment_ok(self.start_segment.trim()) || !segment_ok(self.end_segment.trim()) {
            return Some("Choose a valid day portion.".to_owned());
        }
        if self.handover_note.trim().chars().count() > 2048 {
            return Some("Handover note is too long.".to_owned());
        }
        None
    }

    pub fn ok(&self, summary: &LeaveSummary) -> bool {
        self.error(summary).is_none()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveDraft {
    pub create: LeaveCreate,
    pub key: String,
}

fn mint_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("people-leave:{nonce}");
    if key_ok(&key) {
        Some(key)
    } else {
        None
    }
}

pub fn evidence_before_submit(preview: &LeavePreview) -> bool {
    preview.evidence_required && preview.evidence_due_stage == "before_submit"
}

pub fn plan_leave(
    current: &Option<LeaveDraft>,
    form: &LeaveForm,
    preview: &LeavePreview,
    submit: bool,
) -> Option<LeaveDraft> {
    if !preview.can_submit {
        return None;
    }
    if submit && evidence_before_submit(preview) {
        return None;
    }
    if preview.leave_type_id != form.leave_type_id.trim() {
        return None;
    }
    let days = preview.days.len() as i64;
    if !(1..=365).contains(&days) {
        return None;
    }
    if !preview.units.is_finite() || preview.units <= 0.0 || preview.units > 365.0 {
        return None;
    }
    if preview.policy_id.trim().is_empty() || !preview.evidence.is_object() {
        return None;
    }
    let create = LeaveCreate {
        leave_type_id: form.leave_type_id.trim().to_owned(),
        start_date: form.start_date.trim().to_owned(),
        end_date: form.end_date.trim().to_owned(),
        start_segment: form.start_segment.trim().to_owned(),
        end_segment: form.end_segment.trim().to_owned(),
        handover_note: form.handover_note.trim().to_owned(),
        days,
        calculated_units: preview.units,
        policy_version_id: preview.policy_id.clone(),
        evidence: preview.evidence.clone(),
        submit,
    };
    if let Some(held) = current {
        if held.create == create && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key()?;
    Some(LeaveDraft { create, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCancelDraft {
    pub req: LeaveCancel,
    pub key: String,
}

fn mint_cancel_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("people-leave-cancel:{nonce}");
    if key_ok(&key) {
        Some(key)
    } else {
        None
    }
}

pub fn can_cancel(detail: &LeaveDetail) -> bool {
    detail
        .permitted_actions
        .iter()
        .any(|action| action == "cancel")
}

pub fn cancel_needs_reason(detail: &LeaveDetail) -> bool {
    detail.state == "approved"
}

pub fn plan_cancel(
    current: &Option<LeaveCancelDraft>,
    detail: &LeaveDetail,
    asked_id: &str,
    reason: &str,
) -> Option<LeaveCancelDraft> {
    if detail.id != asked_id || !can_cancel(detail) || detail.version < 1 {
        return None;
    }
    let reason = reason.trim().to_owned();
    if cancel_needs_reason(detail) && reason.is_empty() {
        return None;
    }
    if reason.encode_utf16().count() > 2048 {
        return None;
    }
    let req = LeaveCancel {
        id: detail.id.clone(),
        reason,
        expected_version: detail.version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_cancel_key()?;
    Some(LeaveCancelDraft { req, key })
}

pub fn can_leave_decide(detail: &LeaveDetail, action: &str) -> bool {
    LEAVE_DECIDE_ACTIONS.contains(&action)
        && detail
            .permitted_actions
            .iter()
            .any(|seen| seen == action)
}

pub fn leave_decide_actions(detail: &LeaveDetail) -> Vec<&'static str> {
    LEAVE_DECIDE_ACTIONS
        .iter()
        .copied()
        .filter(|action| can_leave_decide(detail, action))
        .collect()
}

fn leave_decide_label(action: &str) -> &'static str {
    match action {
        "approve" => "Approve",
        "reject" => "Reject",
        "override_approve" => "Override approve",
        "override_reject" => "Override reject",
        "approve_cancellation" => "Approve cancellation",
        "reject_cancellation" => "Reject cancellation",
        _ => "Update request",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveDecideDraft {
    pub req: LeaveCommand,
    pub key: String,
}

fn mint_decide_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("people-leave-decide:{nonce}");
    if key_ok(&key) {
        Some(key)
    } else {
        None
    }
}

pub fn plan_leave_decide(
    current: &Option<LeaveDecideDraft>,
    detail: &LeaveDetail,
    asked_id: &str,
    action: &str,
    note: &str,
) -> Option<LeaveDecideDraft> {
    if detail.id != asked_id || !can_leave_decide(detail, action) || detail.version < 1 {
        return None;
    }
    let note = note.trim().to_owned();
    if note.encode_utf16().count() > 2048 {
        return None;
    }
    let req = LeaveCommand {
        id: detail.id.clone(),
        action: action.to_owned(),
        expected_version: detail.version,
        note,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_decide_key()?;
    Some(LeaveDecideDraft { req, key })
}

fn leave_item_row(item: &LeaveItem) -> Row {
    let title = item
        .leave_type_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| item.number.clone());
    let end = item.end_date.as_deref().unwrap_or(&item.start_date);
    let range = if end == item.start_date {
        item.start_date.clone()
    } else {
        format!("{} – {end}", item.start_date)
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[&item.state, &range]),
        amount: units_text(item.units.unwrap_or(item.days as f64)),
    }
}

#[allow(non_snake_case)]
pub fn LeaveList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.get_leave_summary().await }
    });
    let mut type_pick = use_signal(String::new);
    let mut first_day = use_signal(String::new);
    let mut last_day = use_signal(String::new);
    let mut first_part = use_signal(|| "full".to_owned());
    let mut last_part = use_signal(|| "full".to_owned());
    let mut note_text = use_signal(String::new);
    let mut preview_req = use_signal(|| None::<LeavePreviewRequest>);
    let mut held = use_signal(|| None::<LeaveDraft>);
    let mut action_error = use_signal(String::new);
    let second = port.clone();
    let preview = use_resource(move || {
        let p = second.clone();
        async move {
            match preview_req.read().clone() {
                Some(req) => Some((req.clone(), p.preview_leave(&req).await)),
                None => None,
            }
        }
    });
    let third = port.clone();
    let create = use_resource(move || {
        let p = third.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.create_leave(&draft.create, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut manage_for = use_signal(|| None::<String>);
    let mut cancel_reason = use_signal(String::new);
    let mut cancel_held = use_signal(|| None::<LeaveCancelDraft>);
    let mut cancel_error = use_signal(String::new);
    let mut decide_note = use_signal(String::new);
    let mut decide_held = use_signal(|| None::<LeaveDecideDraft>);
    let mut decide_error = use_signal(String::new);
    let fourth = port.clone();
    let detail = use_resource(move || {
        let p = fourth.clone();
        async move {
            match manage_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_leave(&mid).await)),
                None => None,
            }
        }
    });
    let fifth = port.clone();
    let cancel = use_resource(move || {
        let p = fifth.clone();
        async move {
            match cancel_held.read().clone() {
                Some(draft) => {
                    let result = p.cancel_leave(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let sixth = port.clone();
    let decide = use_resource(move || {
        let p = sixth.clone();
        async move {
            match decide_held.read().clone() {
                Some(draft) => {
                    let result = p.decide_leave(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = list.read();
    let (summary_val, summary_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let summary_waiting = (*got).is_none();
    let form = LeaveForm {
        leave_type_id: type_pick.read().clone(),
        start_date: first_day.read().clone(),
        end_date: last_day.read().clone(),
        start_segment: first_part.read().clone(),
        end_segment: last_part.read().clone(),
        handover_note: note_text.read().clone(),
    };
    let want_req = form.request();
    let got_preview = preview.read();
    let preview_value = (*got_preview).clone().flatten();
    let preview_match = match preview_value.as_ref() {
        Some((snap, result)) if *snap == want_req => Some(result.clone()),
        _ => None,
    };
    let preview_ready = match &preview_match {
        Some(Ok(preview_val)) if summary_val.is_some() => Some(preview_val.clone()),
        _ => None,
    };
    let preview_error = match &preview_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let preview_waiting = preview_req.read().is_some() && (*got_preview).is_none();
    let held_now = held.read().clone();
    let got_create = create.read();
    let create_paired = (*got_create).clone().flatten();
    let create_result = match (&create_paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let created = match &create_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let create_error = match &create_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let creating = held_now.is_some() && create_result.is_none();
    let busy = preview_waiting || creating;
    let form_ok = summary_val
        .as_ref()
        .map(|summary| form.ok(summary))
        .unwrap_or(false);
    let form_hint = match &summary_val {
        Some(summary)
            if !form.leave_type_id.trim().is_empty()
                || !form.start_date.trim().is_empty()
                || !form.end_date.trim().is_empty() =>
        {
            form.error(summary)
        }
        _ => None,
    };
    let action_text = action_error.read().clone();
    let retry_summary = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = preview;
        r.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut r = create;
        r.restart();
    });
    let review_now = {
        let form_now = form.clone();
        let summary_now = summary_val.clone();
        let preview_res = preview;
        let create_res = create;
        Callback::new(move |_: ()| {
            action_error.set(String::new());
            let ready = summary_now
                .as_ref()
                .map(|summary| form_now.ok(summary))
                .unwrap_or(false);
            if !ready {
                return;
            }
            preview_req.set(Some(form_now.request()));
            held.set(None);
            let mut c = create_res;
            c.restart();
            let mut r = preview_res;
            r.restart();
        })
    };
    let edit_details = {
        let preview_res = preview;
        Callback::new(move |_: ()| {
            preview_req.set(None);
            let mut r = preview_res;
            r.restart();
        })
    };
    let submit_now = {
        let form_now = form.clone();
        let preview_now = preview_ready.clone();
        let create_res = create;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*create_res.read()).is_none() {
                return;
            }
            action_error.set(String::new());
            let Some(preview_val) = preview_now.clone() else {
                return;
            };
            let held_now = held.read().clone();
            match plan_leave(&held_now, &form_now, &preview_val, true) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = create_res;
                    r.restart();
                }
                None => {
                    action_error.set(
                        "This request cannot be sent yet. Review the calculation and try again."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let save_now = {
        let form_now = form.clone();
        let preview_now = preview_ready.clone();
        let create_res = create;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*create_res.read()).is_none() {
                return;
            }
            action_error.set(String::new());
            let Some(preview_val) = preview_now.clone() else {
                return;
            };
            let held_now = held.read().clone();
            match plan_leave(&held_now, &form_now, &preview_val, false) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = create_res;
                    r.restart();
                }
                None => {
                    action_error.set(
                        "This request cannot be sent yet. Review the calculation and try again."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let manage_id = manage_for.read().clone();
    let got_detail = detail.read();
    let detail_paired = (*got_detail).clone().flatten();
    let detail_match = match (&detail_paired, &manage_id) {
        (Some((mid, result)), Some(want)) if mid == want => Some(result.clone()),
        _ => None,
    };
    let detail_ready = match &detail_match {
        Some(Ok(found)) => Some(found.clone()),
        _ => None,
    };
    let detail_error = match &detail_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cancel_held_now = cancel_held.read().clone();
    let got_cancel = cancel.read();
    let cancel_paired = (*got_cancel).clone().flatten();
    let cancel_result = match (&cancel_paired, &cancel_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let cancelled = match &cancel_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let cancel_call_error = match &cancel_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cancelling = cancel_held_now.is_some() && cancel_result.is_none();
    let cancel_reason_text = cancel_reason.read().clone();
    let cancel_note = cancel_error.read().clone();
    let decide_held_now = decide_held.read().clone();
    let got_decide = decide.read();
    let decide_paired = (*got_decide).clone().flatten();
    let decide_result = match (&decide_paired, &decide_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let decided = match &decide_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let decide_call_error = match &decide_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let deciding = decide_held_now.is_some() && decide_result.is_none();
    let decide_note_text = decide_note.read().clone();
    let decide_note_err = decide_error.read().clone();
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let retry_cancel = Callback::new(move |_: ()| {
        let mut r = cancel;
        r.restart();
    });
    let retry_decide = Callback::new(move |_: ()| {
        let mut r = decide;
        r.restart();
    });
    let manage_now = {
        let detail_res = detail;
        let cancel_res = cancel;
        let decide_res = decide;
        Callback::new(move |id: String| {
            manage_for.set(Some(id));
            cancel_reason.set(String::new());
            cancel_held.set(None);
            cancel_error.set(String::new());
            decide_note.set(String::new());
            decide_held.set(None);
            decide_error.set(String::new());
            let mut e = decide_res;
            e.restart();
            let mut c = cancel_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let reload_detail = {
        let detail_res = detail;
        let cancel_res = cancel;
        let decide_res = decide;
        Callback::new(move |_: ()| {
            cancel_held.set(None);
            cancel_error.set(String::new());
            decide_held.set(None);
            decide_error.set(String::new());
            let mut e = decide_res;
            e.restart();
            let mut c = cancel_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let close_manage = {
        let detail_res = detail;
        let cancel_res = cancel;
        let decide_res = decide;
        let list_res = list;
        Callback::new(move |refresh: bool| {
            manage_for.set(None);
            cancel_reason.set(String::new());
            cancel_held.set(None);
            cancel_error.set(String::new());
            decide_note.set(String::new());
            decide_held.set(None);
            decide_error.set(String::new());
            let mut e = decide_res;
            e.restart();
            let mut c = cancel_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
            if refresh {
                let mut l = list_res;
                l.restart();
            }
        })
    };
    let confirm_cancel = {
        let cancel_res = cancel;
        let ready = detail_ready.clone();
        let want = manage_id.clone();
        let reason_now = cancel_reason_text.clone();
        let done_now = cancelled.clone();
        Callback::new(move |_: ()| {
            if cancel_held.read().is_some() && (*cancel_res.read()).is_none() {
                return;
            }
            if done_now.is_some() {
                return;
            }
            cancel_error.set(String::new());
            let (Some(found), Some(want_id)) = (&ready, &want) else {
                return;
            };
            let held_now = cancel_held.read().clone();
            match plan_cancel(&held_now, found, want_id, &reason_now) {
                Some(draft) => {
                    cancel_held.set(Some(draft));
                    let mut r = cancel_res;
                    r.restart();
                }
                None => {
                    cancel_error.set(
                        if cancel_needs_reason(found) && reason_now.trim().is_empty() {
                            "Explain why this approved leave should be cancelled."
                        } else {
                            "This request cannot be cancelled. Reload it and try again."
                        }
                        .to_owned(),
                    );
                }
            }
        })
    };
    let confirm_decide = {
        let decide_res = decide;
        let ready = detail_ready.clone();
        let want = manage_id.clone();
        let note_now = decide_note_text.clone();
        let done_now = decided.clone();
        Callback::new(move |action: String| {
            if decide_held.read().is_some() && (*decide_res.read()).is_none() {
                return;
            }
            if done_now.is_some() {
                return;
            }
            decide_error.set(String::new());
            let (Some(found), Some(want_id)) = (&ready, &want) else {
                return;
            };
            let held_now = decide_held.read().clone();
            match plan_leave_decide(&held_now, found, want_id, &action, &note_now) {
                Some(draft) => {
                    decide_held.set(Some(draft));
                    let mut r = decide_res;
                    r.restart();
                }
                None => {
                    decide_error.set(
                        "This request cannot be updated here. Reload it and try again."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let new_request = {
        let list_res = list;
        let preview_res = preview;
        let create_res = create;
        Callback::new(move |_: ()| {
            type_pick.set(String::new());
            first_day.set(String::new());
            last_day.set(String::new());
            first_part.set("full".to_owned());
            last_part.set("full".to_owned());
            note_text.set(String::new());
            preview_req.set(None);
            held.set(None);
            action_error.set(String::new());
            let mut p = preview_res;
            p.restart();
            let mut c = create_res;
            c.restart();
            let mut l = list_res;
            l.restart();
        })
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Leave", &holding_slug)}
            section { class: "ppl-card", aria_label: "Your leave",
                h2 { class: "ppl-h2", "Your leave" }
                if summary_waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &summary_error {
                    {fail_block(error, retry_summary)}
                }
                if let Some(summary) = &summary_val {
                    if summary.setup_required {
                        div { class: "ppl-notice", role: "note",
                            p { class: "ppl-notice-title", "Leave setup required" }
                            p { class: "ppl-muted", "{summary.setup_message.clone().unwrap_or_else(|| \"Leave setup is required before you can request leave.\".to_owned())}" }
                        }
                    }
                    if summary.policy_id.is_some() && !summary.policy_name.is_empty() {
                        p { class: "ppl-muted", "{summary.policy_name} · version {summary.policy_version}" }
                    }
                    if !summary.balances.is_empty() {
                        p { class: "ppl-label ppl-section-label", "Leave balances" }
                        div { class: "ppl-rows",
                            for balance in summary.balances.clone() {
                                div { class: "ppl-row ppl-row-static", key: "{balance.id}",
                                    span {
                                        span { class: "ppl-row-title", "{balance.name}" }
                                        span { class: "ppl-row-sub", "{balance.code}" }
                                    }
                                    span { class: "ppl-row-amount",
                                        if balance.tracked {
                                            "{units_text(balance.available)} available"
                                        } else {
                                            "Untracked entitlement"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    {leave_group(
                        "Upcoming leave",
                        summary.upcoming.clone(),
                        manage_now,
                        &manage_id,
                        cancelling,
                    )}
                    {leave_group(
                        "Pending leave",
                        summary.pending.clone(),
                        manage_now,
                        &manage_id,
                        cancelling,
                    )}
                    {leave_group(
                        "Leave history",
                        summary.history.clone(),
                        manage_now,
                        &manage_id,
                        cancelling,
                    )}
                    if !summary.holidays.is_empty() {
                        p { class: "ppl-label ppl-section-label", "Upcoming holidays" }
                        div { class: "ppl-rows",
                            for holiday in summary.holidays.clone() {
                                div { class: "ppl-row ppl-row-static", key: "{holiday.date}",
                                    span { span { class: "ppl-row-title", "{holiday.name}" } }
                                    span { class: "ppl-row-amount", "{holiday.date}" }
                                }
                            }
                        }
                    }
                    if manage_id.is_some() {
                        div { class: "ppl-days",
                            div { class: "ppl-detail-head",
                                h2 { class: "ppl-h2", "Leave request" }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    disabled: cancelling,
                                    onclick: move |_| close_manage.call(false),
                                    "Close"
                                }
                            }
                            if let Some(found) = &detail_ready {
                                dl { class: "ppl-fields",
                                    div { class: "ppl-field", dt { "Number" } dd { "{found.number}" } }
                                    div { class: "ppl-field", dt { "State" } dd { "{found.state}" } }
                                    div { class: "ppl-field", dt { "First day" } dd { "{found.start_date}" } }
                                    if let Some(end) = &found.end_date {
                                        div { class: "ppl-field", dt { "Last day" } dd { "{end}" } }
                                    }
                                    if let Some(units) = found.units {
                                        div { class: "ppl-field", dt { "Working days" } dd { "{units_text(units)}" } }
                                    }
                                    div { class: "ppl-field", dt { "Days" } dd { "{found.days}" } }
                                    if let Some(cancel_state) = &found.cancellation_state {
                                        div { class: "ppl-field", dt { "Cancellation" } dd { "{cancel_state}" } }
                                    }
                                    if let Some(note) = &found.decision_note {
                                        if !note.trim().is_empty() {
                                            div { class: "ppl-field", dt { "Decision note" } dd { "{note}" } }
                                        }
                                    }
                                }
                                if let Some(done) = &cancelled {
                                    div { class: "ppl-notice", role: "status",
                                        p { class: "ppl-notice-title", "Leave request updated" }
                                        p { class: "ppl-muted",
                                            "Request {done.id} is {done.state}."
                                            if done.cancellation_state.is_some() {
                                                " Cancellation is pending review."
                                            }
                                        }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| close_manage.call(true),
                                            "Back to your leave"
                                        }
                                    }
                                } else if let Some(done) = &decided {
                                    div { class: "ppl-notice", role: "status",
                                        p { class: "ppl-notice-title", "Leave request updated" }
                                        p { class: "ppl-muted",
                                            "Request {done.id} is {done.state}."
                                            if let Some(cancel_state) = &done.cancellation_state {
                                                " Cancellation is {cancel_state}."
                                            }
                                        }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| close_manage.call(true),
                                            "Back to your leave"
                                        }
                                    }
                                } else {
                                    if can_cancel(found) {
                                    p { class: "ppl-muted",
                                        if cancel_needs_reason(found) {
                                            "Cancelling approved leave sends it for cancellation review."
                                        } else {
                                            "Cancelling ends this request."
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-leave-cancel-reason",
                                            if cancel_needs_reason(found) {
                                                "Reason for cancelling (required)"
                                            } else {
                                                "Reason for cancelling (optional)"
                                            }
                                        }
                                        textarea {
                                            id: "ppl-leave-cancel-reason",
                                            class: "ppl-input ppl-textarea",
                                            placeholder: "Explain why this leave should be cancelled.",
                                            value: "{cancel_reason_text}",
                                            disabled: cancelling,
                                            maxlength: "2048",
                                            oninput: move |event| cancel_reason.set(event.value()),
                                        }
                                    }
                                    if !cancel_note.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{cancel_note}" }
                                    }
                                    if let Some(error) = &cancel_call_error {
                                        {fail_block(error, retry_cancel)}
                                        p { class: "ppl-muted", "Retrying sends this same cancellation with the same reference." }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            disabled: cancelling,
                                            onclick: move |_| reload_detail.call(()),
                                            "Reload request"
                                        }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn",
                                            disabled: cancelling,
                                            onclick: move |_| confirm_cancel.call(()),
                                            if cancelling {
                                                "Cancelling…"
                                            } else {
                                                "Cancel leave request"
                                            }
                                        }
                                    }
                                    }
                                    if !leave_decide_actions(found).is_empty() {
                                        p { class: "ppl-label ppl-section-label", "Decide this request" }
                                        p { class: "ppl-muted", "Only actions authorized for your role are shown." }
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-leave-decide-note", "Decision note (optional)" }
                                            textarea {
                                                id: "ppl-leave-decide-note",
                                                class: "ppl-input ppl-textarea",
                                                placeholder: "Add a note for the requester.",
                                                value: "{decide_note_text}",
                                                disabled: deciding,
                                                maxlength: "2048",
                                                oninput: move |event| decide_note.set(event.value()),
                                            }
                                        }
                                        if !decide_note_err.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{decide_note_err}" }
                                        }
                                        if let Some(error) = &decide_call_error {
                                            {fail_block(error, retry_decide)}
                                            p { class: "ppl-muted", "Retrying sends this same decision with the same reference." }
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: deciding,
                                                onclick: move |_| reload_detail.call(()),
                                                "Reload request"
                                            }
                                        }
                                        div { class: "ppl-form-actions",
                                            for action in leave_decide_actions(found) {
                                                button {
                                                    key: "{action}",
                                                    class: "ppl-btn",
                                                    disabled: deciding,
                                                    onclick: move |_| confirm_decide.call(action.to_owned()),
                                                    if deciding {
                                                        "Updating…"
                                                    } else {
                                                        "{leave_decide_label(action)}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if !can_cancel(found) && leave_decide_actions(found).is_empty() {
                                        div { class: "ppl-notice", role: "note",
                                            p { class: "ppl-notice-title", "Cannot cancel here" }
                                            p { class: "ppl-muted", "This request cannot be cancelled from your leave list." }
                                        }
                                    }
                                }
                            } else if let Some(error) = &detail_error {
                                {fail_block(error, retry_detail)}
                            } else {
                                p { class: "ppl-muted", "Loading request…" }
                            }
                        }
                    }
                }
            }
            section { class: "ppl-card", aria_label: "Request leave",
                h2 { class: "ppl-h2", "Request leave" }
                if let Some(done) = &created {
                    div { class: "ppl-notice", role: "status",
                        p { class: "ppl-notice-title", "Leave request saved" }
                        p { class: "ppl-muted", "Request {done.id} is {done.state}." }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| new_request.call(()),
                            "Start a new request"
                        }
                    }
                } else {
                    if let Some(summary) = &summary_val {
                        if !summary.setup_required && summary.balances.is_empty() {
                            p { class: "ppl-muted", "No leave types are available yet. Ask HR to assign a leave policy to your engagement." }
                        }
                        if !summary.setup_required && !summary.balances.is_empty() {
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-type", "Leave type" }
                                    select {
                                        id: "ppl-leave-type",
                                        class: "ppl-input",
                                        value: "{form.leave_type_id}",
                                        disabled: busy,
                                        onchange: move |event| type_pick.set(event.value()),
                                        option { value: "", "Choose a leave type" }
                                        for balance in summary.balances.clone() {
                                            option { key: "{balance.id}", value: "{balance.id}", "{balance.name}" }
                                        }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-first", "First day" }
                                    input {
                                        id: "ppl-leave-first",
                                        class: "ppl-input",
                                        r#type: "date",
                                        value: "{form.start_date}",
                                        disabled: busy,
                                        oninput: move |event| first_day.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-first-part", "Portion" }
                                    select {
                                        id: "ppl-leave-first-part",
                                        class: "ppl-input",
                                        value: "{form.start_segment}",
                                        disabled: busy,
                                        onchange: move |event| first_part.set(event.value()),
                                        for seg in SEGMENTS {
                                            option { key: "{seg}", value: "{seg}", "{segment_label(seg)}" }
                                        }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-last", "Last day" }
                                    input {
                                        id: "ppl-leave-last",
                                        class: "ppl-input",
                                        r#type: "date",
                                        value: "{form.end_date}",
                                        disabled: busy,
                                        oninput: move |event| last_day.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-last-part", "Portion" }
                                    select {
                                        id: "ppl-leave-last-part",
                                        class: "ppl-input",
                                        value: "{form.end_segment}",
                                        disabled: busy,
                                        onchange: move |event| last_part.set(event.value()),
                                        for seg in SEGMENTS {
                                            option { key: "{seg}", value: "{seg}", "{segment_label(seg)}" }
                                        }
                                    }
                                }
                            }
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-leave-note", "Handover note" }
                                textarea {
                                    id: "ppl-leave-note",
                                    class: "ppl-input ppl-textarea",
                                    placeholder: "Share anything your team needs to keep work moving.",
                                    value: "{form.handover_note}",
                                    disabled: busy,
                                    maxlength: "2048",
                                    oninput: move |event| note_text.set(event.value()),
                                }
                            }
                            p { class: "ppl-muted", "Non-working days and assigned holidays are excluded from the total." }
                            if let Some(hint) = &form_hint {
                                p { class: "ppl-error", role: "alert", "{hint}" }
                            }
                            if !action_text.is_empty() {
                                p { class: "ppl-error", role: "alert", "{action_text}" }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: busy || !form_ok,
                                    onclick: move |_| review_now.call(()),
                                    if preview_waiting {
                                        "Calculating…"
                                    } else {
                                        "Review request"
                                    }
                                }
                            }
                        }
                    }
                    if preview_waiting {
                        p { class: "ppl-muted", "Calculating working days…" }
                    }
                    if let Some(error) = &preview_error {
                        {fail_block(error, retry_preview)}
                    }
                    if let Some(pv) = &preview_ready {
                        div {
                            div { class: "ppl-detail-head",
                                h2 { class: "ppl-h2", "Check the calculation" }
                                span { class: "ppl-row-amount", "{units_text(pv.units)} working days" }
                            }
                            p { class: "ppl-muted", "{pv.leave_type_name} · {pv.policy_name} version {pv.policy_version}" }
                            if pv.tracked {
                                div { class: "ppl-rows",
                                    for account in pv.accounts.clone() {
                                        div { class: "ppl-row ppl-row-static", key: "{account.year}",
                                            span {
                                                span { class: "ppl-row-title", "{account.year}" }
                                                span { class: "ppl-row-sub", "{units_text(account.available)} available → {units_text(account.available - account.units)} remaining" }
                                            }
                                            span { class: "ppl-row-amount", "{units_text(account.units)} requested" }
                                        }
                                    }
                                }
                            }
                            details { class: "ppl-days",
                                summary { "Working dates and portions · {pv.days.len()}" }
                                ul {
                                    for day in pv.days.clone() {
                                        li { key: "{day.date}-{day.segment}", "{day.date} · {segment_label(&day.segment)} · {day.source}" }
                                    }
                                }
                            }
                            if !pv.approvers.is_empty() {
                                p { class: "ppl-label ppl-section-label", "Review route" }
                                div { class: "ppl-rows",
                                    for approver in pv.approvers.clone() {
                                        div { class: "ppl-row ppl-row-static", key: "{approver.stage}-{approver.name}",
                                            span { span { class: "ppl-row-title", "{approver.name}" } }
                                            span { class: "ppl-row-amount", "{approver.stage}" }
                                        }
                                    }
                                }
                            }
                            if pv.evidence_required {
                                div { class: "ppl-notice", role: "note",
                                    p { class: "ppl-notice-title", "Evidence required" }
                                    p { class: "ppl-muted",
                                        if pv.evidence_note.is_empty() {
                                            if pv.evidence_due_stage == "before_submit" {
                                                "Save a draft and attach supporting evidence before submitting."
                                            } else {
                                                "You may submit now. Final approval waits for the required clean evidence."
                                            }
                                        } else {
                                            "{pv.evidence_note}"
                                        }
                                    }
                                }
                            }
                            if !pv.blockers.is_empty() {
                                div { role: "alert",
                                    p { class: "ppl-notice-title", "This request needs attention" }
                                    for blocker in pv.blockers.clone() {
                                        p { class: "ppl-error", key: "{blocker}", "{blocker}" }
                                    }
                                }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    disabled: busy,
                                    onclick: move |_| edit_details.call(()),
                                    "Edit details"
                                }
                                if pv.can_submit {
                                    if evidence_before_submit(pv) {
                                        p { class: "ppl-muted", "Save a draft, then attach evidence before submitting." }
                                    } else {
                                        button {
                                            class: "ppl-btn",
                                            disabled: busy,
                                            onclick: move |_| submit_now.call(()),
                                            if creating {
                                                "Submitting…"
                                            } else {
                                                "Submit leave request"
                                            }
                                        }
                                    }
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        disabled: busy,
                                        onclick: move |_| save_now.call(()),
                                        if creating {
                                            "Sending…"
                                        } else {
                                            "Save draft"
                                        }
                                    }
                                } else {
                                    p { class: "ppl-muted", "Resolve the blockers above, then review the request again." }
                                }
                            }
                        }
                    }
                    if creating {
                        p { class: "ppl-muted", "Sending your request…" }
                    }
                    if let Some(error) = &create_error {
                        {fail_block(error, retry_create)}
                        if held_now.is_some() {
                            p { class: "ppl-muted", "Retrying sends this same request with the same reference, so it cannot create a duplicate." }
                        }
                    }
                }
            }
        }
    }
}

fn leave_group(
    label: &str,
    items: Vec<LeaveItem>,
    manage: Callback<String>,
    active: &Option<String>,
    busy: bool,
) -> Element {
    rsx! {
        if !items.is_empty() {
            p { class: "ppl-label ppl-section-label", "{label}" }
            div { class: "ppl-rows",
                for item in items {
                    div { class: "ppl-row ppl-row-static", key: "{item.id}",
                        span {
                            span { class: "ppl-row-title", "{leave_item_row(&item).title}" }
                            span { class: "ppl-row-sub", "{leave_item_row(&item).sub}" }
                        }
                        span { class: "ppl-row-amount", "{leave_item_row(&item).amount}" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            disabled: busy,
                            aria_pressed: if active.as_ref() == Some(&item.id) { "true" } else { "false" },
                            onclick: move |_| manage.call(item.id.clone()),
                            "Manage"
                        }
                    }
                }
            }
        }
    }
}

pub fn overtime_range(item: &OvertimeItem) -> String {
    let start = item.details.start_local.as_str();
    let end = item.details.end_local.as_str();
    if end.is_empty() || end == start {
        start.to_owned()
    } else {
        format!("{start} – {end}")
    }
}

pub fn overtime_minutes_text(minutes: i64) -> String {
    format!("{minutes} min")
}

pub fn overtime_row(item: &OvertimeItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.details.reason.clone(),
        sub: join_bits(&[&item.state, &overtime_range(item), &item.details.mode]),
        amount: overtime_minutes_text(item.minutes),
    }
}

pub fn overtime_rows(page: &OvertimePage) -> Vec<Row> {
    page.items.iter().map(overtime_row).collect()
}

pub fn overtime_states_of(page: &OvertimePage) -> Vec<String> {
    distinct(page.items.iter().map(|item| item.state.clone()))
}

pub fn filter_overtime(page: &OvertimePage, query: &str, state: &str) -> Vec<OvertimeItem> {
    let needle = query.trim().to_lowercase();
    let state = state.trim();
    page.items
        .iter()
        .filter(|item| state.is_empty() || item.state.eq_ignore_ascii_case(state))
        .filter(|item| {
            needle.is_empty()
                || [
                    item.id.as_str(),
                    item.state.as_str(),
                    item.details.mode.as_str(),
                    item.details.start_local.as_str(),
                    item.details.end_local.as_str(),
                    item.details.timezone.as_str(),
                    item.details.reason.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_overtime(item: &OvertimeItem, id: &str) -> bool {
    item.id == id
}

pub const DECIDE_ACTIONS: [&str; 5] = ["authorize", "verify", "approve", "return", "reject"];

pub fn can_overtime(item: &OvertimeItem, action: &str) -> bool {
    item.permitted_actions.iter().any(|seen| seen == action)
}

pub fn can_decide_overtime(item: &OvertimeItem, action: &str) -> bool {
    can_overtime(item, action) && item.can_decide && DECIDE_ACTIONS.contains(&action)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeForm {
    pub mode: String,
    pub start_local: String,
    pub end_local: String,
    pub timezone: String,
    pub break_minutes: String,
    pub reason: String,
    pub late_explanation: String,
}

impl OvertimeForm {
    pub fn new() -> Self {
        Self {
            mode: "advance".to_owned(),
            start_local: String::new(),
            end_local: String::new(),
            timezone: String::new(),
            break_minutes: "0".to_owned(),
            reason: String::new(),
            late_explanation: String::new(),
        }
    }

    pub fn details(&self) -> Option<OvertimeDetails> {
        let break_minutes = self.break_minutes.trim().parse::<i64>().ok()?;
        Some(OvertimeDetails {
            mode: self.mode.trim().to_owned(),
            start_local: self.start_local.trim().to_owned(),
            end_local: self.end_local.trim().to_owned(),
            timezone: self.timezone.trim().to_owned(),
            break_minutes,
            reason: self.reason.trim().to_owned(),
            late_explanation: self.late_explanation.trim().to_owned(),
            roster_shift_id: None,
        })
    }

    pub fn error(&self) -> Option<String> {
        if !matches!(self.mode.trim(), "advance" | "retrospective") {
            return Some("Choose when this overtime happens.".to_owned());
        }
        if !valid_local_time(self.start_local.trim()) || !valid_local_time(self.end_local.trim()) {
            return Some("Use valid start and end times.".to_owned());
        }
        if self.end_local.trim() <= self.start_local.trim() {
            return Some("End must be after start.".to_owned());
        }
        if self.timezone.trim().is_empty() || self.timezone.trim().len() > 80 {
            return Some("Choose a valid time zone.".to_owned());
        }
        if !(3..=2048).contains(&self.reason.trim().len()) {
            return Some("Give a reason of at least 3 characters.".to_owned());
        }
        if self.late_explanation.trim().len() > 2048 {
            return Some("Explanation is too long.".to_owned());
        }
        match self.break_minutes.trim().parse::<i64>() {
            Ok(value) if (0..=1439).contains(&value) => None,
            _ => Some("Use a valid break length.".to_owned()),
        }
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> Option<OvertimePreviewRequest> {
        self.details().map(|details| OvertimePreviewRequest {
            details,
            actual: false,
            id: None,
        })
    }
}

impl Default for OvertimeForm {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCreateDraft {
    pub details: OvertimeDetails,
    pub key: String,
}

fn mint_overtime_key(prefix: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("{prefix}:{nonce}");
    if key_ok(&key) {
        Some(key)
    } else {
        None
    }
}

pub fn plan_overtime_create(
    current: &Option<OvertimeCreateDraft>,
    details: &OvertimeDetails,
    preview: &OvertimePreview,
) -> Option<OvertimeCreateDraft> {
    if !preview.can_submit || preview.details != *details {
        return None;
    }
    if let Some(held) = current {
        if held.details == *details && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_overtime_key("people-overtime")?;
    Some(OvertimeCreateDraft {
        details: details.clone(),
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCommandDraft {
    pub req: OvertimeCommand,
    pub key: String,
}

pub fn plan_overtime_command(
    current: &Option<OvertimeCommandDraft>,
    item: &OvertimeItem,
    action: &str,
    note: &str,
    override_decision: bool,
) -> Option<OvertimeCommandDraft> {
    if !can_overtime(item, action) || item.version < 1 {
        return None;
    }
    if DECIDE_ACTIONS.contains(&action) && !item.can_decide {
        return None;
    }
    if override_decision && !item.can_override {
        return None;
    }
    let note = note.trim().to_owned();
    if note.len() > 2048 {
        return None;
    }
    let req = OvertimeCommand {
        id: item.id.clone(),
        action: action.to_owned(),
        expected_version: item.version,
        note,
        override_decision,
        details: None,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_overtime_key("people-overtime-cmd")?;
    Some(OvertimeCommandDraft { req, key })
}

fn overtime_detail(item: &OvertimeItem) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "When" } dd { "{overtime_range(item)}" } }
            div { class: "ppl-field", dt { "Mode" } dd { "{item.details.mode}" } }
            div { class: "ppl-field", dt { "Time zone" } dd { "{item.details.timezone}" } }
            div { class: "ppl-field", dt { "Duration" } dd { "{overtime_minutes_text(item.minutes)}" } }
            div { class: "ppl-field", dt { "Break" } dd { "{item.details.break_minutes} min" } }
            div { class: "ppl-field", dt { "Reason" } dd { "{item.details.reason}" } }
            if !item.details.late_explanation.trim().is_empty() {
                div { class: "ppl-field", dt { "Explanation" } dd { "{item.details.late_explanation}" } }
            }
            div { class: "ppl-field", dt { "State" } dd { "{item.state}" } }
            if !item.decision_note.trim().is_empty() {
                div { class: "ppl-field", dt { "Decision note" } dd { "{item.decision_note}" } }
            }
        }
    }
}

fn overtime_action_label(action: &str) -> &'static str {
    match action {
        "submit" => "Submit",
        "withdraw" => "Withdraw",
        "authorize" => "Authorize",
        "verify" => "Verify",
        "approve" => "Approve",
        "return" => "Return",
        "reject" => "Reject",
        _ => "Act",
    }
}

#[allow(non_snake_case)]
pub fn OvertimeList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_overtime().await }
    });
    let mut query = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut manage_for = use_signal(|| None::<String>);
    let second = port.clone();
    let detail = use_resource(move || {
        let p = second.clone();
        async move {
            match manage_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_overtime(&mid).await)),
                None => None,
            }
        }
    });
    let mut mode_pick = use_signal(|| "advance".to_owned());
    let mut start_text = use_signal(String::new);
    let mut end_text = use_signal(String::new);
    let mut tz_text = use_signal(String::new);
    let mut break_text = use_signal(|| "0".to_owned());
    let mut reason_text = use_signal(String::new);
    let mut late_text = use_signal(String::new);
    let mut preview_req = use_signal(|| None::<OvertimePreviewRequest>);
    let mut held = use_signal(|| None::<OvertimeCreateDraft>);
    let mut action_error = use_signal(String::new);
    let third = port.clone();
    let preview = use_resource(move || {
        let p = third.clone();
        async move {
            match preview_req.read().clone() {
                Some(req) => Some((req.clone(), p.preview_overtime(&req).await)),
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let create = use_resource(move || {
        let p = fourth.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.create_overtime(&draft.details, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut note_text = use_signal(String::new);
    let mut override_pick = use_signal(|| false);
    let mut cmd_held = use_signal(|| None::<OvertimeCommandDraft>);
    let mut cmd_error = use_signal(String::new);
    let fifth = port.clone();
    let command = use_resource(move || {
        let p = fifth.clone();
        async move {
            match cmd_held.read().clone() {
                Some(draft) => {
                    let result = p.command_overtime(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = list.read();
    let query_text = query.read().clone();
    let state_text = state_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty() || !state_text.trim().is_empty();
    let (page_items, state_options) = match view((*got).as_ref()) {
        View::Ready(page) => (filter_overtime(page, &query_text, &state_text), overtime_states_of(page)),
        _ => (Vec::new(), Vec::new()),
    };
    let total = match view((*got).as_ref()) {
        View::Ready(page) => page.items.len(),
        _ => 0,
    };
    let filtered_total = page_items.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(_) => (
            page_slice(&page_items, page_now).iter().map(overtime_row).collect::<Vec<Row>>(),
            None,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let manage_id = manage_for.read().clone();
    let got_detail = detail.read();
    let detail_paired = (*got_detail).clone().flatten();
    let detail_match = match (&detail_paired, &manage_id) {
        (Some((mid, result)), Some(want)) if mid == want => Some(result.clone()),
        _ => None,
    };
    let detail_ready = match &detail_match {
        Some(Ok(found)) if manage_id.as_deref() == Some(found.id.as_str()) => Some(found.clone()),
        _ => None,
    };
    let detail_error = match &detail_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let detail_waiting = manage_id.is_some() && (*got_detail).is_none();
    let form = OvertimeForm {
        mode: mode_pick.read().clone(),
        start_local: start_text.read().clone(),
        end_local: end_text.read().clone(),
        timezone: tz_text.read().clone(),
        break_minutes: break_text.read().clone(),
        reason: reason_text.read().clone(),
        late_explanation: late_text.read().clone(),
    };
    let want_req = form.request();
    let got_preview = preview.read();
    let preview_value = (*got_preview).clone().flatten();
    let preview_match = match (&preview_value, &want_req) {
        (Some((snap, result)), Some(want)) if snap == want => Some(result.clone()),
        _ => None,
    };
    let preview_ready = match &preview_match {
        Some(Ok(value)) => Some(value.clone()),
        _ => None,
    };
    let preview_error = match &preview_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let preview_waiting = preview_req.read().is_some() && (*got_preview).is_none();
    let held_now = held.read().clone();
    let got_create = create.read();
    let create_paired = (*got_create).clone().flatten();
    let create_result = match (&create_paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let created = match &create_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let create_error = match &create_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let creating = held_now.is_some() && create_result.is_none();
    let busy = preview_waiting || creating;
    let form_hint = if !form.start_local.trim().is_empty()
        || !form.end_local.trim().is_empty()
        || !form.reason.trim().is_empty()
    {
        form.error()
    } else {
        None
    };
    let action_text = action_error.read().clone();
    let cmd_held_now = cmd_held.read().clone();
    let got_command = command.read();
    let command_paired = (*got_command).clone().flatten();
    let command_result = match (&command_paired, &cmd_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let commanded = match &command_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let command_call_error = match &command_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let commanding = cmd_held_now.is_some() && command_result.is_none();
    let note_now = note_text.read().clone();
    let override_now = *override_pick.read();
    let cmd_note = cmd_error.read().clone();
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
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = preview;
        r.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut r = create;
        r.restart();
    });
    let retry_command = Callback::new(move |_: ()| {
        let mut r = command;
        r.restart();
    });
    let manage_now = {
        let detail_res = detail;
        let command_res = command;
        Callback::new(move |id: String| {
            manage_for.set(Some(id));
            note_text.set(String::new());
            override_pick.set(false);
            cmd_held.set(None);
            cmd_error.set(String::new());
            let mut c = command_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let close_manage = {
        let detail_res = detail;
        let command_res = command;
        let list_res = list;
        Callback::new(move |refresh: bool| {
            manage_for.set(None);
            cmd_held.set(None);
            cmd_error.set(String::new());
            let mut c = command_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
            if refresh {
                let mut l = list_res;
                l.restart();
            }
        })
    };
    let review_now = {
        let form_now = form.clone();
        let preview_res = preview;
        let create_res = create;
        Callback::new(move |_: ()| {
            action_error.set(String::new());
            if !form_now.ok() {
                return;
            }
            preview_req.set(form_now.request());
            held.set(None);
            let mut c = create_res;
            c.restart();
            let mut r = preview_res;
            r.restart();
        })
    };
    let edit_details = {
        let preview_res = preview;
        Callback::new(move |_: ()| {
            preview_req.set(None);
            let mut r = preview_res;
            r.restart();
        })
    };
    let submit_now = {
        let form_now = form.clone();
        let preview_now = preview_ready.clone();
        let create_res = create;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*create_res.read()).is_none() {
                return;
            }
            action_error.set(String::new());
            let (Some(preview_val), Some(details)) = (preview_now.clone(), form_now.details()) else {
                return;
            };
            let held_now = held.read().clone();
            match plan_overtime_create(&held_now, &details, &preview_val) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = create_res;
                    r.restart();
                }
                None => {
                    action_error.set(
                        "This request cannot be sent yet. Review the calculation and try again."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let act_now = {
        let command_res = command;
        let ready = detail_ready.clone();
        let want = manage_id.clone();
        let note_snapshot = note_now.clone();
        Callback::new(move |action: String| {
            if cmd_held.read().is_some() && (*command_res.read()).is_none() {
                return;
            }
            cmd_error.set(String::new());
            let (Some(found), Some(want_id)) = (&ready, &want) else {
                return;
            };
            if !selected_overtime(found, want_id) {
                return;
            }
            let held_now = cmd_held.read().clone();
            match plan_overtime_command(&held_now, found, &action, &note_snapshot, override_now) {
                Some(draft) => {
                    cmd_held.set(Some(draft));
                    let mut r = command_res;
                    r.restart();
                }
                None => {
                    cmd_error.set("This action is not available for this request. Reload and try again.".to_owned());
                }
            }
        })
    };
    let reload_detail = {
        let detail_res = detail;
        let command_res = command;
        Callback::new(move |_: ()| {
            cmd_held.set(None);
            cmd_error.set(String::new());
            let mut c = command_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Overtime", &holding_slug)}
            section { class: "ppl-card", aria_label: "Overtime requests",
                h2 { class: "ppl-h2", "Overtime requests" }
                if waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "ppl-filters", role: "search",
                        div { class: "ppl-filter",
                            label { class: "ppl-label", r#for: "ot-search", "Search overtime" }
                            input {
                                id: "ot-search",
                                class: "ppl-input",
                                r#type: "search",
                                placeholder: "Reason, state, mode or time",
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
                                label { class: "ppl-label", r#for: "ot-state", "State" }
                                select {
                                    id: "ot-state",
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
                    p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} overtime requests" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No overtime requests yet" }
                        p { class: "ppl-muted", "Overtime requests will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No overtime requests match" }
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
                        div { class: if manage_id.as_ref() == Some(&row.id) { "ppl-row ppl-row-active ppl-row-static" } else { "ppl-row ppl-row-static" }, key: "{row.id}",
                            span {
                                span { class: "ppl-row-title", "{row.title}" }
                                span { class: "ppl-row-sub", "{row.sub}" }
                            }
                            span { class: "ppl-row-amount", "{row.amount}" }
                            button {
                                class: "ppl-btn ppl-btn-ghost",
                                disabled: commanding,
                                aria_pressed: if manage_id.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| manage_now.call(row.id.clone()),
                                "Manage"
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() {
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
            }
            if manage_id.is_some() {
                section { class: "ppl-card ppl-detail", aria_label: "Overtime record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Overtime request" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            disabled: commanding,
                            onclick: move |_| close_manage.call(commanded.is_some()),
                            "Close"
                        }
                    }
                    if detail_waiting {
                        p { class: "ppl-muted", "Loading…" }
                    }
                    if let Some(error) = &detail_error {
                        {fail_block(error, retry_detail)}
                    }
                    if let Some(found) = &detail_ready {
                        {overtime_detail(found)}
                        if commanded.is_some() && command_call_error.is_none() {
                            p { class: "ppl-muted", aria_live: "polite", "Updated. Reload to see the latest state." }
                        }
                        if let Some(error) = &command_call_error {
                            {fail_block(error, retry_command)}
                            p { class: "ppl-muted", "Retrying sends this same action with the same reference." }
                        }
                        if !cmd_note.is_empty() {
                            p { class: "ppl-error", role: "alert", "{cmd_note}" }
                        }
                        {
                            let show_submit = can_overtime(found, "submit");
                            let show_withdraw = can_overtime(found, "withdraw");
                            let decide: Vec<&str> = DECIDE_ACTIONS.iter().copied().filter(|action| can_decide_overtime(found, action)).collect();
                            rsx! {
                                if show_submit || show_withdraw || !decide.is_empty() {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ot-note", "Note" }
                                        textarea {
                                            id: "ot-note",
                                            class: "ppl-input ppl-textarea",
                                            value: "{note_now}",
                                            disabled: commanding,
                                            oninput: move |event| note_text.set(event.value()),
                                        }
                                    }
                                    if found.can_override {
                                        label { class: "ppl-check",
                                            input {
                                                r#type: "checkbox",
                                                checked: override_now,
                                                disabled: commanding,
                                                onchange: move |event| override_pick.set(event.checked()),
                                            }
                                            "Override"
                                        }
                                    }
                                    div { class: "ppl-form-actions",
                                        if show_submit {
                                            button {
                                                class: "ppl-btn",
                                                disabled: commanding,
                                                onclick: move |_| act_now.call("submit".to_owned()),
                                                if commanding { "Sending…" } else { "Submit" }
                                            }
                                        }
                                        for action in decide.clone() {
                                            button {
                                                key: "{action}",
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: commanding,
                                                onclick: move |_| act_now.call(action.to_owned()),
                                                "{overtime_action_label(action)}"
                                            }
                                        }
                                        if show_withdraw {
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: commanding,
                                                onclick: move |_| act_now.call("withdraw".to_owned()),
                                                if commanding { "Sending…" } else { "Withdraw" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            disabled: commanding,
                            onclick: move |_| reload_detail.call(()),
                            "Reload"
                        }
                    }
                }
            }
            section { class: "ppl-card", aria_label: "New overtime request",
                h2 { class: "ppl-h2", "New overtime request" }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-mode", "When" }
                    select {
                        id: "ot-mode",
                        class: "ppl-input",
                        value: "{form.mode}",
                        disabled: busy,
                        onchange: move |event| mode_pick.set(event.value()),
                        option { value: "advance", "Planned ahead" }
                        option { value: "retrospective", "Already worked" }
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-start", "Start" }
                    input {
                        id: "ot-start",
                        class: "ppl-input",
                        r#type: "datetime-local",
                        value: "{form.start_local}",
                        disabled: busy,
                        oninput: move |event| start_text.set(event.value()),
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-end", "End" }
                    input {
                        id: "ot-end",
                        class: "ppl-input",
                        r#type: "datetime-local",
                        value: "{form.end_local}",
                        disabled: busy,
                        oninput: move |event| end_text.set(event.value()),
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-tz", "Time zone" }
                    input {
                        id: "ot-tz",
                        class: "ppl-input",
                        r#type: "text",
                        placeholder: "Asia/Bangkok",
                        value: "{form.timezone}",
                        disabled: busy,
                        oninput: move |event| tz_text.set(event.value()),
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-break", "Break (minutes)" }
                    input {
                        id: "ot-break",
                        class: "ppl-input",
                        r#type: "number",
                        min: "0",
                        max: "1439",
                        value: "{form.break_minutes}",
                        disabled: busy,
                        oninput: move |event| break_text.set(event.value()),
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-reason", "Reason" }
                    textarea {
                        id: "ot-reason",
                        class: "ppl-input ppl-textarea",
                        value: "{form.reason}",
                        disabled: busy,
                        oninput: move |event| reason_text.set(event.value()),
                    }
                }
                if form.mode == "retrospective" {
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ot-late", "Explanation" }
                        textarea {
                            id: "ot-late",
                            class: "ppl-input ppl-textarea",
                            value: "{form.late_explanation}",
                            disabled: busy,
                            oninput: move |event| late_text.set(event.value()),
                        }
                    }
                }
                if let Some(hint) = &form_hint {
                    p { class: "ppl-muted", "{hint}" }
                }
                if !action_text.is_empty() {
                    p { class: "ppl-error", role: "alert", "{action_text}" }
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        disabled: busy || !form.ok(),
                        onclick: move |_| review_now.call(()),
                        if preview_waiting { "Checking…" } else { "Check calculation" }
                    }
                }
                if preview_waiting {
                    p { class: "ppl-muted", "Checking your overtime…" }
                }
                if let Some(error) = &preview_error {
                    {fail_block(error, retry_preview)}
                }
                if let Some(found) = &preview_ready {
                    div { class: "ppl-preview",
                        p { class: "ppl-muted", aria_live: "polite", "{found.minutes} minutes" }
                        if !found.blockers.is_empty() {
                            ul { class: "ppl-blockers",
                                for blocker in found.blockers.clone() {
                                    li { key: "{blocker}", "{blocker}" }
                                }
                            }
                        }
                        if !found.reviewers.is_empty() {
                            p { class: "ppl-label", "Reviewers" }
                            ul { class: "ppl-blockers",
                                for reviewer in found.reviewers.clone() {
                                    li { key: "{reviewer.user_id}", "{reviewer.stage}: {reviewer.name}" }
                                }
                            }
                        }
                        if found.can_submit {
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: busy,
                                    onclick: move |_| submit_now.call(()),
                                    if creating { "Sending…" } else { "Create draft" }
                                }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    disabled: busy,
                                    onclick: move |_| edit_details.call(()),
                                    "Edit details"
                                }
                            }
                        } else {
                            p { class: "ppl-muted", "Resolve the blockers above, then check the calculation again." }
                        }
                    }
                }
                if let Some(done) = &created {
                    p { class: "ppl-muted", aria_live: "polite", "Draft {done.id} created." }
                }
                if creating {
                    p { class: "ppl-muted", "Sending your request…" }
                }
                if let Some(error) = &create_error {
                    {fail_block(error, retry_create)}
                    if held_now.is_some() {
                        p { class: "ppl-muted", "Retrying sends this same request with the same reference, so it cannot create a duplicate." }
                    }
                }
            }
        }
    }
}

pub fn payslip_row(item: &PayslipItem) -> Row {
    let title = if item.employee_name.trim().is_empty() {
        item.pay_date.clone()
    } else {
        item.employee_name.clone()
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[&item.pay_date, &format!("Revision {}", item.run_revision)]),
        amount: money(item.net_minor, &item.currency),
    }
}

pub fn payslip_rows(page: &PayslipPage) -> Vec<Row> {
    page.items.iter().map(payslip_row).collect()
}

pub fn employees_of(page: &PayslipPage) -> Vec<String> {
    distinct(page.items.iter().map(|item| item.employee_name.clone()))
}

pub fn filter_payslips(page: &PayslipPage, query: &str, employee: &str) -> Vec<PayslipItem> {
    let needle = query.trim().to_lowercase();
    let employee = employee.trim();
    page.items
        .iter()
        .filter(|item| employee.is_empty() || item.employee_name == employee)
        .filter(|item| {
            needle.is_empty()
                || [
                    item.id.as_str(),
                    item.run_id.as_str(),
                    item.pay_date.as_str(),
                    item.currency.as_str(),
                    item.employee_name.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_payslip(detail: &PayslipDetail, id: &str) -> bool {
    detail.id == id
}

pub fn can_export(detail: &PayslipDetail, asked_id: &str) -> bool {
    detail.id == asked_id && !detail.checksum.trim().is_empty()
}

pub fn payslip_period(detail: &PayslipDetail) -> String {
    if detail.period_end.is_empty() || detail.period_end == detail.period_start {
        detail.period_start.clone()
    } else {
        format!("{} – {}", detail.period_start, detail.period_end)
    }
}

pub fn component_rows(detail: &PayslipDetail) -> Vec<(String, String, String)> {
    detail
        .components
        .iter()
        .map(|component| {
            (
                component.label.clone(),
                component.kind.clone(),
                money(component.amount_minor, &detail.currency),
            )
        })
        .collect()
}

pub fn payment_text(detail: &PayslipDetail) -> String {
    detail
        .payment_status
        .clone()
        .filter(|status| !status.trim().is_empty())
        .unwrap_or_else(|| "Not prepared".to_owned())
}

pub fn statutory_text(detail: &PayslipDetail) -> String {
    if detail.statutory {
        match &detail.statutory_adapter_id {
            Some(adapter) if !adapter.trim().is_empty() => format!(
                "Dated Thai payroll calculation · {adapter}. Reviewed employee evidence and engineering calculation checks; external certification is reported separately."
            ),
            _ => "Dated Thai payroll calculation. Reviewed employee evidence and engineering calculation checks; external certification is reported separately.".to_owned(),
        }
    } else if detail.run_mode.trim().is_empty() {
        "Company payroll calculation.".to_owned()
    } else {
        format!("Company payroll calculation · {}.", detail.run_mode)
    }
}

fn payslip_detail_view(detail: &PayslipDetail) -> Element {
    let rows = component_rows(detail);
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Employee" } dd { "{detail.employee_name}" } }
            if !detail.job_title.trim().is_empty() {
                div { class: "ppl-field", dt { "Job title" } dd { "{detail.job_title}" } }
            }
            div { class: "ppl-field", dt { "Company" } dd { "{detail.company_name}" } }
            div { class: "ppl-field", dt { "Period" } dd { "{payslip_period(detail)}" } }
            div { class: "ppl-field", dt { "Pay date" } dd { "{detail.pay_date}" } }
            div { class: "ppl-field", dt { "Gross pay" } dd { "{money(detail.gross_minor, &detail.currency)}" } }
            div { class: "ppl-field", dt { "Employee deductions" } dd { "{money(detail.deductions_minor, &detail.currency)}" } }
            div { class: "ppl-field", dt { "Net payable" } dd { "{money(detail.net_minor, &detail.currency)}" } }
        }
        if !rows.is_empty() {
            p { class: "ppl-label ppl-section-label", "Calculation" }
            dl { class: "ppl-fields",
                for (label, kind, amount) in rows.clone() {
                    div { class: "ppl-field", key: "{label}", dt { "{label} · {kind}" } dd { "{amount}" } }
                }
            }
        }
        p { class: "ppl-muted", "{statutory_text(detail)}" }
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Bank delivery" } dd { "{payment_text(detail)}" } }
            if let Some(batch) = &detail.payment_batch_status {
                if !batch.trim().is_empty() {
                    div { class: "ppl-field", dt { "Batch status" } dd { "{batch}" } }
                }
            }
            if let Some(settled) = &detail.payment_settled_at {
                if !settled.trim().is_empty() {
                    div { class: "ppl-field", dt { "Settled at" } dd { "{settled}" } }
                }
            }
            div { class: "ppl-field", dt { "Run revision" } dd { "{detail.run_revision}" } }
            div { class: "ppl-field", dt { "Source journal" } dd { "{detail.journal_id}" } }
            if !detail.source_digest.trim().is_empty() {
                div { class: "ppl-field", dt { "Source digest" } dd { "{detail.source_digest}" } }
            }
            if let Some(digest) = &detail.statutory_source_digest {
                if detail.statutory && !digest.trim().is_empty() {
                    div { class: "ppl-field", dt { "Thai rule digest" } dd { "{digest}" } }
                }
            }
            div { class: "ppl-field", dt { "Issued copy SHA256" } dd { "{detail.checksum}" } }
        }
    }
}

fn payslip_export_block(
    asked: &Option<String>,
    paired: &Option<(String, Result<String, PeopleError>)>,
    ready: &Option<PayslipDetail>,
    fetch: Callback<String>,
    retry: Callback<()>,
) -> Element {
    let Some(detail) = ready else {
        return rsx! {};
    };
    let allowed = can_export(detail, &detail.id);
    match (asked.as_deref(), paired) {
        (Some(asked_id), Some((eid, Ok(html)))) if asked_id == detail.id && eid.as_str() == detail.id => {
            let owned = detail.id.clone();
            let text = format!(
                "Issued copy fetched ({} bytes). Issued SHA256 {}.",
                html.len(),
                detail.checksum
            );
            rsx! {
                p { class: "ppl-muted", aria_live: "polite", "{text}" }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        disabled: !allowed,
                        onclick: move |_| fetch.call(owned.clone()),
                        "Fetch again"
                    }
                }
            }
        }
        (Some(asked_id), Some((eid, Err(error)))) if asked_id == detail.id && eid.as_str() == detail.id => {
            fail_block(error, retry)
        }
        (Some(asked_id), None) if asked_id == detail.id => {
            rsx! { p { class: "ppl-muted", "Loading issued copy…" } }
        }
        _ => {
            let owned = detail.id.clone();
            rsx! {
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn",
                        disabled: !allowed,
                        onclick: move |_| fetch.call(owned.clone()),
                        "Download issued payslip"
                    }
                }
            }
        }
    }
}

fn payslip_browser(
    port: Arc<dyn PeoplePort>,
    holding_slug: String,
    title: &'static str,
    run_id: Option<String>,
) -> Element {
    let first = port.clone();
    let run_for_list = run_id.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let run_for_list = run_for_list.clone();
        async move {
            match &run_for_list {
                Some(id) => p.list_run_payslips(id).await,
                None => p.list_payslips().await,
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let mut employee_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut export_for = use_signal(|| None::<String>);
    let second = port.clone();
    let detail = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_payslip(&mid).await)),
                None => None,
            }
        }
    });
    let third = port.clone();
    let export = use_resource(move || {
        let p = third.clone();
        async move {
            match export_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_payslip_export(&mid).await)),
                None => None,
            }
        }
    });
    let got = list.read();
    let query_text = query.read().clone();
    let employee_text = employee_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty() || !employee_text.trim().is_empty();
    let (page_items, employee_options) = match view((*got).as_ref()) {
        View::Ready(page) => (
            filter_payslips(page, &query_text, &employee_text),
            employees_of(page),
        ),
        _ => (Vec::new(), Vec::new()),
    };
    let total = match view((*got).as_ref()) {
        View::Ready(page) => page.items.len(),
        _ => 0,
    };
    let filtered_total = page_items.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(_) => (
            page_slice(&page_items, page_now)
                .iter()
                .map(payslip_row)
                .collect::<Vec<Row>>(),
            None,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_detail = detail.read();
    let detail_paired = (*got_detail).clone().flatten();
    let detail_match = match (&detail_paired, &want) {
        (Some((mid, result)), Some(want_id)) if mid == want_id => Some(result.clone()),
        _ => None,
    };
    let detail_ready = match &detail_match {
        Some(Ok(found)) if want.as_deref() == Some(found.id.as_str()) => Some(found.clone()),
        _ => None,
    };
    let detail_error = match &detail_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let detail_waiting = want.is_some() && (*got_detail).is_none();
    let export_asked = export_for.read().clone();
    let got_export = export.read();
    let export_paired = (*got_export).clone().flatten();
    let exporting = export_asked.is_some() && export_paired.is_none();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        employee_pick.set(String::new());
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
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let retry_export = Callback::new(move |_: ()| {
        let mut r = export;
        r.restart();
    });
    let pick_now = {
        let detail_res = detail;
        let export_res = export;
        Callback::new(move |id: String| {
            picked.set(Some(id));
            export_for.set(None);
            let mut e = export_res;
            e.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let close_now = {
        let detail_res = detail;
        let export_res = export;
        Callback::new(move |_: ()| {
            picked.set(None);
            export_for.set(None);
            let mut e = export_res;
            e.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let fetch_now = {
        let ready = detail_ready.clone();
        let want_now = want.clone();
        let export_res = export;
        Callback::new(move |id: String| {
            if exporting {
                return;
            }
            let (Some(found), Some(want_id)) = (&ready, &want_now) else {
                return;
            };
            if !selected_payslip(found, want_id) || !can_export(found, &id) {
                return;
            }
            export_for.set(Some(id));
            let mut r = export_res;
            r.restart();
        })
    };
    let (empty_title, empty_text) = if run_id.is_some() {
        (
            "No payslips for this run yet",
            "Issued copies for this run will appear here.",
        )
    } else {
        (
            "No issued payslips yet",
            "Issued employee payslips will appear here after a payroll run is posted.",
        )
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "ppl-card", aria_label: "Payslips",
                h2 { class: "ppl-h2", "{title}" }
                if waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "ppl-filters", role: "search",
                        div { class: "ppl-filter",
                            label { class: "ppl-label", r#for: "ps-search", "Search payslips" }
                            input {
                                id: "ps-search",
                                class: "ppl-input",
                                r#type: "search",
                                placeholder: "Employee, pay date or run",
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
                        if employee_options.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ps-employee", "Employee" }
                                select {
                                    id: "ps-employee",
                                    class: "ppl-input",
                                    value: "{employee_text}",
                                    onchange: move |event| {
                                        employee_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All employees" }
                                    for employee in employee_options.clone() {
                                        option { key: "{employee}", value: "{employee}", "{employee}" }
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
                    p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} payslips" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "{empty_title}" }
                        p { class: "ppl-muted", "{empty_text}" }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No payslips match" }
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
                            onclick: move |_| pick_now.call(row.id.clone()),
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
            if want.is_some() {
                section { class: "ppl-card ppl-detail", aria_label: "Payslip record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Issued payslip" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| close_now.call(()),
                            "Close"
                        }
                    }
                    if detail_waiting {
                        p { class: "ppl-muted", "Loading…" }
                    }
                    if let Some(error) = &detail_error {
                        {fail_block(error, retry_detail)}
                    }
                    if let Some(found) = &detail_ready {
                        {payslip_detail_view(found)}
                        {payslip_export_block(&export_asked, &export_paired, &detail_ready, fetch_now, retry_export)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PayslipList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    payslip_browser(port, holding_slug, "My payslips", None)
}

#[allow(non_snake_case)]
pub fn RunPayslipList(port: Arc<dyn PeoplePort>, holding_slug: String, run_id: String) -> Element {
    payslip_browser(port, holding_slug, "Run payslips", Some(run_id))
}

#[allow(non_snake_case)]
pub fn PayslipRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_payslip(&want).await }
    });
    let mut export_for = use_signal(|| None::<String>);
    let second = port.clone();
    let export = use_resource(move || {
        let p = second.clone();
        async move {
            match export_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_payslip_export(&mid).await)),
                None => None,
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_export = Callback::new(move |_: ()| {
        let mut r = export;
        r.restart();
    });
    let ready = match view((*got).as_ref()) {
        View::Ready(found) if selected_payslip(found, &id) => Some(found.clone()),
        _ => None,
    };
    let asked = export_for.read().clone();
    let got_export = export.read();
    let paired = (*got_export).clone().flatten();
    let exporting = asked.is_some() && paired.is_none();
    let fetch_now = {
        let ready_now = ready.clone();
        let target = id.clone();
        let export_res = export;
        Callback::new(move |eid: String| {
            if exporting {
                return;
            }
            let Some(found) = &ready_now else {
                return;
            };
            if !can_export(found, &target) || eid != target {
                return;
            }
            export_for.set(Some(eid));
            let mut r = export_res;
            r.restart();
        })
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Issued payslip", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payslip record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(found) => {
                        if !selected_payslip(found, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else {
                            rsx! {
                                {payslip_detail_view(found)}
                                {payslip_export_block(&asked, &paired, &ready, fetch_now, retry_export)}
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn plan_row(plan: &BenefitPlan) -> Row {
    Row {
        id: plan.id.clone(),
        title: plan.name.clone(),
        sub: join_bits(&[
            &plan.provider,
            &plan.coverage_type,
            &plan.status,
            &plan.effective_from,
        ]),
        amount: money(plan.employee_deduction_minor, &plan.currency),
    }
}

pub fn plan_rows(workspace: &BenefitWorkspace) -> Vec<Row> {
    workspace.plans.iter().map(plan_row).collect()
}

pub fn window_row(window: &BenefitWindow) -> Row {
    Row {
        id: window.id.clone(),
        title: window.name.clone(),
        sub: join_bits(&[&window.opens_on, &window.closes_on, &window.status]),
        amount: window.effective_on.clone(),
    }
}

pub fn window_rows(workspace: &BenefitWorkspace) -> Vec<Row> {
    workspace.windows.iter().map(window_row).collect()
}

pub fn dependent_row(dependent: &BenefitDependent) -> Row {
    Row {
        id: dependent.id.clone(),
        title: dependent.name.clone(),
        sub: join_bits(&[
            &dependent.relationship,
            &dependent.birth_date,
            &dependent.status,
        ]),
        amount: dependent.person_id.clone(),
    }
}

pub fn dependent_rows(workspace: &BenefitWorkspace) -> Vec<Row> {
    workspace.dependents.iter().map(dependent_row).collect()
}

pub fn election_row(election: &BenefitElection) -> Row {
    Row {
        id: election.id.clone(),
        title: election.plan_name.clone(),
        sub: join_bits(&[
            &election.employee_name,
            &election.status,
            &election.effective_from,
        ]),
        amount: money(election.employee_deduction_minor, &election.currency),
    }
}

pub fn election_rows(workspace: &BenefitWorkspace) -> Vec<Row> {
    workspace.elections.iter().map(election_row).collect()
}

pub fn election_statuses_of(workspace: &BenefitWorkspace) -> Vec<String> {
    distinct(workspace.elections.iter().map(|item| item.status.clone()))
}

pub fn filter_elections(
    workspace: &BenefitWorkspace,
    query: &str,
    status: &str,
) -> Vec<BenefitElection> {
    let needle = query.trim().to_lowercase();
    let status = status.trim();
    workspace
        .elections
        .iter()
        .filter(|item| status.is_empty() || item.status.eq_ignore_ascii_case(status))
        .filter(|item| {
            needle.is_empty()
                || [
                    item.id.as_str(),
                    item.person_id.as_str(),
                    item.plan_id.as_str(),
                    item.plan_name.as_str(),
                    item.employee_name.as_str(),
                    item.coverage_type.as_str(),
                    item.currency.as_str(),
                    item.status.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_benefit(detail: &BenefitDetail, id: &str) -> bool {
    detail.election.id == id
}

pub fn benefit_purchase_allows(purchase: Option<&BenefitPurchase>, new_work: bool) -> bool {
    match purchase {
        None => true,
        Some(controls) => {
            if new_work {
                controls.new_work
            } else {
                controls.settle_existing
            }
        }
    }
}

pub fn benefit_history_allows(purchase: Option<&BenefitPurchase>) -> bool {
    match purchase {
        None => true,
        Some(controls) => controls.history,
    }
}

fn benefit_review_role(workspace: &BenefitWorkspace) -> bool {
    workspace.can_write && workspace.can_review
}

pub fn can_benefit_plan(workspace: &BenefitWorkspace, plan: &BenefitPlan, action: &str) -> bool {
    if !benefit_review_role(workspace) {
        return false;
    }
    let from_ok = match action {
        "publish" | "reject" => plan.status == "draft",
        "retire" => plan.status == "published",
        _ => false,
    };
    if !from_ok {
        return false;
    }
    if matches!(action, "publish" | "reject") && plan.created_by == workspace.actor_id {
        return false;
    }
    benefit_purchase_allows(
        workspace.purchase.as_ref(),
        action == "publish",
    )
}

pub fn plan_actions(workspace: &BenefitWorkspace, plan: &BenefitPlan) -> Vec<&'static str> {
    ["publish", "reject", "retire"]
        .into_iter()
        .filter(|action| can_benefit_plan(workspace, plan, action))
        .collect()
}

pub fn can_benefit_window(
    workspace: &BenefitWorkspace,
    window: &BenefitWindow,
    action: &str,
) -> bool {
    if !benefit_review_role(workspace) {
        return false;
    }
    let from_ok = match action {
        "open" | "cancel" => window.status == "draft",
        "close" => window.status == "open",
        _ => false,
    };
    if !from_ok {
        return false;
    }
    if action == "open" && window.created_by == workspace.actor_id {
        return false;
    }
    benefit_purchase_allows(workspace.purchase.as_ref(), action == "open")
}

pub fn window_actions(
    workspace: &BenefitWorkspace,
    window: &BenefitWindow,
) -> Vec<&'static str> {
    ["open", "close", "cancel"]
        .into_iter()
        .filter(|action| can_benefit_window(workspace, window, action))
        .collect()
}

pub fn can_benefit_dependent(
    workspace: &BenefitWorkspace,
    dependent: &BenefitDependent,
    action: &str,
) -> bool {
    if !benefit_review_role(workspace) {
        return false;
    }
    let from_ok = match action {
        "verify" | "reject" => dependent.status == "pending",
        "remove" => dependent.status == "verified",
        _ => false,
    };
    if !from_ok {
        return false;
    }
    if action == "verify" && dependent.created_by == workspace.actor_id {
        return false;
    }
    benefit_purchase_allows(workspace.purchase.as_ref(), false)
}

pub fn dependent_actions(
    workspace: &BenefitWorkspace,
    dependent: &BenefitDependent,
) -> Vec<&'static str> {
    ["verify", "reject", "remove"]
        .into_iter()
        .filter(|action| can_benefit_dependent(workspace, dependent, action))
        .collect()
}

pub fn can_benefit_election(detail: &BenefitDetail, action: &str) -> bool {
    let election = &detail.election;
    let from_ok = match action {
        "submit" | "cancel" => election.status == "elected",
        "acknowledge" => election.status == "submitted",
        "release" => election.status == "acknowledged",
        _ => false,
    };
    if !from_ok || !detail.can_write {
        return false;
    }
    if action == "submit" {
        if !detail.is_owner {
            return false;
        }
    } else if !detail.can_review {
        return false;
    }
    if action == "release"
        && detail.election.acknowledged_by.as_deref() == Some(detail.actor_id.as_str())
    {
        return false;
    }
    benefit_purchase_allows(detail.purchase.as_ref(), false)
}

pub fn election_actions(detail: &BenefitDetail) -> Vec<&'static str> {
    ["submit", "cancel", "acknowledge", "release"]
        .into_iter()
        .filter(|action| can_benefit_election(detail, action))
        .collect()
}

pub fn benefit_action_label(action: &str) -> &'static str {
    match action {
        "publish" => "Publish plan",
        "reject" => "Reject",
        "retire" => "Retire plan",
        "open" => "Open window",
        "close" => "Close window",
        "cancel" => "Cancel",
        "verify" => "Verify dependent",
        "remove" => "Remove dependent",
        "submit" => "Submit election",
        "acknowledge" => "Record provider acknowledgement",
        "release" => "Release payroll input",
        _ => "Action",
    }
}

pub fn benefit_purchase_note(purchase: Option<&BenefitPurchase>) -> Option<String> {
    let controls = purchase?;
    if controls.new_work {
        None
    } else if controls.settle_existing {
        Some(
            "Benefits history remains available. Existing enrollments and provider work can be completed."
                .to_owned(),
        )
    } else {
        Some("Benefits history remains available. This package is read only.".to_owned())
    }
}

fn benefit_detail_view(detail: &BenefitDetail) -> Element {
    let election = &detail.election;
    let actions = election_actions(detail)
        .iter()
        .map(|action| benefit_action_label(action))
        .collect::<Vec<&str>>()
        .join(" · ");
    let history: Vec<String> = detail
        .history
        .iter()
        .map(|event| {
            join_bits(&[
                &event.action,
                &event.status,
                &event.actor_id,
                &event.reason,
            ])
        })
        .collect();
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Plan" } dd { "{election.plan_name}" } }
            div { class: "ppl-field", dt { "Employee" } dd { "{election.employee_name}" } }
            div { class: "ppl-field", dt { "Coverage" } dd { "{election.coverage_type}" } }
            div { class: "ppl-field", dt { "Status" } dd { "{election.status}" } }
            div { class: "ppl-field", dt { "Employee deduction" } dd { "{money(election.employee_deduction_minor, &election.currency)}" } }
            div { class: "ppl-field", dt { "Employer cost" } dd { "{money(election.employer_cost_minor, &election.currency)}" } }
            div { class: "ppl-field", dt { "Effective from" } dd { "{election.effective_from}" } }
            div { class: "ppl-field", dt { "Plan status" } dd { "{election.plan_status}" } }
        }
        if let Some(reference) = &election.provider_reference {
            if !reference.trim().is_empty() {
                p { class: "ppl-muted", "Provider reference: {reference}" }
            }
        }
        if let Some(payroll) = &detail.payroll {
            p { class: "ppl-muted", "Payroll input {payroll.status} · {money(payroll.employee_deduction_minor, &payroll.currency)}" }
        }
        if !actions.is_empty() {
            p { class: "ppl-muted", "Available actions: {actions}" }
        }
        if !history.is_empty() {
            p { class: "ppl-label ppl-section-label", "History" }
            div { class: "ppl-rows",
                for line in history.iter() {
                    span { class: "ppl-row ppl-row-static", key: "{line}", "{line}" }
                }
            }
        }
    }
}

fn benefit_static_rows(rows: Vec<Row>, actions: Vec<String>) -> Element {
    rsx! {
        div { class: "ppl-rows",
            for (row, hint) in rows.into_iter().zip(actions.into_iter()) {
                span { class: "ppl-row ppl-row-static", key: "{row.id}",
                    span {
                        span { class: "ppl-row-title", "{row.title}" }
                        span { class: "ppl-row-sub", "{row.sub}" }
                        if !hint.is_empty() {
                            span { class: "ppl-row-sub", "{hint}" }
                        }
                    }
                    span { class: "ppl-row-amount", "{row.amount}" }
                }
            }
        }
    }
}

fn action_hint(actions: &[&str]) -> String {
    actions
        .iter()
        .map(|action| benefit_action_label(action))
        .collect::<Vec<&str>>()
        .join(" · ")
}

fn benefits_browser(
    port: Arc<dyn PeoplePort>,
    holding_slug: String,
    title: &'static str,
    personal: bool,
) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_benefits(personal).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let mut status_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let second = port.clone();
    let detail = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_benefit_detail(&mid).await)),
                None => None,
            }
        }
    });
    let got = workspace.read();
    let query_text = query.read().clone();
    let status_text = status_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty() || !status_text.trim().is_empty();
    let ready_workspace = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let (page_items, status_options) = match &ready_workspace {
        Some(found) => (
            filter_elections(found, &query_text, &status_text),
            election_statuses_of(found),
        ),
        None => (Vec::new(), Vec::new()),
    };
    let filtered_total = page_items.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let rows: Vec<Row> = page_slice(&page_items, page_now)
        .iter()
        .map(election_row)
        .collect();
    let want = picked.read().clone();
    let got_detail = detail.read();
    let detail_paired = (*got_detail).clone().flatten();
    let detail_match = match (&detail_paired, &want) {
        (Some((mid, result)), Some(want_id)) if mid == want_id => Some(result.clone()),
        _ => None,
    };
    let detail_ready = match &detail_match {
        Some(Ok(found)) if want.as_deref() == Some(found.election.id.as_str()) => {
            Some(found.clone())
        }
        _ => None,
    };
    let detail_error = match &detail_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let detail_waiting = want.is_some() && (*got_detail).is_none();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        status_pick.set(String::new());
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
        let mut r = workspace;
        r.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let pick_now = {
        let detail_res = detail;
        Callback::new(move |id: String| {
            picked.set(Some(id));
            let mut d = detail_res;
            d.restart();
        })
    };
    let close_now = {
        let detail_res = detail;
        Callback::new(move |_: ()| {
            picked.set(None);
            let mut d = detail_res;
            d.restart();
        })
    };
    let (plan_value, plan_caption) = tile(view((*got).as_ref()), |found: &BenefitWorkspace| {
        found.plans.len()
    });
    let (election_value, election_caption) =
        tile(view((*got).as_ref()), |found: &BenefitWorkspace| {
            found.elections.len()
        });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "ppl-tiles", aria_label: "Benefits summary",
                div { class: "ppl-tile",
                    span { class: "ppl-tile-label", "Benefit plans" }
                    span { class: "ppl-tile-value", "{plan_value}" }
                    span { class: "ppl-tile-caption", "{plan_caption}" }
                }
                div { class: "ppl-tile",
                    span { class: "ppl-tile-label", "Elections" }
                    span { class: "ppl-tile-value", "{election_value}" }
                    span { class: "ppl-tile-caption", "{election_caption}" }
                }
            }
            if waiting {
                p { class: "ppl-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if let Some(found) = &ready_workspace {
                if let Some(note) = benefit_purchase_note(found.purchase.as_ref()) {
                    div { class: "ppl-notice", role: "note",
                        p { class: "ppl-notice-title", "Benefits package" }
                        p { class: "ppl-muted", "{note}" }
                    }
                }
                section { class: "ppl-card", aria_label: "Benefit plans",
                    h2 { class: "ppl-h2", "Benefit plans" }
                    if found.plans.is_empty() {
                        p { class: "ppl-muted", "No benefit plans yet." }
                    }
                    {benefit_static_rows(
                        plan_rows(found),
                        found.plans.iter().map(|plan| action_hint(&plan_actions(found, plan))).collect(),
                    )}
                }
                section { class: "ppl-card", aria_label: "Enrollment windows",
                    h2 { class: "ppl-h2", "Enrollment windows" }
                    if found.windows.is_empty() {
                        p { class: "ppl-muted", "No enrollment windows yet." }
                    }
                    {benefit_static_rows(
                        window_rows(found),
                        found.windows.iter().map(|window| action_hint(&window_actions(found, window))).collect(),
                    )}
                }
                section { class: "ppl-card", aria_label: "Benefit elections",
                    h2 { class: "ppl-h2", "Elections" }
                    if found.elections.is_empty() {
                        p { class: "ppl-muted", "No elections yet." }
                    }
                    if !found.elections.is_empty() {
                        div { class: "ppl-filters", role: "search",
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "bn-search", "Search elections" }
                                input {
                                    id: "bn-search",
                                    class: "ppl-input",
                                    r#type: "search",
                                    placeholder: "Employee, plan or status",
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
                            if status_options.len() > 1 {
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "bn-status", "Status" }
                                    select {
                                        id: "bn-status",
                                        class: "ppl-input",
                                        value: "{status_text}",
                                        onchange: move |event| {
                                            status_pick.set(event.value());
                                            page_no.set(0);
                                        },
                                        option { value: "", "All statuses" }
                                        for status in status_options.clone() {
                                            option { key: "{status}", value: "{status}", "{status}" }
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
                        p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {found.elections.len()} elections" }
                    }
                    if !found.elections.is_empty() && rows.is_empty() {
                        div { class: "ppl-empty",
                            p { class: "ppl-empty-title", "No elections match" }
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
                                onclick: move |_| pick_now.call(row.id.clone()),
                                span {
                                    span { class: "ppl-row-title", "{row.title}" }
                                    span { class: "ppl-row-sub", "{row.sub}" }
                                }
                                span { class: "ppl-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
                section { class: "ppl-card", aria_label: "Dependents",
                    h2 { class: "ppl-h2", "Dependents" }
                    if found.dependents.is_empty() {
                        p { class: "ppl-muted", "No dependents yet." }
                    }
                    {benefit_static_rows(
                        dependent_rows(found),
                        found.dependents.iter().map(|item| action_hint(&dependent_actions(found, item))).collect(),
                    )}
                }
            }
            if want.is_some() {
                section { class: "ppl-card ppl-detail", aria_label: "Benefit election record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Benefit election" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| close_now.call(()),
                            "Close"
                        }
                    }
                    if detail_waiting {
                        p { class: "ppl-muted", "Loading…" }
                    }
                    if let Some(error) = &detail_error {
                        {fail_block(error, retry_detail)}
                    }
                    if let Some(found) = &detail_ready {
                        {benefit_detail_view(found)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BenefitsList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    benefits_browser(port, holding_slug, "Benefits", false)
}

#[allow(non_snake_case)]
pub fn MyBenefitsList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    benefits_browser(port, holding_slug, "My benefits", true)
}

#[allow(non_snake_case)]
pub fn BenefitRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_benefit_detail(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Benefit election", &holding_slug)}
            section { class: "ppl-card", aria_label: "Benefit election record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(found) => {
                        if !selected_benefit(found, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else {
                            {benefit_detail_view(found)}
                        }
                    }
                }
            }
        }
    }
}
