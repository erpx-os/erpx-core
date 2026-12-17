use std::sync::Arc;

use dioxus::prelude::*;

use serde_json::Value;

use crate::port::{
    access_apply_key, format_millis, new_grant_change, new_invite_change, new_role_change,
    new_role_edit_change,
    parse_local_millis,
    permission_available, role_delegable, role_editable, Assignment, AssignmentPage,
    AccessPreview, AccessSnapshot,
    Entry, EntryDetail, EntryPage, ItError, ItPort, SCOPE_KINDS, revoke_key, revoke_reason_ok,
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
        ItError::Conflict(message) => message.clone(),
        ItError::Uncertain(message) => message.clone(),
    }
}

pub fn retryable(error: &ItError) -> bool {
    matches!(
        error,
        ItError::Unauthorized | ItError::Unavailable(_) | ItError::Uncertain(_)
    )
}

pub fn write_uncertain(error: &ItError) -> bool {
    matches!(error, ItError::Uncertain(_) | ItError::Unavailable(_))
}

pub fn write_locked(error: &ItError) -> bool {
    write_uncertain(error) || matches!(error, ItError::Conflict(_))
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
    AccessSetup,
}

impl Section {
    pub fn all() -> [Section; 4] {
        [
            Section::Home,
            Section::Entries,
            Section::Assignments,
            Section::AccessSetup,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::Entries => "People & access",
            Section::Assignments => "Assignments",
            Section::AccessSetup => "Access setup",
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
        Section::AccessSetup => "it-tab-access-setup".to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Pending,
    Granted,
    Denied,
    Unknown,
}

fn probe_grant<T>(value: Option<&Result<T, ItError>>) -> Grant {
    match value {
        None => Grant::Pending,
        Some(Ok(_)) => Grant::Granted,
        Some(Err(ItError::Unauthorized | ItError::NotFound)) => Grant::Denied,
        Some(Err(_)) => Grant::Unknown,
    }
}

pub fn section_grant(
    section: Section,
    entries: Option<&Result<EntryPage, ItError>>,
    assignments: Option<&Result<AssignmentPage, ItError>>,
    snapshot: Option<&Result<AccessSnapshot, ItError>>,
) -> Grant {
    match section {
        Section::Entries => probe_grant(entries),
        Section::Assignments => probe_grant(assignments),
        Section::AccessSetup => match snapshot {
            Some(Ok(snap)) if snap.can_apply => Grant::Granted,
            Some(Ok(_)) => Grant::Denied,
            other => probe_grant(other),
        },
        Section::Home => {
            let ent = probe_grant(entries);
            let asg = probe_grant(assignments);
            if ent == Grant::Granted && asg == Grant::Granted {
                Grant::Granted
            } else if ent == Grant::Denied || asg == Grant::Denied {
                Grant::Denied
            } else if ent == Grant::Pending || asg == Grant::Pending {
                Grant::Pending
            } else {
                Grant::Unknown
            }
        }
    }
}

pub fn open_sections(
    entries: Option<&Result<EntryPage, ItError>>,
    assignments: Option<&Result<AssignmentPage, ItError>>,
    snapshot: Option<&Result<AccessSnapshot, ItError>>,
) -> Vec<Section> {
    Section::all()
        .into_iter()
        .filter(|sec| {
            matches!(
                section_grant(*sec, entries, assignments, snapshot),
                Grant::Granted | Grant::Unknown
            )
        })
        .collect()
}

fn step_in(list: &[Section], current: Section, forward: bool) -> Option<Section> {
    if list.is_empty() {
        return None;
    }
    let at = list.iter().position(|item| *item == current).unwrap_or(0);
    let next = if forward {
        (at + 1) % list.len()
    } else if at == 0 {
        list.len() - 1
    } else {
        at - 1
    };
    Some(list[next])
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

fn write_fail_block(error: &ItError, check: Callback<()>) -> Element {
    match error {
        ItError::Unauthorized => rsx! {
            div { class: "it-signin", role: "alert",
                p { class: "it-signin-title", "Sign-in required" }
                p { class: "it-muted", "{SIGN_IN_TEXT}" }
                p { class: "it-muted", "Nothing was submitted again. Reload to check the current state." }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload and check"
                }
            }
        },
        ItError::Conflict(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "This changed since it was loaded. Reload the current state, then review again." }
                if !message.is_empty() {
                    p { class: "it-muted", "{message}" }
                }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload current state"
                }
            }
        },
        ItError::Uncertain(message) | ItError::Unavailable(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "Result unknown. Do not submit again yet." }
                p { class: "it-muted", "The change may have been saved before the connection failed. Reload and check the current state first. Submit again only if the change is still missing." }
                if !message.is_empty() {
                    p { class: "it-muted", "{message}" }
                }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Check current state"
                }
            }
        },
        ItError::Invalid(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{message}" }
                p { class: "it-muted", "This attempt was rejected and not saved. Correct the details, then submit again." }
            }
        },
        ItError::NotFound => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "That record was not found. It may have changed or been removed." }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload current state"
                }
            }
        },
    }
}

fn preview_fail_block(error: &ItError, retry: Callback<()>, check: Callback<()>) -> Element {
    if matches!(error, ItError::Conflict(_)) {
        write_fail_block(error, check)
    } else {
        fail_block(error, retry)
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
    check: Callback<()>,
) -> Element {
    let target = assignment.clone();
    let reason_text = reason.read().clone();
    let reason_ok = revoke_reason_ok(&reason_text);
    let show_reason_error = !reason_text.trim().is_empty() && !reason_ok;
    let got_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let locked = got_failed.as_ref().is_some_and(write_locked);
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
                        disabled: busy || locked,
                        oninput: move |evt| {
                            let mut r = reason;
                            r.set(evt.value());
                            if matches!(failed.read().clone(), Some(ItError::Invalid(_))) {
                                let mut f = failed;
                                f.set(None);
                            }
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
                        disabled: busy || locked || !reason_ok,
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
                        disabled: busy || locked,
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
                { write_fail_block(error, check) }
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
    let check_revoke = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut rec = record;
        rec.restart();
        let mut lst = list;
        lst.restart();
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
                                let same = picked.read().as_ref() == Some(&row.id);
                                let mut p = picked;
                                p.set(Some(row.id.clone()));
                                if !same {
                                    let mut a = attempt;
                                    a.set(None);
                                    let mut f = failed;
                                    f.set(None);
                                    let mut m = notice;
                                    m.set(None);
                                }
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
                        View::Ready(Some(assignment)) => assignment_panel(assignment, reason, attempt, notice, failed, busy, check_revoke),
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
    let check_revoke = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut rec = record;
        rec.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Assignment", &holding_slug)}
            section { class: "it-card", aria_label: "Assignment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(assignment)) => assignment_panel(assignment, reason, attempt, notice, failed, busy, check_revoke),
                    View::Ready(None) => not_found("Assignment not found"),
                }
            }
        }
    }
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldApply {
    pub token: String,
    pub key: String,
}

