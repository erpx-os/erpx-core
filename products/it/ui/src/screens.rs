use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Assignment, AssignmentPage, Entry, EntryDetail, EntryPage, ItError, ItPort, revoke_key,
    revoke_reason_ok,
};

const CSS: &str = include_str!("it.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again.";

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Home,
    Entries,
    Assignments,
}

impl Section {
    pub fn all() -> [Section; 3] {
        [Section::Home, Section::Entries, Section::Assignments]
    }

    pub fn label(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::Entries => "People & access",
            Section::Assignments => "Assignments",
        }
    }
}

pub fn section_step(current: Section, forward: bool) -> Section {
    let all = Section::all();
    let at = all.iter().position(|item| *item == current).unwrap_or(0);
    let next = if forward {
        (at + 1) % all.len()
    } else if at == 0 {
        all.len() - 1
    } else {
        at - 1
    };
    all[next]
}

pub fn tab_id(section: Section) -> String {
    match section {
        Section::Home => "it-tab-home".to_owned(),
        Section::Entries => "it-tab-entries".to_owned(),
        Section::Assignments => "it-tab-assignments".to_owned(),
    }
}

pub fn entry_matches(entry: &Entry, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    [
        entry.id.as_str(),
        entry.label.as_str(),
        entry.kind.as_str(),
        entry.status.as_str(),
        entry.email.as_str(),
        entry.account.as_str(),
    ]
    .iter()
    .any(|field| field.to_lowercase().contains(&needle))
}

pub fn visible_entries<'a>(page: &'a EntryPage, query: &str) -> Vec<&'a Entry> {
    page.items
        .iter()
        .filter(|entry| entry_matches(entry, query))
        .collect()
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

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

#[derive(Clone)]
pub struct PortHandle(pub Arc<dyn ItPort>);

impl PartialEq for PortHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn entry_fields(entry: &Entry, assignments: usize, linked: usize) -> Element {
    rsx! {
        dl { class: "it-fields",
            div { class: "it-field", dt { "Kind" } dd { "{entry.kind}" } }
            div { class: "it-field", dt { "Status" } dd { "{entry.status}" } }
            if !entry.access_status.is_empty() {
                div { class: "it-field", dt { "Access status" } dd { "{entry.access_status}" } }
            }
            if !entry.email.is_empty() {
                div { class: "it-field", dt { "Email" } dd { "{entry.email}" } }
            }
            if !entry.user_id.is_empty() {
                div { class: "it-field", dt { "User" } dd { "{entry.user_id}" } }
            }
            if !entry.person_id.is_empty() {
                div { class: "it-field", dt { "Person" } dd { "{entry.person_id}" } }
            }
            if !entry.connection_id.is_empty() {
                div { class: "it-field", dt { "Connection" } dd { "{entry.connection_id}" } }
            }
            if !entry.external_id.is_empty() {
                div { class: "it-field", dt { "External ID" } dd { "{entry.external_id}" } }
            }
            if !entry.source.is_empty() {
                div { class: "it-field", dt { "Source" } dd { "{entry.source}" } }
            }
            if !entry.sync.is_empty() {
                div { class: "it-field", dt { "Sync" } dd { "{entry.sync}" } }
            }
            if !entry.account.is_empty() {
                div { class: "it-field", dt { "Account" } dd { "{entry.account}" } }
            }
            div { class: "it-field", dt { "Assignments" } dd { "{assignments}" } }
            div { class: "it-field", dt { "Linked" } dd { "{linked}" } }
        }
    }
}