fn toggle_in(list: &mut Vec<String>, id: &str) {
    if list.iter().any(|item| item == id) {
        list.retain(|item| item != id);
    } else {
        list.push(id.to_owned());
    }
}

fn review_box(
    stage: Signal<Option<AccessPreview>>,
    preview_failed: Signal<Option<ItError>>,
    held: Signal<Option<HeldApply>>,
    attempt: Signal<Option<HeldApply>>,
    apply_failed: Signal<Option<ItError>>,
    notice: Signal<Option<String>>,
    key_error: Signal<Option<String>>,
    preview_busy: bool,
    apply_busy: bool,
    retry_preview: Callback<()>,
    check_apply: Callback<()>,
    cancel_preview: Callback<()>,
) -> Element {
    let staged = stage.read().clone();
    let got_preview_failed = preview_failed.read().clone();
    let got_apply_failed = apply_failed.read().clone();
    let got_notice = notice.read().clone();
    let got_key_error = key_error.read().clone();
    rsx! {
        if preview_busy {
            p { class: "it-muted", role: "status", "Reviewing…" }
        }
        if let Some(review) = &staged {
            div { class: "it-review",
                p { class: "it-muted", "{review.summary}" }
                if review.summary.is_empty() {
                    p { class: "it-muted", "Reviewed change is ready to apply." }
                }
                if review.expires_at > 0 {
                    p { class: "it-muted", "Review expires {format_millis(review.expires_at)}. Applying confirms this exact change." }
                }
                div { class: "it-action-row",
                    button {
                        class: "it-btn",
                        disabled: apply_busy || got_apply_failed.is_some(),
                        onclick: move |_| {
                            let Some(current) = stage.read().clone() else {
                                return;
                            };
                            match access_apply_key() {
                                Some(key) => {
                                    let held_now = HeldApply {
                                        token: current.token.clone(),
                                        key,
                                    };
                                    let mut h = held;
                                    h.set(Some(held_now.clone()));
                                    let mut a = attempt;
                                    a.set(Some(held_now));
                                    let mut f = apply_failed;
                                    f.set(None);
                                    let mut k = key_error;
                                    k.set(None);
                                }
                                None => {
                                    let mut k = key_error;
                                    k.set(Some(
                                        "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                    ));
                                }
                            }
                        },
                        "Apply this change"
                    }
                    button {
                        class: "it-btn it-btn-ghost",
                        disabled: apply_busy
                            || got_apply_failed.as_ref().is_some_and(write_locked),
                        onclick: move |_| cancel_preview.call(()),
                        "Cancel review"
                    }
                }
            }
        }
        if apply_busy {
            p { class: "it-muted", role: "status", "Applying…" }
        }
        if let Some(text) = &got_notice {
            p { class: "it-done", role: "status", "{text}" }
        }
        if let Some(error) = &got_key_error {
            p { class: "it-error", role: "alert", "{error}" }
        }
        if let Some(error) = &got_preview_failed {
            { preview_fail_block(error, retry_preview, check_apply.clone()) }
        }
        if let Some(error) = &got_apply_failed {
            { write_fail_block(error, check_apply) }
        }
    }
}

fn role_setup_panel(
    snapshot: &AccessSnapshot,
    name: Signal<String>,
    perms: Signal<Vec<String>>,
    scopes: Signal<Vec<String>>,
    reason: Signal<String>,
    edit_role: Option<Signal<String>>,
    change: Signal<Option<Value>>,
    marker: Signal<Option<String>>,
    stage: Signal<Option<AccessPreview>>,
    preview_failed: Signal<Option<ItError>>,
    held: Signal<Option<HeldApply>>,
    attempt: Signal<Option<HeldApply>>,
    apply_failed: Signal<Option<ItError>>,
    notice: Signal<Option<String>>,
    key_error: Signal<Option<String>>,
    reload: Callback<()>,
) -> Element {
    let snap_click = snapshot.clone();
    let touch = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        let mut n = notice;
        n.set(None);
        let mut k = key_error;
        k.set(None);
    });
    let retry_preview = Callback::new(move |_: ()| {
        let Some(held_change) = change.read().clone() else {
            return;
        };
        let mut f = preview_failed;
        f.set(None);
        let mut m = marker;
        m.set(Some(held_change.to_string()));
    });
    let check_apply = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        reload.call(());
    });
    let cancel_preview = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
    });
    let preview_busy = marker.read().is_some();
    let apply_busy = attempt.read().is_some();
    let apply_error = apply_failed.read().clone();
    let locked = apply_error.as_ref().is_some_and(write_locked);
    let busy = preview_busy || apply_busy || locked;
    let name_text = name.read().clone();
    let perms_now = perms.read().clone();
    let scopes_now = scopes.read().clone();
    let reason_text = reason.read().clone();
    let is_edit = edit_role.is_some();
    let edit_text = match edit_role {
        Some(selected) => selected.read().clone(),
        None => String::new(),
    };
    let can_review = match edit_role {
        Some(selected) => new_role_edit_change(
            snapshot,
            &selected.read(),
            &name_text,
            &perms_now,
            &scopes_now,
            &reason_text,
        )
        .is_some(),
        None => new_role_change(snapshot, &name_text, &perms_now, &scopes_now, &reason_text).is_some(),
    };
    let editable_rows: Vec<(String, String)> = snapshot
        .roles
        .iter()
        .filter(|row| role_editable(row))
        .map(|row| (row.id.clone(), row.name.clone()))
        .collect();
    let reason_placeholder = if is_edit {
        "Why is this role being changed?"
    } else {
        "Why is this role being created?"
    };
    let role_note = if is_edit {
        "A reason of 3 to 1,000 characters is required. Editing roles needs iam.roles.manage access. Review shows the exact change before it is applied."
    } else {
        "A reason of 3 to 1,000 characters is required. Creating roles needs iam.roles.manage access."
    };
    let review_label = if is_edit { "Review role change" } else { "Review role" };
    let snap_edit = snapshot.clone();
    let permission_rows: Vec<(String, String)> = snapshot
        .permissions
        .iter()
        .map(|permission| (permission.id.clone(), permission.label.clone()))
        .collect();
    rsx! {
        div {
            if is_edit {
                label { class: "it-form-label",
                    "Custom role to edit"
                    select {
                        class: "it-select",
                        value: "{edit_text}",
                        aria_label: "Custom role to edit",
                        disabled: busy,
                        onchange: move |evt| {
                            touch.call(());
                            let picked = evt.value();
                            if let Some(selected) = edit_role {
                                let mut sel = selected;
                                sel.set(picked.clone());
                            }
                            let mut r = reason;
                            r.set(String::new());
                            match snap_edit.roles.iter().find(|row| row.id == picked) {
                                Some(role) if role_editable(role) => {
                                    let mut n = name;
                                    n.set(role.name.clone());
                                    let mut pp = perms;
                                    pp.set(
                                        role.permissions
                                            .iter()
                                            .filter(|permission| {
                                                permission_available(&snap_edit, permission.as_str())
                                            })
                                            .cloned()
                                            .collect(),
                                    );
                                    let mut sc = scopes;
                                    sc.set(
                                        role.scopes
                                            .iter()
                                            .filter(|scope| SCOPE_KINDS.contains(&scope.as_str()))
                                            .cloned()
                                            .collect(),
                                    );
                                }
                                _ => {
                                    let mut n = name;
                                    n.set(String::new());
                                    let mut pp = perms;
                                    pp.set(Vec::new());
                                    let mut sc = scopes;
                                    sc.set(Vec::new());
                                }
                            }
                        },
                        option { value: "", "Choose a custom role" }
                        for (role_id, role_name) in editable_rows.clone() {
                            option { key: "{role_id}", value: "{role_id}", "{role_name}" }
                        }
                    }
                }
                if editable_rows.is_empty() {
                    p { class: "it-muted", "No custom roles in the access snapshot can be edited here. Built-in roles are never edited." }
                }
            }
            label { class: "it-form-label",
                "Role name"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{name_text}",
                    placeholder: "For example Support reader",
                    aria_label: "Role name",
                    disabled: busy,
                    oninput: move |evt| {
                        touch.call(());
                        let mut n = name;
                        n.set(evt.value());
                    },
                }
            }
            p { class: "it-form-label", "Permissions you can grant" }
            if permission_rows.is_empty() {
                p { class: "it-muted", "No permissions are available to grant on a role. Nothing can be prepared here." }
            }
            div {
                for (perm_id, perm_label) in permission_rows.clone() {
                    label { class: "it-check",
                        input {
                            r#type: "checkbox",
                            checked: perms_now.contains(&perm_id),
                            disabled: busy,
                            onclick: move |_| {
                                touch.call(());
                                let mut cur = perms.read().clone();
                                toggle_in(&mut cur, &perm_id);
                                let mut s = perms;
                                s.set(cur);
                            },
                        }
                        span { "{perm_label}" }
                    }
                }
            }
            p { class: "it-form-label", "Access scopes" }
            div {
                for kind in SCOPE_KINDS {
                    label { class: "it-check",
                        input {
                            r#type: "checkbox",
                            checked: scopes_now.iter().any(|scope| scope == kind),
                            disabled: busy,
                            onclick: move |_| {
                                touch.call(());
                                let mut cur = scopes.read().clone();
                                toggle_in(&mut cur, kind);
                                let mut s = scopes;
                                s.set(cur);
                            },
                        }
                        span { "{kind}" }
                    }
                }
            }
            label { class: "it-form-label",
                "Reason"
                textarea {
                    class: "it-search-input",
                    rows: "3",
                    value: "{reason_text}",
                    placeholder: "{reason_placeholder}",
                    aria_label: "Role reason",
                    disabled: busy,
                    oninput: move |evt| {
                        touch.call(());
                        let mut r = reason;
                        r.set(evt.value());
                    },
                }
            }
            p { class: "it-muted", "{role_note}" }
            div { class: "it-action-row",
                button {
                    class: "it-btn",
                    disabled: busy || !can_review,
                    onclick: move |_| {
                        let built_opt = match edit_role {
                            Some(selected) => new_role_edit_change(
                                &snap_click,
                                &selected.read(),
                                &name.read(),
                                &perms.read(),
                                &scopes.read(),
                                &reason.read(),
                            ),
                            None => new_role_change(
                                &snap_click,
                                &name.read(),
                                &perms.read(),
                                &scopes.read(),
                                &reason.read(),
                            ),
                        };
                        let Some(built) = built_opt else {
                            return;
                        };
                        let marker_text = built.to_string();
                        let mut c = change;
                        c.set(Some(built));
                        let mut s = stage;
                        s.set(None);
                        let mut pf = preview_failed;
                        pf.set(None);
                        let mut af = apply_failed;
                        af.set(None);
                        let mut n = notice;
                        n.set(None);
                        let mut k = key_error;
                        k.set(None);
                        let mut h = held;
                        h.set(None);
                        let mut m = marker;
                        m.set(Some(marker_text));
                    },
                    "{review_label}"
                }
            }
            { review_box(stage, preview_failed, held, attempt, apply_failed, notice, key_error, preview_busy, apply_busy, retry_preview, check_apply, cancel_preview) }
        }
    }
}