#[component]
fn EntryDetailView(port: PortHandle, detail: EntryDetail) -> Element {
    let mut open_assignment = use_signal(|| None::<(String, String)>);
    let mut open_linked = use_signal(|| None::<(String, String)>);
    let linked_port = port.0.clone();
    let linked = use_resource(move || {
        let p = linked_port.clone();
        async move {
            let want = open_linked.read().clone();
            match want {
                Some((_, id)) => p.get_entry(&id).await,
                None => Ok(None),
            }
        }
    });
    let owner = detail.entry.id.clone();
    let open_asg = open_assignment
        .read()
        .clone()
        .filter(|(who, _)| *who == owner)
        .and_then(|(_, id)| detail.assignments.iter().find(|item| item.id == id).cloned());
    let open_link_id = open_linked
        .read()
        .clone()
        .filter(|(who, _)| *who == owner)
        .map(|(_, id)| id);
    let got_linked = linked.read();
    let retry_linked = Callback::new(move |_: ()| {
        let mut r = linked;
        r.restart();
    });
    let assignment_items: Vec<(String, Assignment)> = detail
        .assignments
        .iter()
        .map(|item| (owner.clone(), item.clone()))
        .collect();
    let linked_items: Vec<(String, Entry)> = detail
        .linked
        .iter()
        .map(|item| (owner.clone(), item.clone()))
        .collect();
    let assignment_count = detail.assignments.len();
    let linked_count = detail.linked.len();
    let entry = detail.entry.clone();
    rsx! {
        div {
            { entry_fields(&entry, assignment_count, linked_count) }
            div { class: "it-related",
                h3 { class: "it-related-title", "Assignments" }
                if assignment_count == 0 {
                    p { class: "it-muted", "No assignments on this record." }
                }
                div { class: "it-rows",
                    for pair in assignment_items {
                        button {
                            key: "{pair.1.id}",
                            class: if open_asg.as_ref().map(|open| open.id == pair.1.id).unwrap_or(false) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if open_asg.as_ref().map(|open| open.id == pair.1.id).unwrap_or(false) { "true" } else { "false" },
                            onclick: move |_| {
                                let next = (pair.0.clone(), pair.1.id.clone());
                                if open_assignment.read().clone() == Some(next.clone()) {
                                    open_assignment.set(None);
                                } else {
                                    open_assignment.set(Some(next));
                                }
                            },
                            span {
                                span { class: "it-row-title", "{pair.1.role}" }
                                span { class: "it-row-sub", "{join_bits(&[&pair.1.user_id, &pair.1.scope_kind])}" }
                            }
                            span { class: "it-row-amount", "{state_line(pair.1.active)}" }
                        }
                    }
                }
                if let Some(assignment) = &open_asg {
                    { assignment_detail(assignment) }
                }
            }
            div { class: "it-related",
                h3 { class: "it-related-title", "Linked records" }
                if linked_count == 0 {
                    p { class: "it-muted", "No linked records." }
                }
                div { class: "it-rows",
                    for pair in linked_items {
                        button {
                            key: "{pair.1.id}",
                            class: if open_link_id.as_ref() == Some(&pair.1.id) { "it-row it-row-active" } else { "it-row" },
                            aria_pressed: if open_link_id.as_ref() == Some(&pair.1.id) { "true" } else { "false" },
                            onclick: move |_| {
                                let next = (pair.0.clone(), pair.1.id.clone());
                                if open_linked.read().clone() == Some(next.clone()) {
                                    open_linked.set(None);
                                } else {
                                    open_linked.set(Some(next));
                                }
                            },
                            span {
                                span { class: "it-row-title", "{pair.1.label}" }
                                span { class: "it-row-sub", "{join_bits(&[&pair.1.kind, &pair.1.status])}" }
                            }
                            span { class: "it-row-amount", "{pair.1.sync}" }
                        }
                    }
                }
                if open_link_id.is_some() {
                    match view((*got_linked).as_ref()) {
                        View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_linked),
                        View::Ready(Some(linked_detail)) => {
                            let linked_entry = linked_detail.entry.clone();
                            let linked_assignments = linked_detail.assignments.len();
                            let linked_linked = linked_detail.linked.len();
                            rsx! {
                                div {
                                    { entry_fields(&linked_entry, linked_assignments, linked_linked) }
                                    for item in linked_detail.assignments.clone() {
                                        p { class: "it-muted", "{join_bits(&[&item.role, &item.user_id, &item.scope_kind])} ({state_line(item.active)})" }
                                    }
                                }
                            }
                        }
                        View::Ready(None) => not_found("Linked record not found"),
                    }
                }
            }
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokeAttempt {
    pub assignment: Assignment,
    pub reason: String,
    pub key: String,
}

pub fn can_revoke(assignment: &Assignment) -> bool {
    assignment.active && (1..=1_000_000_000).contains(&assignment.version)
}

fn assignment_panel(
    assignment: &Assignment,
    reason: Signal<String>,
    attempt: Signal<Option<RevokeAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    busy: bool,
    retry: Callback<()>,
) -> Element {
    let target = assignment.clone();
    let reason_text = reason.read().clone();
    let reason_ok = revoke_reason_ok(&reason_text);
    let show_reason_error = !reason_text.trim().is_empty() && !reason_ok;
    let got_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    rsx! {
        { assignment_detail(assignment) }
        div { class: "it-revoke",
            if can_revoke(assignment) {
                label { class: "it-revoke-label",
                    "Revoke reason"
                    textarea {
                        class: "it-search-input",
                        rows: "3",
                        value: "{reason_text}",
                        placeholder: "Why is this access being removed?",
                        aria_label: "Revoke reason",
                        disabled: busy,
                        oninput: move |evt| {
                            let mut r = reason;
                            r.set(evt.value());
                        },
                    }
                }
                p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Revoking needs iam.manage access." }
                if show_reason_error {
                    p { class: "it-error", role: "alert", "Use 3 to 1,000 characters, without control characters." }
                }
                div { class: "it-action-row",
                    button {
                        class: "it-btn",
                        disabled: busy || !reason_ok,
                        onclick: move |_| {
                            let text = reason.read().trim().to_owned();
                            let key = revoke_key(&target, &text);
                            let mut a = attempt;
                            a.set(Some(RevokeAttempt {
                                assignment: target.clone(),
                                reason: text,
                                key,
                            }));
                            let mut m = notice;
                            m.set(None);
                            let mut f = failed;
                            f.set(None);
                        },
                        "Revoke assignment"
                    }
                    button {
                        class: "it-btn it-btn-ghost",
                        disabled: busy,
                        onclick: move |_| {
                            let mut r = reason;
                            r.set(String::new());
                            let mut f = failed;
                            f.set(None);
                        },
                        "Clear reason"
                    }
                }
                if busy {
                    p { class: "it-muted", role: "status", "Revoking…" }
                }
            }
            if !can_revoke(assignment) {
                p { class: "it-muted", "This assignment is already inactive. No action is available." }
            }
            if let Some(text) = &got_notice {
                p { class: "it-done", role: "status", "{text}" }
            }
            if let Some(error) = &got_failed {
                { fail_block(error, retry) }
            }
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
    let mut wanted = use_signal(|| 1usize);
    let list: Resource<Result<EntryPage, ItError>> = use_resource(move || {
        let p = first.clone();
        async move {
            let pages = *wanted.read();
            let mut items: Vec<Entry> = Vec::new();
            let mut cursor: Option<String> = None;
            let mut total: i64 = 0;
            for _ in 0..pages {
                let page = p.list_entries(cursor.as_deref()).await?;
                total = page.total;
                cursor = page.next_cursor.clone();
                items.extend(page.items);
                if cursor.is_none() {
                    break;
                }
            }
            Ok(EntryPage {
                items,
                total,
                next_cursor: cursor,
            })
        }
    });
    let mut shown = use_signal(|| None::<EntryPage>);
    use_effect(move || {
        let got = list.read();
        if let Some(Ok(page)) = &*got {
            shown.set(Some(page.clone()));
        }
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
    let mut query = use_signal(String::new);
    let got_list = list.read();
    let page_now = shown.read().clone();
    let busy = (*got_list).is_none();
    let load_error = match &*got_list {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let query_text = query.read().clone();
    let rows: Vec<Row> = page_now
        .as_ref()
        .map(|page| {
            visible_entries(page, &query_text)
                .into_iter()
                .map(entry_row)
                .collect()
        })
        .unwrap_or_default();
    let loaded = page_now.as_ref().map(|page| page.items.len()).unwrap_or(0);
    let total = page_now.as_ref().map(|page| page.total).unwrap_or(0);
    let has_more = page_now
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let load_more = Callback::new(move |_: ()| {
        let next = *wanted.read() + 1;
        wanted.set(next);
        let mut r = list;
        r.restart();
    });
    let clear_query = Callback::new(move |_: ()| {
        query.set(String::new());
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
                if page_now.is_some() {
                    div { class: "it-search",
                        label { class: "it-search-label", for: "it-entry-filter", "Filter loaded entries" }
                        input {
                            id: "it-entry-filter",
                            class: "it-search-input",
                            r#type: "search",
                            value: "{query_text}",
                            placeholder: "Name, email, kind or status",
                            aria_label: "Filter loaded entries",
                            oninput: move |evt| query.set(evt.value()),
                        }
                        if !query_text.is_empty() {
                            button {
                                class: "it-btn it-btn-ghost",
                                onclick: move |_| clear_query.call(()),
                                "Clear filter"
                            }
                        }
                    }
                }
                if page_now.is_none() && busy {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &load_error {
                    {fail_block(error, retry_list)}
                }
                if page_now.is_some() && rows.is_empty() && query_text.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No access entries yet" }
                        p { class: "it-muted", "People, accounts and directory groups will appear here as soon as they arrive." }
                    }
                }
                if page_now.is_some() && rows.is_empty() && !query_text.is_empty() {
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No loaded entries match your filter" }
                        p { class: "it-muted", "Try a different name, email, kind or status, or load more entries." }
                        button {
                            class: "it-btn it-btn-ghost",
                            onclick: move |_| query.set(String::new()),
                            "Clear filter"
                        }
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
                if page_now.is_some() {
                    p { class: "it-muted", "Showing {loaded} of {total} entries" }
                    if has_more {
                        button {
                            class: "it-btn it-btn-ghost",
                            disabled: busy,
                            onclick: move |_| load_more.call(()),
                            if busy { "Loading…" }
                            if !busy { "Load more entries" }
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
                        View::Ready(Some(detail)) => rsx! { EntryDetailView { port: PortHandle(port.clone()), detail: detail.clone() } },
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
                    View::Ready(Some(detail)) => rsx! { EntryDetailView { port: PortHandle(port.clone()), detail: detail.clone() } },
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
    let mut attempt = use_signal(|| None::<RevokeAttempt>);
    let mut reason = use_signal(String::new);
    let mut notice = use_signal(|| None::<String>);
    let mut failed = use_signal(|| None::<ItError>);
    let third = port.clone();
    let trans = use_resource(move || {
        let p = third.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.revoke_assignment(&a.assignment, &a.reason, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(()) => {
                let mut m = notice;
                m.set(Some("Revoked. This assignment is now inactive.".to_owned()));
                let mut r = reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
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
    let busy = (*attempt.read()).is_some();
    let retry_revoke = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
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
                            onclick: move |_| {
                                let mut p = picked;
                                p.set(Some(row.id.clone()));
                                let mut a = attempt;
                                a.set(None);
                                let mut f = failed;
                                f.set(None);
                                let mut m = notice;
                                m.set(None);
                            },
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
                        View::Ready(Some(assignment)) => assignment_panel(assignment, reason, attempt, notice, failed, busy, retry_revoke),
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
    let mut attempt = use_signal(|| None::<RevokeAttempt>);
    let mut reason = use_signal(String::new);
    let mut notice = use_signal(|| None::<String>);
    let mut failed = use_signal(|| None::<ItError>);
    let second = port.clone();
    let trans = use_resource(move || {
        let p = second.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.revoke_assignment(&a.assignment, &a.reason, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(()) => {
                let mut m = notice;
                m.set(Some("Revoked. This assignment is now inactive.".to_owned()));
                let mut r = reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = record.read();
    let busy = (*attempt.read()).is_some();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_revoke = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Assignment", &holding_slug)}
            section { class: "it-card", aria_label: "Assignment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(assignment)) => assignment_panel(assignment, reason, attempt, notice, failed, busy, retry_revoke),
                    View::Ready(None) => not_found("Assignment not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ItSuite(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let mut section = use_signal(|| Section::Home);
    let cur = *section.read();
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            nav { class: "it-nav", role: "tablist", aria_label: "Technology sections",
                for sec in Section::all() {
                    button {
                        key: "{tab_id(sec)}",
                        id: "{tab_id(sec)}",
                        class: if sec == cur { "it-tab it-tab-active" } else { "it-tab" },
                        role: "tab",
                        aria_selected: if sec == cur { "true" } else { "false" },
                        tabindex: if sec == cur { "0" } else { "-1" },
                        onclick: move |_| section.set(sec),
                        onkeydown: move |evt| {
                            let next = match evt.key() {
                                Key::Named(NamedKey::ArrowRight) => Some(section_step(sec, true)),
                                Key::Named(NamedKey::ArrowLeft) => Some(section_step(sec, false)),
                                Key::Named(NamedKey::Home) => Some(Section::Home),
                                Key::Named(NamedKey::End) => Some(Section::Assignments),
                                _ => None,
                            };
                            if let Some(next) = next {
                                evt.prevent_default();
                                section.set(next);
                                focus_id(&tab_id(next));
                            }
                        },
                        "{sec.label()}"
                    }
                }
            }
            div {
                role: "tabpanel",
                aria_labelledby: "{tab_id(Section::Home)}",
                class: if cur == Section::Home { "it-panel" } else { "it-panel it-panel-off" },
                { ItHome(port.clone(), holding_slug.clone()) }
            }
            div {
                role: "tabpanel",
                aria_labelledby: "{tab_id(Section::Entries)}",
                class: if cur == Section::Entries { "it-panel" } else { "it-panel it-panel-off" },
                { EntryList(port.clone(), holding_slug.clone()) }
            }
            div {
                role: "tabpanel",
                aria_labelledby: "{tab_id(Section::Assignments)}",
                class: if cur == Section::Assignments { "it-panel" } else { "it-panel it-panel-off" },
                { AssignmentList(port.clone(), holding_slug.clone()) }
            }
        }
    }
}

#[cfg(test)]
mod suite_tests {
    use super::*;

    fn sample_entry(id: &str, label: &str, email: &str) -> Entry {
        Entry {
            id: id.to_owned(),
            kind: "person".to_owned(),
            label: label.to_owned(),
            email: email.to_owned(),
            user_id: "u-1".to_owned(),
            person_id: "p-1".to_owned(),
            connection_id: String::new(),
            external_id: String::new(),
            source: "ERPX".to_owned(),
            status: "active".to_owned(),
            account: "ERPX account".to_owned(),
            sync: "Local record".to_owned(),
            access_status: "granted".to_owned(),
        }
    }

    #[test]
    fn section_step_wraps_both_ways() {
        assert_eq!(section_step(Section::Home, true), Section::Entries);
        assert_eq!(section_step(Section::Entries, true), Section::Assignments);
        assert_eq!(section_step(Section::Assignments, true), Section::Home);
        assert_eq!(section_step(Section::Home, false), Section::Assignments);
        assert_eq!(section_step(Section::Entries, false), Section::Home);
    }

    #[test]
    fn tab_ids_are_stable_and_unique() {
        let ids: Vec<String> = Section::all().iter().map(|sec| tab_id(*sec)).collect();
        assert_eq!(ids, vec!["it-tab-home", "it-tab-entries", "it-tab-assignments"]);
    }

    #[test]
    fn entry_filter_matches_loaded_fields_case_insensitively() {
        let page = EntryPage {
            items: vec![
                sample_entry("person:p-1", "Ada", "ada@example.test"),
                sample_entry("group:c-1:g-1", "Ops", ""),
            ],
            total: 2,
            next_cursor: None,
        };
        assert_eq!(visible_entries(&page, "").len(), 2);
        let by_label = visible_entries(&page, "ADA");
        assert_eq!(by_label.len(), 1);
        assert_eq!(by_label[0].label, "Ada");
        assert_eq!(visible_entries(&page, "example.test").len(), 1);
        assert_eq!(visible_entries(&page, "missing").len(), 0);
        assert!(entry_matches(&page.items[1], "group"));
    }

    fn sample_assignment(active: bool, version: i64) -> Assignment {
        Assignment {
            id: "as-1".to_owned(),
            user_id: "u-1".to_owned(),
            role: "role-admin".to_owned(),
            scope_kind: "company".to_owned(),
            source: "manual".to_owned(),
            version,
            active,
        }
    }

    #[test]
    fn can_revoke_only_for_active_in_range_assignments() {
        assert!(can_revoke(&sample_assignment(true, 3)));
        assert!(can_revoke(&sample_assignment(true, 1)));
        assert!(!can_revoke(&sample_assignment(false, 3)));
        assert!(!can_revoke(&sample_assignment(true, 0)));
        assert!(!can_revoke(&sample_assignment(true, 1_000_000_001)));
    }
}