fn grant_setup_panel(
    snapshot: &AccessSnapshot,
    invite: bool,
    subject: Signal<String>,
    role: Signal<String>,
    scope: Signal<String>,
    node: Signal<String>,
    until: Signal<String>,
    reason: Signal<String>,
    change: Signal<Option<Value>>,
    marker: Signal<Option<String>>,
    stage: Signal<Option<AccessPreview>>,
    preview_failed: Signal<Option<ItError>>,
    held: Signal<Option<HeldApply>>,
    attempt: Signal<Option<HeldApply>>,
    apply_failed: Signal<Option<ItError>>,
    notice: Signal<Option<String>>,
    key_error: Signal<Option<String>>,
    reload: Callback<()>,
) -> Element {
    let snap_click = snapshot.clone();
    let touch = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        let mut n = notice;
        n.set(None);
        let mut k = key_error;
        k.set(None);
    });
    let retry_preview = Callback::new(move |_: ()| {
        let Some(held_change) = change.read().clone() else {
            return;
        };
        let mut f = preview_failed;
        f.set(None);
        let mut m = marker;
        m.set(Some(held_change.to_string()));
    });
    let check_apply = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
        reload.call(());
    });
    let cancel_preview = Callback::new(move |_: ()| {
        let mut s = stage;
        s.set(None);
        let mut c = change;
        c.set(None);
        let mut m = marker;
        m.set(None);
        let mut pf = preview_failed;
        pf.set(None);
        let mut h = held;
        h.set(None);
        let mut a = attempt;
        a.set(None);
        let mut af = apply_failed;
        af.set(None);
    });
    let preview_busy = marker.read().is_some();
    let apply_busy = attempt.read().is_some();
    let apply_error = apply_failed.read().clone();
    let locked = apply_error.as_ref().is_some_and(write_locked);
    let busy = preview_busy || apply_busy || locked;
    let subject_text = subject.read().clone();
    let role_text = role.read().clone();
    let scope_text = scope.read().clone();
    let node_text = node.read().clone();
    let until_text = until.read().clone();
    let reason_text = reason.read().clone();
    let until_ms = parse_local_millis(&until_text).unwrap_or(0);
    let node_arg: Option<&str> = if node_text.is_empty() {
        None
    } else {
        Some(node_text.as_str())
    };
    let built_now = if invite {
        new_invite_change(
            snapshot,
            &subject_text,
            &role_text,
            &scope_text,
            node_arg,
            until_ms,
            &reason_text,
        )
    } else {
        new_grant_change(
            snapshot,
            &subject_text,
            &role_text,
            &scope_text,
            node_arg,
            until_ms,
            &reason_text,
        )
    };
    let can_review = built_now.is_some();
    let subject_rows: Vec<(String, String, bool)> = snapshot
        .subjects
        .iter()
        .filter(|row| {
            if invite {
                !row.has_user && !row.email.trim().is_empty()
            } else {
                true
            }
        })
        .map(|row| (row.id.clone(), row.name.clone(), row.has_user))
        .collect();
    let role_rows: Vec<(String, String)> = snapshot
        .roles
        .iter()
        .filter(|row| role_delegable(snapshot, row))
        .map(|row| (row.id.clone(), row.name.clone()))
        .collect();
    let unit_rows: Vec<(String, String)> = snapshot
        .units
        .iter()
        .filter(|unit| unit.kind == scope_text)
        .map(|unit| (unit.id.clone(), unit.name.clone()))
        .collect();
    let picked_subject = snapshot
        .subjects
        .iter()
        .find(|row| row.id == subject_text)
        .cloned();
    rsx! {
        label { class: "it-form-label",
            "Person"
            select {
                class: "it-select",
                value: "{subject_text}",
                aria_label: if invite { "Person to invite" } else { "Person for access" },
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut s = subject;
                    s.set(evt.value());
                },
                option { value: "", "Choose person" }
                for (subject_id, subject_name, _) in subject_rows.clone() {
                    option { key: "{subject_id}", value: "{subject_id}", "{subject_name}" }
                }
            }
        }
        if picked_subject.as_ref().is_some_and(|row| !row.has_user) && !invite {
            p { class: "it-muted", "This person has no account yet, so access cannot be granted here. Use Invite person below." }
        }
        if picked_subject.as_ref().is_some_and(|row| row.has_user) && invite {
            p { class: "it-muted", "This person already has an account, so they cannot be invited here. Use Access request above." }
        }
        if subject_rows.is_empty() && invite {
            p { class: "it-muted", "No person without an account and with an email address is available to invite. Nothing can be prepared here." }
        }
        label { class: "it-form-label",
            "Role"
            select {
                class: "it-select",
                value: "{role_text}",
                aria_label: "Role to grant",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut r = role;
                    r.set(evt.value());
                },
                option { value: "", "Choose role" }
                for (role_id, role_name) in role_rows.clone() {
                    option { key: "{role_id}", value: "{role_id}", "{role_name}" }
                }
            }
        }
        if role_rows.is_empty() {
            p { class: "it-muted", "No role can be granted with your current access. Nothing can be prepared here." }
        }
        label { class: "it-form-label",
            "Scope"
            select {
                class: "it-select",
                value: "{scope_text}",
                aria_label: "Access scope",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut s = scope;
                    s.set(evt.value());
                    let mut n = node;
                    n.set(String::new());
                },
                for kind in SCOPE_KINDS {
                    option { key: "{kind}", value: "{kind}", "{kind}" }
                }
            }
        }
        if scope_text != "holding" {
            label { class: "it-form-label",
                "Scope place"
                select {
                    class: "it-select",
                    value: "{node_text}",
                    aria_label: "Scope place",
                    disabled: busy,
                    onchange: move |evt| {
                        touch.call(());
                        let mut n = node;
                        n.set(evt.value());
                    },
                    option { value: "", "Choose place" }
                    for (unit_id, unit_name) in unit_rows.clone() {
                        option { key: "{unit_id}", value: "{unit_id}", "{unit_name}" }
                    }
                }
            }
            if unit_rows.is_empty() {
                p { class: "it-muted", "No place is available for this scope. Nothing can be prepared here." }
            }
        }
        label { class: "it-form-label",
            "Access until"
            input {
                class: "it-search-input",
                r#type: "datetime-local",
                value: "{until_text}",
                aria_label: "Access until",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut u = until;
                    u.set(evt.value());
                },
            }
        }
        if snapshot.authorizing_until > 0 {
            p { class: "it-muted", "Access can run no later than {format_millis(snapshot.authorizing_until)}." }
        }
        label { class: "it-form-label",
            "Reason"
            textarea {
                class: "it-search-input",
                rows: "3",
                value: "{reason_text}",
                placeholder: if invite { "Why is this person being invited?" } else { "Why is this access being requested?" },
                aria_label: if invite { "Invitation reason" } else { "Access reason" },
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut r = reason;
                    r.set(evt.value());
                },
            }
        }
        if invite {
            p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Inviting needs iam.access.apply access. The person is invited to the email address on file." }
        }
        if !invite {
            p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Granting access needs iam.access.apply access." }
        }
        div { class: "it-action-row",
            button {
                class: "it-btn",
                disabled: busy || !can_review,
                onclick: move |_| {
                    let node_now = node.read().clone();
                    let node_ref: Option<&str> = if node_now.is_empty() {
                        None
                    } else {
                        Some(node_now.as_str())
                    };
                    let until_now = parse_local_millis(&until.read()).unwrap_or(0);
                    let built_opt = if invite {
                        new_invite_change(
                            &snap_click,
                            &subject.read(),
                            &role.read(),
                            &scope.read(),
                            node_ref,
                            until_now,
                            &reason.read(),
                        )
                    } else {
                        new_grant_change(
                            &snap_click,
                            &subject.read(),
                            &role.read(),
                            &scope.read(),
                            node_ref,
                            until_now,
                            &reason.read(),
                        )
                    };
                    let Some(built) = built_opt else {
                        return;
                    };
                    let marker_text = built.to_string();
                    let mut c = change;
                    c.set(Some(built));
                    let mut s = stage;
                    s.set(None);
                    let mut pf = preview_failed;
                    pf.set(None);
                    let mut af = apply_failed;
                    af.set(None);
                    let mut n = notice;
                    n.set(None);
                    let mut k = key_error;
                    k.set(None);
                    let mut h = held;
                    h.set(None);
                    let mut m = marker;
                    m.set(Some(marker_text));
                },
                {if invite { "Review invitation" } else { "Review access request" }}
            }
        }
        { review_box(stage, preview_failed, held, attempt, apply_failed, notice, key_error, preview_busy, apply_busy, retry_preview, check_apply, cancel_preview) }
    }
}


#[allow(non_snake_case)]
pub fn AccessSetup(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let snapshot_r = use_resource(move || {
        let p = first.clone();
        async move { p.get_access_snapshot().await }
    });
    let r_name = use_signal(String::new);
    let r_perms = use_signal(Vec::<String>::new);
    let r_scopes = use_signal(|| vec!["holding".to_owned()]);
    let r_reason = use_signal(String::new);
    let r_change = use_signal(|| None::<Value>);
    let r_marker = use_signal(|| None::<String>);
    let r_stage = use_signal(|| None::<AccessPreview>);
    let r_preview_failed = use_signal(|| None::<ItError>);
    let r_held = use_signal(|| None::<HeldApply>);
    let r_attempt = use_signal(|| None::<HeldApply>);
    let r_apply_failed = use_signal(|| None::<ItError>);
    let r_notice = use_signal(|| None::<String>);
    let r_key_error = use_signal(|| None::<String>);
    let r_preview_port = port.clone();
    let r_preview_r = use_resource(move || {
        let p = r_preview_port.clone();
        async move {
            let marker = r_marker.read().clone();
            match marker {
                Some(marker) => match r_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let r_apply_port = port.clone();
    let r_apply_r = use_resource(move || {
        let p = r_apply_port.clone();
        async move {
            let held_now = r_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = r_marker.read().clone() else {
            return;
        };
        let outcome = (*r_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = r_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut s = r_stage;
                s.set(Some(preview));
            }
            Err(error) => {
                let mut f = r_preview_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let spent = r_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*r_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = r_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut n = r_notice;
                n.set(Some(format!(
                    "Role created ({}). It is ready to grant access.",
                    receipt.id
                )));
                let mut s = r_stage;
                s.set(None);
                let mut c = r_change;
                c.set(None);
                let mut h = r_held;
                h.set(None);
                let mut nm = r_name;
                nm.set(String::new());
                let mut ps = r_perms;
                ps.set(Vec::new());
                let mut sc = r_scopes;
                sc.set(vec!["holding".to_owned()]);
                let mut rs = r_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let mut f = r_apply_failed;
                f.set(Some(error));
            }
        }
    });
    let g_subject = use_signal(String::new);
    let g_role = use_signal(String::new);
    let g_scope = use_signal(|| "holding".to_owned());
    let g_node = use_signal(String::new);
    let g_until = use_signal(String::new);
    let g_reason = use_signal(String::new);
    let g_change = use_signal(|| None::<Value>);
    let g_marker = use_signal(|| None::<String>);
    let g_stage = use_signal(|| None::<AccessPreview>);
    let g_preview_failed = use_signal(|| None::<ItError>);
    let g_held = use_signal(|| None::<HeldApply>);
    let g_attempt = use_signal(|| None::<HeldApply>);
    let g_apply_failed = use_signal(|| None::<ItError>);
    let g_notice = use_signal(|| None::<String>);
    let g_key_error = use_signal(|| None::<String>);
    let g_preview_port = port.clone();
    let g_preview_r = use_resource(move || {
        let p = g_preview_port.clone();
        async move {
            let marker = g_marker.read().clone();
            match marker {
                Some(marker) => match g_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let g_apply_port = port.clone();
    let g_apply_r = use_resource(move || {
        let p = g_apply_port.clone();
        async move {
            let held_now = g_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = g_marker.read().clone() else {
            return;
        };
        let outcome = (*g_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = g_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut s = g_stage;
                s.set(Some(preview));
            }
            Err(error) => {
                let mut f = g_preview_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let spent = g_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*g_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = g_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let text = match &receipt.assignment_id {
                    Some(assignment_id) => {
                        format!("Access granted. Assignment {assignment_id} is now active.")
                    }
                    None => "Access granted.".to_owned(),
                };
                let mut n = g_notice;
                n.set(Some(text));
                let mut s = g_stage;
                s.set(None);
                let mut c = g_change;
                c.set(None);
                let mut h = g_held;
                h.set(None);
                let mut su = g_subject;
                su.set(String::new());
                let mut ro = g_role;
                ro.set(String::new());
                let mut sc = g_scope;
                sc.set("holding".to_owned());
                let mut nd = g_node;
                nd.set(String::new());
                let mut un = g_until;
                un.set(String::new());
                let mut rs = g_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let mut f = g_apply_failed;
                f.set(Some(error));
            }
        }
    });
    let i_subject = use_signal(String::new);
    let i_role = use_signal(String::new);
    let i_scope = use_signal(|| "holding".to_owned());
    let i_node = use_signal(String::new);
    let i_until = use_signal(String::new);
    let i_reason = use_signal(String::new);
    let i_change = use_signal(|| None::<Value>);
    let i_marker = use_signal(|| None::<String>);
    let i_stage = use_signal(|| None::<AccessPreview>);
    let i_preview_failed = use_signal(|| None::<ItError>);
    let i_held = use_signal(|| None::<HeldApply>);
    let i_attempt = use_signal(|| None::<HeldApply>);
    let i_apply_failed = use_signal(|| None::<ItError>);
    let i_notice = use_signal(|| None::<String>);
    let i_key_error = use_signal(|| None::<String>);
    let i_preview_port = port.clone();
    let i_preview_r = use_resource(move || {
        let p = i_preview_port.clone();
        async move {
            let marker = i_marker.read().clone();
            match marker {
                Some(marker) => match i_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let i_apply_port = port.clone();
    let i_apply_r = use_resource(move || {
        let p = i_apply_port.clone();
        async move {
            let held_now = i_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = i_marker.read().clone() else {
            return;
        };
        let outcome = (*i_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = i_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut s = i_stage;
                s.set(Some(preview));
            }
            Err(error) => {
                let mut f = i_preview_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let spent = i_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*i_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = i_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let text = match &receipt.invitation_id {
                    Some(invitation_id) => {
                        format!("Invitation sent. Invitation {invitation_id} is ready for the person to accept.")
                    }
                    None => "Invitation sent.".to_owned(),
                };
                let mut n = i_notice;
                n.set(Some(text));
                let mut s = i_stage;
                s.set(None);
                let mut c = i_change;
                c.set(None);
                let mut h = i_held;
                h.set(None);
                let mut su = i_subject;
                su.set(String::new());
                let mut ro = i_role;
                ro.set(String::new());
                let mut sc = i_scope;
                sc.set("holding".to_owned());
                let mut nd = i_node;
                nd.set(String::new());
                let mut un = i_until;
                un.set(String::new());
                let mut rs = i_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let mut f = i_apply_failed;
                f.set(Some(error));
            }
        }
    });
    let e_role = use_signal(String::new);
    let e_name = use_signal(String::new);
    let e_perms = use_signal(Vec::<String>::new);
    let e_scopes = use_signal(|| vec!["holding".to_owned()]);
    let e_reason = use_signal(String::new);
    let e_change = use_signal(|| None::<Value>);
    let e_marker = use_signal(|| None::<String>);
    let e_stage = use_signal(|| None::<AccessPreview>);
    let e_preview_failed = use_signal(|| None::<ItError>);
    let e_held = use_signal(|| None::<HeldApply>);
    let e_attempt = use_signal(|| None::<HeldApply>);
    let e_apply_failed = use_signal(|| None::<ItError>);
    let e_notice = use_signal(|| None::<String>);
    let e_key_error = use_signal(|| None::<String>);
    let e_preview_port = port.clone();
    let e_preview_r = use_resource(move || {
        let p = e_preview_port.clone();
        async move {
            let marker = e_marker.read().clone();
            match marker {
                Some(marker) => match e_change.read().clone() {
                    Some(change) => Some((marker, p.preview_access_change(&change).await)),
                    None => None,
                },
                None => None,
            }
        }
    });
    let e_apply_port = port.clone();
    let e_apply_r = use_resource(move || {
        let p = e_apply_port.clone();
        async move {
            let held_now = e_attempt.read().clone();
            match held_now {
                Some(held_now) => Some((
                    held_now.key.clone(),
                    p.apply_access_change(&held_now.token, &held_now.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(marker) = e_marker.read().clone() else {
            return;
        };
        let outcome = (*e_preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != marker {
            return;
        }
        let mut m = e_marker;
        m.set(None);
        match result {
            Ok(preview) => {
                let mut st = e_stage;
                st.set(Some(preview));
            }
            Err(error) => {
                let mut f = e_preview_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let spent = e_attempt.read().clone();
        let Some(spent) = spent else {
            return;
        };
        let outcome = (*e_apply_r.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != spent.key {
            return;
        }
        let mut a = e_attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut n = e_notice;
                n.set(Some(format!(
                    "Role updated ({}). The snapshot is reloading.",
                    receipt.id
                )));
                let mut st = e_stage;
                st.set(None);
                let mut c = e_change;
                c.set(None);
                let mut h = e_held;
                h.set(None);
                let mut ro = e_role;
                ro.set(String::new());
                let mut nm = e_name;
                nm.set(String::new());
                let mut ps = e_perms;
                ps.set(Vec::new());
                let mut sc = e_scopes;
                sc.set(vec!["holding".to_owned()]);
                let mut rs = e_reason;
                rs.set(String::new());
                let mut snap = snapshot_r;
                snap.restart();
            }
            Err(error) => {
                let mut f = e_apply_failed;
                f.set(Some(error));
            }
        }
    });
    let reload_setup = Callback::new(move |_: ()| {
        let mut r = snapshot_r;
        r.restart();
    });
    let got = snapshot_r.read();
    let retry_snapshot = Callback::new(move |_: ()| {
        let mut r = snapshot_r;
        r.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            { head("Access setup", &holding_slug) }
            match view((*got).as_ref()) {
                View::Wait => rsx! {
                    section { class: "it-card", aria_label: "Access setup",
                        p { class: "it-muted", role: "status", "Loading…" }
                    }
                },
                View::Fail(error) => rsx! {
                    section { class: "it-card", aria_label: "Access setup",
                        { fail_block(error, retry_snapshot) }
                    }
                },
                View::Ready(snapshot) => {
                    if snapshot.can_apply {
                        rsx! {
                            div {
                                section { class: "it-card", aria_label: "Role settings",
                                    h2 { class: "it-h2", "Role settings" }
                                    p { class: "it-muted", "Create a role from permissions you can grant. The role is reviewed before it is created." }
                                    { role_setup_panel(snapshot, r_name, r_perms, r_scopes, r_reason, None, r_change, r_marker, r_stage, r_preview_failed, r_held, r_attempt, r_apply_failed, r_notice, r_key_error, reload_setup.clone()) }
                                }
                                section { class: "it-card", aria_label: "Edit custom role",
                                    h2 { class: "it-h2", "Edit custom role" }
                                    p { class: "it-muted", "Change the name, permissions, or scopes of a custom role from the access snapshot. Built-in roles cannot be edited. The change is reviewed before it is applied." }
                                    { role_setup_panel(snapshot, e_name, e_perms, e_scopes, e_reason, Some(e_role), e_change, e_marker, e_stage, e_preview_failed, e_held, e_attempt, e_apply_failed, e_notice, e_key_error, reload_setup.clone()) }
                                }
                                section { class: "it-card", aria_label: "Access request",
                                    h2 { class: "it-h2", "Access request" }
                                    p { class: "it-muted", "Request access for a person with a delegable role. The request is reviewed before it is granted." }
                                    { grant_setup_panel(snapshot, false, g_subject, g_role, g_scope, g_node, g_until, g_reason, g_change, g_marker, g_stage, g_preview_failed, g_held, g_attempt, g_apply_failed, g_notice, g_key_error, reload_setup.clone()) }
                                }
                                section { class: "it-card", aria_label: "Invite person",
                                    h2 { class: "it-h2", "Invite person" }
                                    p { class: "it-muted", "Invite a person who has no account yet to an email address on file with a delegable role. The invitation is reviewed before it is sent." }
                                    { grant_setup_panel(snapshot, true, i_subject, i_role, i_scope, i_node, i_until, i_reason, i_change, i_marker, i_stage, i_preview_failed, i_held, i_attempt, i_apply_failed, i_notice, i_key_error, reload_setup) }
                                }
                            }
                        }
                    } else {
                        rsx! {
                            section { class: "it-card", aria_label: "Access setup",
                                div { class: "it-empty",
                                    p { class: "it-empty-title", "Access setup is not open to your access" }
                                    p { class: "it-muted", "Preparing roles or access requests needs iam.access.apply. Ask a holding administrator if this access is required." }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ItSuite(port: Arc<dyn ItPort>, holding_slug: String) -> Element {
    let ent_port = port.clone();
    let ent_probe = use_resource(move || {
        let p = ent_port.clone();
        async move { p.list_entries(None).await }
    });
    let asg_port = port.clone();
    let asg_probe = use_resource(move || {
        let p = asg_port.clone();
        async move { p.list_assignments().await }
    });
    let snap_port = port.clone();
    let snap_probe = use_resource(move || {
        let p = snap_port.clone();
        async move { p.get_access_snapshot().await }
    });
    let mut section = use_signal(|| Section::Home);
    use_effect(move || {
        let list = open_sections(
            (*ent_probe.read()).as_ref(),
            (*asg_probe.read()).as_ref(),
            (*snap_probe.read()).as_ref(),
        );
        let cur = *section.read();
        if !list.contains(&cur) {
            if let Some(first) = list.first() {
                let mut next = section;
                next.set(*first);
            }
        }
    });
    let got_ent = ent_probe.read();
    let got_asg = asg_probe.read();
    let got_snap = snap_probe.read();
    let open = open_sections(
        (*got_ent).as_ref(),
        (*got_asg).as_ref(),
        (*got_snap).as_ref(),
    );
    let settled = (*got_ent).is_some() && (*got_asg).is_some() && (*got_snap).is_some();
    let cur = *section.read();
    let retry_probes = Callback::new(move |_: ()| {
        let mut ent = ent_probe;
        ent.restart();
        let mut asg = asg_probe;
        asg.restart();
        let mut snap = snap_probe;
        snap.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            nav { class: "it-nav", role: "tablist", aria_label: "Technology sections",
                for sec in open.clone() {
                    button {
                        key: "{tab_id(sec)}",
                        id: "{tab_id(sec)}",
                        class: if sec == cur { "it-tab it-tab-active" } else { "it-tab" },
                        role: "tab",
                        aria_selected: if sec == cur { "true" } else { "false" },
                        tabindex: if sec == cur { "0" } else { "-1" },
                        onclick: move |_| section.set(sec),
                        onkeydown: move |evt| {
                            let list = open_sections(
                                (*ent_probe.read()).as_ref(),
                                (*asg_probe.read()).as_ref(),
                                (*snap_probe.read()).as_ref(),
                            );
                            let next = match evt.key() {
                                Key::Named(NamedKey::ArrowRight) => step_in(&list, sec, true),
                                Key::Named(NamedKey::ArrowLeft) => step_in(&list, sec, false),
                                Key::Named(NamedKey::Home) => list.first().copied(),
                                Key::Named(NamedKey::End) => list.last().copied(),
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
            if !settled && open.is_empty() {
                p { class: "it-muted", role: "status", "Checking which sections your access opens\u{2026}" }
            }
            if settled && open.is_empty() {
                section { class: "it-card", aria_label: "Technology sections",
                    div { class: "it-empty",
                        p { class: "it-empty-title", "No Technology sections are open to your access" }
                        p { class: "it-muted", "Your access does not open the access entries, assignments, or access setup reads. Ask a holding administrator if this access is required." }
                        button {
                            class: "it-btn it-btn-ghost",
                            onclick: move |_| retry_probes.call(()),
                            "Check again"
                        }
                    }
                }
            }
            if open.contains(&cur) {
                div {
                    role: "tabpanel",
                    aria_labelledby: "{tab_id(cur)}",
                    class: "it-panel",
                    match cur {
                        Section::Home => rsx! { { ItHome(port.clone(), holding_slug.clone()) } },
                        Section::Entries => rsx! { { EntryList(port.clone(), holding_slug.clone()) } },
                        Section::Assignments => rsx! { { AssignmentList(port.clone(), holding_slug.clone()) } },
                        Section::AccessSetup => rsx! { { AccessSetup(port.clone(), holding_slug.clone()) } },
                    }
                }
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
        assert_eq!(section_step(Section::Assignments, true), Section::AccessSetup);
        assert_eq!(section_step(Section::AccessSetup, true), Section::Home);
        assert_eq!(section_step(Section::Home, false), Section::AccessSetup);
        assert_eq!(section_step(Section::AccessSetup, false), Section::Assignments);
        assert_eq!(section_step(Section::Entries, false), Section::Home);
    }

    #[test]
    fn tab_ids_are_stable_and_unique() {
        let ids: Vec<String> = Section::all().iter().map(|sec| tab_id(*sec)).collect();
        assert_eq!(
            ids,
            vec![
                "it-tab-home",
                "it-tab-entries",
                "it-tab-assignments",
                "it-tab-access-setup"
            ]
        );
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
    fn toggle_in_adds_and_removes() {
        let mut list: Vec<String> = Vec::new();
        toggle_in(&mut list, "holding");
        assert_eq!(list, vec!["holding".to_owned()]);
        toggle_in(&mut list, "branch");
        assert_eq!(list, vec!["holding".to_owned(), "branch".to_owned()]);
        toggle_in(&mut list, "holding");
        assert_eq!(list, vec!["branch".to_owned()]);
    }

    #[test]
    fn can_revoke_only_for_active_in_range_assignments() {
        assert!(can_revoke(&sample_assignment(true, 3)));
        assert!(can_revoke(&sample_assignment(true, 1)));
        assert!(!can_revoke(&sample_assignment(false, 3)));
        assert!(!can_revoke(&sample_assignment(true, 0)));
        assert!(!can_revoke(&sample_assignment(true, 1_000_000_001)));
    }

    #[test]
    fn write_failures_lock_and_conflicts_are_not_retryable() {
        assert!(write_uncertain(&ItError::Uncertain("lost".to_owned())));
        assert!(write_uncertain(&ItError::Unavailable("down".to_owned())));
        assert!(!write_uncertain(&ItError::Conflict("stale".to_owned())));
        assert!(write_locked(&ItError::Conflict("stale".to_owned())));
        assert!(write_locked(&ItError::Uncertain("lost".to_owned())));
        assert!(!write_locked(&ItError::Invalid("bad".to_owned())));
        assert!(!write_locked(&ItError::Unauthorized));
        assert!(!retryable(&ItError::Conflict("stale".to_owned())));
        assert!(retryable(&ItError::Uncertain("lost".to_owned())));
    }
    fn snap(can_apply: bool) -> AccessSnapshot {
        AccessSnapshot {
            subjects: Vec::new(),
            roles: Vec::new(),
            units: Vec::new(),
            permissions: Vec::new(),
            can_apply,
            authorizing_until: 0,
        }
    }

    fn empty_entries() -> Result<EntryPage, ItError> {
        Ok(EntryPage {
            items: Vec::new(),
            total: 0,
            next_cursor: None,
        })
    }

    fn empty_assignments() -> Result<AssignmentPage, ItError> {
        Ok(AssignmentPage { items: Vec::new() })
    }

    #[test]
    fn denied_probe_hides_section_from_picker() {
        let denied: Result<EntryPage, ItError> = Err(ItError::Unauthorized);
        let granted = empty_assignments();
        assert_eq!(
            section_grant(Section::Entries, Some(&denied), None, None),
            Grant::Denied
        );
        assert_eq!(
            section_grant(Section::Home, Some(&denied), Some(&granted), None),
            Grant::Denied
        );
        let open = open_sections(Some(&denied), Some(&granted), None);
        assert!(!open.contains(&Section::Entries));
        assert!(!open.contains(&Section::Home));
        assert!(open.contains(&Section::Assignments));
    }

    #[test]
    fn home_opens_only_when_both_lists_grant() {
        let ent = empty_entries();
        let asg = empty_assignments();
        assert_eq!(
            section_grant(Section::Home, Some(&ent), Some(&asg), None),
            Grant::Granted
        );
        assert_eq!(
            section_grant(Section::Home, Some(&ent), None, None),
            Grant::Pending
        );
        let down: Result<AssignmentPage, ItError> =
            Err(ItError::Unavailable("down".to_owned()));
        assert_eq!(
            section_grant(Section::Home, Some(&ent), Some(&down), None),
            Grant::Unknown
        );
        assert_eq!(
            section_grant(Section::Assignments, Some(&ent), Some(&down), None),
            Grant::Unknown
        );
        assert!(open_sections(Some(&ent), Some(&down), None).contains(&Section::Assignments));
    }

    #[test]
    fn access_setup_opens_only_with_server_can_apply() {
        assert_eq!(
            section_grant(
                Section::AccessSetup,
                None,
                None,
                Some(&Ok(snap(true)))
            ),
            Grant::Granted
        );
        assert_eq!(
            section_grant(
                Section::AccessSetup,
                None,
                None,
                Some(&Ok(snap(false)))
            ),
            Grant::Denied
        );
        let down: Result<AccessSnapshot, ItError> =
            Err(ItError::Unavailable("down".to_owned()));
        assert_eq!(
            section_grant(Section::AccessSetup, None, None, Some(&down)),
            Grant::Unknown
        );
        assert_eq!(
            section_grant(Section::AccessSetup, None, None, None),
            Grant::Pending
        );
        assert!(
            !open_sections(None, None, Some(&Ok(snap(false))))
                .contains(&Section::AccessSetup)
        );
    }

    #[test]
    fn step_in_wraps_within_open_sections() {
        let list = vec![Section::Entries, Section::AccessSetup];
        assert_eq!(
            step_in(&list, Section::Entries, true),
            Some(Section::AccessSetup)
        );
        assert_eq!(
            step_in(&list, Section::AccessSetup, true),
            Some(Section::Entries)
        );
        assert_eq!(
            step_in(&list, Section::Entries, false),
            Some(Section::AccessSetup)
        );
        assert_eq!(step_in(&[], Section::Home, true), None);
    }
}
