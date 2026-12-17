use std::sync::Arc;

use dioxus::prelude::*;

use erpx_client::new_intent_nonce;

use crate::port::{
    CONTRACT_FILTERS, KINDS, LegalDetail, LegalError, LegalPort, LegalRecord, RELATIONS,
    RecordPage, assign_key, assignable_state, checked_comment, checked_name, checked_owner,
    checked_reason, checked_target, checked_text, comment_key, doc_key, filter_state, hold_key,
    link_key, next_states, transition_key, valid_relation,
};

const CSS: &str = include_str!("legal.css");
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
    Fail(&'a LegalError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, LegalError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &LegalError) -> String {
    match error {
        LegalError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        LegalError::Forbidden => {
            "Access denied — your role does not include Legal. Ask an administrator for Legal access, then try again."
                .to_owned()
        }
        LegalError::NotFound => "That record was not found.".to_owned(),
        LegalError::Unavailable(message) => message.clone(),
        LegalError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &LegalError) -> bool {
    matches!(
        error,
        LegalError::Unauthorized | LegalError::Unavailable(_)
    )
}

pub fn record_row(record: &LegalRecord) -> Row {
    Row {
        id: record.id.clone(),
        title: record.title.clone(),
        sub: join_bits(&[&record.state, &record.priority]),
        amount: record.due_date.clone(),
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

pub fn record_rows(page: &RecordPage) -> Vec<Row> {
    page.items.iter().map(record_row).collect()
}

const KIND_TITLES: [(&str, &str, &str); 12] = [
    ("request", "Requests", "Request"),
    ("matter", "Matters", "Matter"),
    ("contract", "Contracts", "Contract"),
    ("obligation", "Obligations", "Obligation"),
    ("compliance", "Compliance", "Compliance"),
    ("license", "Licenses", "License"),
    ("corporate", "Corporate", "Corporate"),
    ("ip", "IP", "IP"),
    ("privacy", "Privacy", "Privacy"),
    ("counsel", "Counsel", "Counsel"),
    ("template", "Templates", "Template"),
    ("rule", "Rules", "Rule"),
];

pub fn kind_title(kind: &str) -> &'static str {
    KIND_TITLES
        .iter()
        .find(|(seen, _, _)| *seen == kind)
        .map(|(_, title, _)| *title)
        .unwrap_or("Records")
}

pub fn kind_name(kind: &str) -> &'static str {
    KIND_TITLES
        .iter()
        .find(|(seen, _, _)| *seen == kind)
        .map(|(_, _, name)| *name)
        .unwrap_or("Record")
}

pub fn board_kind(view: &str) -> Option<&'static str> {
    KINDS.iter().copied().find(|kind| *kind == view)
}

pub fn due_rows(page: &RecordPage, due_only: bool, soonest: bool) -> Vec<Row> {
    let mut items: Vec<&LegalRecord> = page
        .items
        .iter()
        .filter(|record| !due_only || !record.due_date.is_empty())
        .collect();
    if soonest {
        items.sort_by(|left, right| {
            left.due_date
                .is_empty()
                .cmp(&right.due_date.is_empty())
                .then_with(|| left.due_date.cmp(&right.due_date))
        });
    }
    items.iter().map(|record| record_row(record)).collect()
}

pub fn deadline_rows(pages: &[RecordPage]) -> Vec<LegalRecord> {
    let mut rows: Vec<LegalRecord> = pages
        .iter()
        .flat_map(|page| page.items.iter())
        .filter(|record| !record.due_date.is_empty())
        .cloned()
        .collect();
    rows.sort_by(|left, right| {
        left.due_date
            .cmp(&right.due_date)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.id.cmp(&right.id))
    });
    rows.dedup_by(|left, right| left.kind == right.kind && left.id == right.id);
    rows
}

pub fn deadline_page_ok(page: &RecordPage, kind: &str, want: i64) -> bool {
    want >= 1
        && page.page == want
        && page.total >= 0
        && page.items.iter().all(|record| record.kind == kind)
}

fn board_pager(label: &str, page: &RecordPage, prev: Callback<()>, next: Callback<()>) -> Element {
    rsx! {
        div { class: "leg-pager", aria_label: "{label} pages",
            button {
                class: "leg-btn leg-btn-ghost",
                disabled: page.page <= 1,
                onclick: move |_| prev.call(()),
                "Previous"
            }
            span { class: "leg-muted", "{label} page {page.page} · {page.total} total" }
            button {
                class: "leg-btn leg-btn-ghost",
                disabled: !page.has_more,
                onclick: move |_| next.call(()),
                "Next"
            }
        }
    }
}

fn picked_is(want: &Option<(String, String)>, kind: &str, id: &str) -> bool {
    want.as_ref()
        .is_some_and(|(seen_kind, seen_id)| seen_kind == kind && seen_id == id)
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
        div { class: "leg-head",
            p { class: "leg-eyebrow", "Legal · {slug}" }
            h1 { class: "leg-title", "{title}" }
        }
    }
}

fn fail_block(error: &LegalError, retry: Callback<()>) -> Element {
    if *error == LegalError::Unauthorized {
        rsx! {
            div { class: "leg-signin", role: "alert",
                p { class: "leg-signin-title", "Sign-in required" }
                p { class: "leg-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "leg-btn leg-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "leg-load-error",
                p { class: "leg-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "leg-btn leg-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TransitionRequest {
    kind: String,
    id: String,
    state: String,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[derive(Clone)]
struct FormPort(Arc<dyn LegalPort>);

impl PartialEq for FormPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn TransitionForm(
    port: FormPort,
    detail: LegalDetail,
    on_saved: Callback<()>,
) -> Element {
    transition_form(port.0, detail, on_saved)
}

fn transition_form(
    port: Arc<dyn LegalPort>,
    detail: LegalDetail,
    on_saved: Callback<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut target = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<TransitionRequest>);
    let mut want_facts = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want_facts.read().clone() {
                Some((kind, id)) => p.facts_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p
                    .transition_exact(
                        &request.kind,
                        &request.id,
                        &request.state,
                        &request.reason,
                        request.expected_version,
                        &request.expected_state,
                        &request.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let options = next_states(&record.kind, &record.state);
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(request))
            if request.kind == record.kind
                && request.id == record.id
                && done.id == record.id
                && done.state == request.state
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request)) if request.kind == record.kind && request.id == record.id => {
            (None, Some(error.clone()))
        }
        _ => (None, None),
    };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let open_now = open.read().clone();
    let target_now = target.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let editable = facts_current
        .as_ref()
        .is_some_and(|facts| facts.can_edit);
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_facts.set(Some((check_kind.clone(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        target.set(String::new());
        reason.set(String::new());
        want_facts.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let submit_options = options.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let locked = submitting || uncertain;
    rsx! {
        div { class: "leg-transition", aria_label: "Change record state",
            h3 { class: "leg-h3", "Change state" }
            if options.is_empty() {
                p { class: "leg-muted", role: "status", "This record cannot move to another state from {record.state}." }
            }
            if !options.is_empty() && receipt.is_none() && !open_now {
                p { class: "leg-muted", "Moving this record also records your reason. Your permission is checked again when it is recorded." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_facts.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Change state…"
                }
            }
            if !options.is_empty() && receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && !facts_waiting && facts_now.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "This record is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload record"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before changing it." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this record"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload record"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this record, but your role cannot change its state." }
                }
                if editable {
                    if let Some(error) = &submit_error {
                        div { class: "leg-load-error",
                            p { class: "leg-error", role: "alert", "{error_line(error)}" }
                            div { class: "leg-form-actions",
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_submit.call(()),
                                    "Try again"
                                }
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload.call(()),
                                    "Refresh record"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Next state"
                        select {
                            class: "leg-input",
                            value: "{target_now}",
                            disabled: locked,
                            onchange: move |event| target.set(event.value()),
                            option { value: "", "Choose the next state" }
                            for state in options.clone() {
                                option { key: "{state}", value: "{state}", "{state}" }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Reason"
                        textarea {
                            class: "leg-input",
                            rows: 3,
                            value: "{reason_now}",
                            disabled: locked,
                            oninput: move |event| reason.set(event.value()),
                        }
                    }
                    p { class: "leg-muted", "A reason of at least 3 characters is recorded with the change." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let picked = target.read().clone();
                                let text = reason.read().clone();
                                match checked_reason(&text) {
                                    None => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000)."
                                            .to_owned(),
                                    )),
                                    Some(_clean)
                                        if !submit_options.contains(&picked.as_str()) =>
                                    {
                                        validation.set(Some(
                                            "Choose the next state.".to_owned(),
                                        ));
                                    }
                                    Some(clean)
                                        if uncertain && matches!(&held_intent, Some(held) if held.state != picked || held.reason != clean) =>
                                    {
                                        validation.set(Some(
                                            "Try again with the same details, or refresh the record."
                                                .to_owned(),
                                        ));
                                    }
                                    Some(clean) => match &held_facts {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(facts) => {
                                            let held_same = uncertain && matches!(&held_intent, Some(held) if held.state == picked && held.reason == clean);
                                            if held_same {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                match new_intent_nonce().and_then(|nonce| {
                                                    transition_key(
                                                        &submit_id,
                                                        facts.version,
                                                        &picked,
                                                        &clean,
                                                        &nonce,
                                                    )
                                                }) {
                                                    Some(key) => {
                                                        validation.set(None);
                                                        intent.set(Some(TransitionRequest {
                                                            kind: submit_kind.clone(),
                                                            id: submit_id.clone(),
                                                            state: picked,
                                                            reason: clean,
                                                            expected_version: facts.version,
                                                            expected_state: facts.state.clone(),
                                                            key,
                                                        }));
                                                        let mut s = submit;
                                                        s.restart();
                                                    }
                                                    None => validation.set(Some(
                                                        "Secure request key is unavailable. Reload the page, then try again."
                                                            .to_owned(),
                                                    )),
                                                }
                                            }
                                        }
                                    },
                                }
                            },
                            if submitting { "Recording…" } else { "Record state change" }
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                open.set(false);
                                intent.set(None);
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                            },
                            "Cancel"
                        }
                    }
                }
            }
            if let Some(done) = &receipt {
                div { class: "leg-done", role: "status",
                    p { class: "leg-empty-title", "State change recorded" }
                    p { class: "leg-muted", "{kind_name(&record.kind)} {done.id} is now {done.state} (version {done.version}). Reload to review the updated record." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload record"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssignRequest {
    kind: String,
    id: String,
    owner: String,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn AssignForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    assign_form(port.0, detail, on_saved)
}

fn assign_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut owner = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<AssignRequest>);
    let mut want_facts = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want_facts.read().clone() {
                Some((kind, id)) => p.facts_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p
                    .assign_exact(
                        &request.kind,
                        &request.id,
                        &request.owner,
                        &request.reason,
                        request.expected_version,
                        &request.expected_state,
                        &request.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let assignable = assignable_state(&record.state);
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(request))
            if request.kind == record.kind
                && request.id == record.id
                && done.id == record.id
                && done.owner_id == request.owner
                && done.state == request.expected_state
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request)) if request.kind == record.kind && request.id == record.id => {
            (None, Some(error.clone()))
        }
        _ => (None, None),
    };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let open_now = open.read().clone();
    let owner_now = owner.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let editable = facts_current.as_ref().is_some_and(|facts| facts.can_edit);
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_facts.set(Some((check_kind.clone(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        owner.set(String::new());
        reason.set(String::new());
        want_facts.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let current_owner = record.owner_id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let locked = submitting || uncertain;
    rsx! {
        div { class: "leg-transition", aria_label: "Change record owner",
            h3 { class: "leg-h3", "Owner" }
            if !assignable {
                p { class: "leg-muted", role: "status", "Reopen this record before changing its owner." }
            }
            if assignable && receipt.is_none() && !open_now {
                p { class: "leg-muted", "Currently owned by {record.owner_id}. Hand this record to another active person when its deadline needs a new owner. Your permission is checked again when it is recorded." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_facts.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Change owner…"
                }
            }
            if assignable && receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && !facts_waiting && facts_now.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "This record is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload record"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before changing its owner." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this record"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload record"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this record, but your role cannot change its owner." }
                }
                if editable {
                    if let Some(error) = &submit_error {
                        div { class: "leg-load-error",
                            p { class: "leg-error", role: "alert", "{error_line(error)}" }
                            div { class: "leg-form-actions",
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_submit.call(()),
                                    "Try again"
                                }
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload.call(()),
                                    "Refresh record"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "New owner"
                        input {
                            class: "leg-input",
                            type: "text",
                            value: "{owner_now}",
                            disabled: locked,
                            oninput: move |event| owner.set(event.value()),
                        }
                    }
                    p { class: "leg-muted", "Enter the user ID of an active person in this company. They gain edit access to this record." }
                    label { class: "leg-form-label",
                        "Reason"
                        textarea {
                            class: "leg-input",
                            rows: 3,
                            value: "{reason_now}",
                            disabled: locked,
                            oninput: move |event| reason.set(event.value()),
                        }
                    }
                    p { class: "leg-muted", "A reason of at least 3 characters is recorded with the change." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let picked = owner.read().clone();
                                let text = reason.read().clone();
                                match checked_owner(&picked) {
                                    None => validation.set(Some(
                                        "Choose an active person to own this record.".to_owned(),
                                    )),
                                    Some(clean_owner)
                                        if clean_owner == current_owner.trim() =>
                                    {
                                        validation.set(Some(
                                            "This record is already owned by that person."
                                                .to_owned(),
                                        ));
                                    }
                                    Some(clean_owner) => match checked_reason(&text) {
                                        None => validation.set(Some(
                                            "Record a reason of at least 3 characters (at most 4000)."
                                                .to_owned(),
                                        )),
                                        Some(clean_reason)
                                            if uncertain && matches!(&held_intent, Some(held) if held.owner != clean_owner || held.reason != clean_reason) =>
                                        {
                                            validation.set(Some(
                                                "Try again with the same details, or refresh the record."
                                                    .to_owned(),
                                            ));
                                        }
                                        Some(clean_reason) => match &held_facts {
                                            None => validation.set(Some(
                                                "Check this record before trying again.".to_owned(),
                                            )),
                                            Some(facts) => {
                                                let held_same = uncertain && matches!(&held_intent, Some(held) if held.owner == clean_owner && held.reason == clean_reason);
                                                if held_same {
                                                    validation.set(None);
                                                    let mut s = submit;
                                                    s.restart();
                                                } else {
                                                    match new_intent_nonce().and_then(|nonce| {
                                                        assign_key(
                                                            &submit_id,
                                                            facts.version,
                                                            &clean_owner,
                                                            &clean_reason,
                                                            &nonce,
                                                        )
                                                    }) {
                                                        Some(key) => {
                                                            validation.set(None);
                                                            intent.set(Some(AssignRequest {
                                                                kind: submit_kind.clone(),
                                                                id: submit_id.clone(),
                                                                owner: clean_owner,
                                                                reason: clean_reason,
                                                                expected_version: facts.version,
                                                                expected_state: facts.state.clone(),
                                                                key,
                                                            }));
                                                            let mut s = submit;
                                                            s.restart();
                                                        }
                                                        None => validation.set(Some(
                                                            "Secure request key is unavailable. Reload the page, then try again."
                                                                .to_owned(),
                                                        )),
                                                    }
                                                }
                                            }
                                        },
                                    },
                                }
                            },
                            if submitting { "Recording…" } else { "Record owner change" }
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                open.set(false);
                                intent.set(None);
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                            },
                            "Cancel"
                        }
                    }
                }
            }
            if let Some(done) = &receipt {
                div { class: "leg-done", role: "status",
                    p { class: "leg-empty-title", "Owner change recorded" }
                    p { class: "leg-muted", "{kind_name(&record.kind)} {done.id} is now owned by {done.owner_id} (version {done.version}). Reload to review the updated record." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload record"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CommentRequest {
    kind: String,
    id: String,
    body: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn CommentForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    comment_form(port.0, detail, on_saved)
}

fn comment_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<CommentRequest>);
    let mut want_facts = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want_facts.read().clone() {
                Some((kind, id)) => p.facts_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => {
                    p.comment_exact(
                        &request.kind,
                        &request.id,
                        &request.body,
                        request.expected_version,
                        &request.expected_state,
                        &request.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(request))
            if request.kind == record.kind
                && request.id == record.id
                && done.id == record.id
                && done.state == request.expected_state
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request)) if request.kind == record.kind && request.id == record.id => {
            (None, Some(error.clone()))
        }
        _ => (None, None),
    };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let open_now = open.read().clone();
    let text_now = text.read().clone();
    let validation_now = validation.read().clone();
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let editable = facts_current.as_ref().is_some_and(|facts| facts.can_edit);
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_facts.set(Some((check_kind.clone(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        text.set(String::new());
        want_facts.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let locked = submitting || uncertain;
    rsx! {
        div { class: "leg-transition", aria_label: "Add a comment",
            h3 { class: "leg-h3", "Comments" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Add an internal comment to this record. Your permission is checked again when it is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_facts.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Add a comment…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && !facts_waiting && facts_now.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "This record is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload record"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before commenting." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this record"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload record"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this record, but your role cannot add a comment." }
                }
                if editable {
                    if let Some(error) = &submit_error {
                        div { class: "leg-load-error",
                            p { class: "leg-error", role: "alert", "{error_line(error)}" }
                            div { class: "leg-form-actions",
                                if retryable(error) {
                                    button {
                                        class: "leg-btn leg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| retry_submit.call(()),
                                        "Try again"
                                    }
                                }
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload.call(()),
                                    "Refresh record"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Comment"
                        textarea {
                            class: "leg-input",
                            rows: 4,
                            value: "{text_now}",
                            disabled: locked,
                            oninput: move |event| text.set(event.value()),
                        }
                    }
                    p { class: "leg-muted", "An internal comment for people who can view this record, up to 20000 characters." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let picked = text.read().clone();
                                match checked_comment(&picked) {
                                    None => validation.set(Some(
                                        "Write a comment of at most 20000 characters."
                                            .to_owned(),
                                    )),
                                    Some(clean)
                                        if uncertain && matches!(&held_intent, Some(held) if held.body != clean) =>
                                    {
                                        validation.set(Some(
                                            "Try again with the same comment, or refresh the record."
                                                .to_owned(),
                                        ));
                                    }
                                    Some(clean) => match &held_facts {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(facts) => {
                                            let held_same = uncertain && matches!(&held_intent, Some(held) if held.body == clean);
                                            if held_same {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                match new_intent_nonce().and_then(|nonce| {
                                                    comment_key(
                                                        &submit_id,
                                                        facts.version,
                                                        &clean,
                                                        &nonce,
                                                    )
                                                }) {
                                                    Some(key) => {
                                                        validation.set(None);
                                                        intent.set(Some(CommentRequest {
                                                            kind: submit_kind.clone(),
                                                            id: submit_id.clone(),
                                                            body: clean,
                                                            expected_version: facts.version,
                                                            expected_state: facts.state.clone(),
                                                            key,
                                                        }));
                                                        let mut s = submit;
                                                        s.restart();
                                                    }
                                                    None => validation.set(Some(
                                                        "Secure request key is unavailable. Reload the page, then try again."
                                                            .to_owned(),
                                                    )),
                                                }
                                            }
                                        }
                                    },
                                }
                            },
                            if submitting { "Adding…" } else { "Add comment" }
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                open.set(false);
                                intent.set(None);
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                            },
                            "Cancel"
                        }
                    }
                }
            }
            if let Some(done) = &receipt {
                div { class: "leg-done", role: "status",
                    p { class: "leg-empty-title", "Comment added" }
                    p { class: "leg-muted", "Your internal comment on {kind_name(&record.kind)} {done.id} was recorded (version {done.version}). Reload to review the updated record." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload record"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LinkRequest {
    kind: String,
    id: String,
    target: String,
    relation: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn LinkForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    link_form(port.0, detail, on_saved)
}

fn link_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut target = use_signal(String::new);
    let mut relation = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<LinkRequest>);
    let mut want_facts = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want_facts.read().clone() {
                Some((kind, id)) => p.facts_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => {
                    p.link_exact(
                        &request.kind,
                        &request.id,
                        &request.target,
                        &request.relation,
                        request.expected_version,
                        &request.expected_state,
                        &request.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(request))
            if request.kind == record.kind
                && request.id == record.id
                && done.id == record.id
                && done.target_id == request.target
                && done.relation == request.relation
                && done.state == request.expected_state
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request)) if request.kind == record.kind && request.id == record.id => {
            (None, Some(error.clone()))
        }
        _ => (None, None),
    };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let open_now = open.read().clone();
    let target_now = target.read().clone();
    let relation_now = relation.read().clone();
    let validation_now = validation.read().clone();
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let editable = facts_current.as_ref().is_some_and(|facts| facts.can_edit);
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_facts.set(Some((check_kind.clone(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        target.set(String::new());
        relation.set(String::new());
        want_facts.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let locked = submitting || uncertain;
    rsx! {
        div { class: "leg-transition", aria_label: "Link this record",
            h3 { class: "leg-h3", "Links" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Link this record to another Legal record. Your permission is checked again when it is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_facts.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Link a record…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && !facts_waiting && facts_now.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "This record is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload record"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before linking." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this record"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload record"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this record, but your role cannot link it." }
                }
                if editable {
                    if let Some(error) = &submit_error {
                        div { class: "leg-load-error",
                            p { class: "leg-error", role: "alert", "{error_line(error)}" }
                            div { class: "leg-form-actions",
                                if retryable(error) {
                                    button {
                                        class: "leg-btn leg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| retry_submit.call(()),
                                        "Try again"
                                    }
                                }
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload.call(()),
                                    "Refresh record"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Linked record"
                        input {
                            class: "leg-input",
                            type: "text",
                            value: "{target_now}",
                            disabled: locked,
                            oninput: move |event| target.set(event.value()),
                        }
                    }
                    p { class: "leg-muted", "Enter the ID of another Legal record in this company." }
                    label { class: "leg-form-label",
                        "Relation"
                        select {
                            class: "leg-input",
                            value: "{relation_now}",
                            disabled: locked,
                            onchange: move |event| relation.set(event.value()),
                            option { value: "", "Choose how the records relate" }
                            for name in RELATIONS {
                                option { key: "{name}", value: "{name}", "{name}" }
                            }
                        }
                    }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let picked_target = target.read().clone();
                                let picked_relation = relation.read().clone();
                                match checked_target(&picked_target) {
                                    None => validation.set(Some(
                                        "Choose a record to link.".to_owned(),
                                    )),
                                    Some(clean) if clean == submit_id => validation.set(Some(
                                        "Choose another record.".to_owned(),
                                    )),
                                    Some(_) if !valid_relation(&picked_relation) => {
                                        validation.set(Some(
                                            "Choose how the records relate.".to_owned(),
                                        ))
                                    }
                                    Some(clean)
                                        if uncertain && matches!(&held_intent, Some(held) if held.target != clean || held.relation != picked_relation) =>
                                    {
                                        validation.set(Some(
                                            "Try again with the same details, or refresh the record."
                                                .to_owned(),
                                        ));
                                    }
                                    Some(clean) => match &held_facts {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(facts) => {
                                            let held_same = uncertain && matches!(&held_intent, Some(held) if held.target == clean && held.relation == picked_relation);
                                            if held_same {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                match new_intent_nonce().and_then(|nonce| {
                                                    link_key(
                                                        &submit_id,
                                                        facts.version,
                                                        &clean,
                                                        &picked_relation,
                                                        &nonce,
                                                    )
                                                }) {
                                                    Some(key) => {
                                                        validation.set(None);
                                                        intent.set(Some(LinkRequest {
                                                            kind: submit_kind.clone(),
                                                            id: submit_id.clone(),
                                                            target: clean,
                                                            relation: picked_relation,
                                                            expected_version: facts.version,
                                                            expected_state: facts.state.clone(),
                                                            key,
                                                        }));
                                                        let mut s = submit;
                                                        s.restart();
                                                    }
                                                    None => validation.set(Some(
                                                        "Secure request key is unavailable. Reload the page, then try again."
                                                            .to_owned(),
                                                    )),
                                                }
                                            }
                                        }
                                    },
                                }
                            },
                            if submitting { "Linking…" } else { "Link record" }
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                open.set(false);
                                intent.set(None);
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                            },
                            "Cancel"
                        }
                    }
                }
            }
            if let Some(done) = &receipt {
                div { class: "leg-done", role: "status",
                    p { class: "leg-empty-title", "Record linked" }
                    p { class: "leg-muted", "{kind_name(&record.kind)} {done.id} is now linked to {done.target_id} ({done.relation}) (version {done.version}). Reload to review the updated record." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload record"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DocRequest {
    kind: String,
    id: String,
    name: String,
    body: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn DocForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    doc_form(port.0, detail, on_saved)
}

fn doc_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut name = use_signal(String::new);
    let mut text = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<DocRequest>);
    let mut want_facts = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want_facts.read().clone() {
                Some((kind, id)) => p.facts_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => {
                    p.doc_exact(
                        &request.kind,
                        &request.id,
                        &request.name,
                        &request.body,
                        request.expected_version,
                        &request.expected_state,
                        &request.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(request))
            if request.kind == record.kind
                && request.id == record.id
                && done.id == record.id
                && done.state == request.expected_state
                && !done.document_id.is_empty()
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request)) if request.kind == record.kind && request.id == record.id => {
            (None, Some(error.clone()))
        }
        _ => (None, None),
    };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let open_now = open.read().clone();
    let name_now = name.read().clone();
    let text_now = text.read().clone();
    let validation_now = validation.read().clone();
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let editable = facts_current.as_ref().is_some_and(|facts| facts.can_edit);
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_facts.set(Some((check_kind.clone(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        name.set(String::new());
        text.set(String::new());
        want_facts.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let locked = submitting || uncertain;
    let is_draft = record.state == "draft";
    rsx! {
        div { class: "leg-transition", aria_label: "Add a document version",
            h3 { class: "leg-h3", "Documents" }
            if !is_draft {
                p { class: "leg-muted", role: "status", "New document versions can be added while this record is in draft." }
            }
            if is_draft && receipt.is_none() && !open_now {
                p { class: "leg-muted", "Add a new document version to this draft. Your permission is checked again when it is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_facts.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Add a document…"
                }
            }
            if is_draft && receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && !facts_waiting && facts_now.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "This record is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload record"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before adding a document." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this record"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload record"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this record, but your role cannot add a document." }
                }
                if editable {
                    if let Some(error) = &submit_error {
                        div { class: "leg-load-error",
                            p { class: "leg-error", role: "alert", "{error_line(error)}" }
                            div { class: "leg-form-actions",
                                if retryable(error) {
                                    button {
                                        class: "leg-btn leg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| retry_submit.call(()),
                                        "Try again"
                                    }
                                }
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload.call(()),
                                    "Refresh record"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Document name"
                        input {
                            class: "leg-input",
                            value: "{name_now}",
                            disabled: locked,
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "leg-form-label",
                        "Document text"
                        textarea {
                            class: "leg-input",
                            rows: 6,
                            value: "{text_now}",
                            disabled: locked,
                            oninput: move |event| text.set(event.value()),
                        }
                    }
                    p { class: "leg-muted", "A name of at most 200 characters and document text of at most 200000 characters." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let picked_name = name.read().clone();
                                let picked_text = text.read().clone();
                                match (checked_name(&picked_name), checked_text(&picked_text)) {
                                    (None, _) => validation.set(Some(
                                        "Name the document version, at most 200 characters."
                                            .to_owned(),
                                    )),
                                    (_, None) => validation.set(Some(
                                        "Write document text of at most 200000 characters."
                                            .to_owned(),
                                    )),
                                    (Some(clean_name), Some(clean_text))
                                        if uncertain
                                            && matches!(&held_intent, Some(held) if held.name != clean_name || held.body != clean_text) =>
                                    {
                                        validation.set(Some(
                                            "Try again with the same document, or refresh the record."
                                                .to_owned(),
                                        ));
                                    }
                                    (Some(clean_name), Some(clean_text)) => match &held_facts {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(facts) => {
                                            let held_same = uncertain && matches!(&held_intent, Some(held) if held.name == clean_name && held.body == clean_text);
                                            if held_same {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                match new_intent_nonce().and_then(|nonce| {
                                                    doc_key(
                                                        &submit_id,
                                                        facts.version,
                                                        &clean_name,
                                                        &clean_text,
                                                        &nonce,
                                                    )
                                                }) {
                                                    Some(key) => {
                                                        validation.set(None);
                                                        intent.set(Some(DocRequest {
                                                            kind: submit_kind.clone(),
                                                            id: submit_id.clone(),
                                                            name: clean_name,
                                                            body: clean_text,
                                                            expected_version: facts.version,
                                                            expected_state: facts.state.clone(),
                                                            key,
                                                        }));
                                                        let mut s = submit;
                                                        s.restart();
                                                    }
                                                    None => validation.set(Some(
                                                        "Secure request key is unavailable. Reload the page, then try again."
                                                            .to_owned(),
                                                    )),
                                                }
                                            }
                                        }
                                    },
                                }
                            },
                            if submitting { "Adding…" } else { "Add document" }
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                open.set(false);
                                intent.set(None);
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                            },
                            "Cancel"
                        }
                    }
                }
            }
            if let Some(done) = &receipt {
                div { class: "leg-done", role: "status",
                    p { class: "leg-empty-title", "Document added" }
                    p { class: "leg-muted", "Document {done.document_id} was added to {kind_name(&record.kind)} {done.id} (version {done.version}). Reload to review the updated record." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload record"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HoldRequest {
    kind: String,
    id: String,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn HoldForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    hold_form(port.0, detail, on_saved)
}

fn hold_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<HoldRequest>);
    let mut want_facts = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want_facts.read().clone() {
                Some((kind, id)) => p.facts_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => {
                    p.hold_exact(
                        &request.kind,
                        &request.id,
                        &request.reason,
                        request.expected_version,
                        &request.expected_state,
                        &request.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(request))
            if request.kind == record.kind
                && request.id == record.id
                && done.id == record.id
                && done.state == request.expected_state
                && !done.hold_id.is_empty()
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request)) if request.kind == record.kind && request.id == record.id => {
            (None, Some(error.clone()))
        }
        _ => (None, None),
    };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let open_now = open.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let holdable = facts_current.as_ref().is_some_and(|facts| facts.can_hold);
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_facts.set(Some((check_kind.clone(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        want_facts.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let locked = submitting || uncertain;
    rsx! {
        div { class: "leg-transition", aria_label: "Place a preservation hold",
            h3 { class: "leg-h3", "Preservation hold" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Placing this record on hold preserves it from change. Your permission is checked again when it is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_facts.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Place a hold…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && !facts_waiting && facts_now.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "This record is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload record"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before placing a hold." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this record"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload record"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !holdable {
                    p { class: "leg-muted", role: "status", "You can view this record, but your role cannot place it on hold." }
                }
                if holdable {
                    if let Some(error) = &submit_error {
                        div { class: "leg-load-error",
                            p { class: "leg-error", role: "alert", "{error_line(error)}" }
                            div { class: "leg-form-actions",
                                if retryable(error) {
                                    button {
                                        class: "leg-btn leg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| retry_submit.call(()),
                                        "Try again"
                                    }
                                }
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload.call(()),
                                    "Refresh record"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Hold reason"
                        textarea {
                            class: "leg-input",
                            rows: 3,
                            value: "{reason_now}",
                            disabled: locked,
                            oninput: move |event| reason.set(event.value()),
                        }
                    }
                    p { class: "leg-muted", "A reason of at least 3 characters is recorded with the hold." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let text = reason.read().clone();
                                match checked_reason(&text) {
                                    None => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000)."
                                            .to_owned(),
                                    )),
                                    Some(clean)
                                        if uncertain && matches!(&held_intent, Some(held) if held.reason != clean) =>
                                    {
                                        validation.set(Some(
                                            "Try again with the same reason, or refresh the record."
                                                .to_owned(),
                                        ));
                                    }
                                    Some(clean) => match &held_facts {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(facts) => {
                                            let held_same = uncertain && matches!(&held_intent, Some(held) if held.reason == clean);
                                            if held_same {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                match new_intent_nonce().and_then(|nonce| {
                                                    hold_key(
                                                        &submit_id,
                                                        facts.version,
                                                        &clean,
                                                        &nonce,
                                                    )
                                                }) {
                                                    Some(key) => {
                                                        validation.set(None);
                                                        intent.set(Some(HoldRequest {
                                                            kind: submit_kind.clone(),
                                                            id: submit_id.clone(),
                                                            reason: clean,
                                                            expected_version: facts.version,
                                                            expected_state: facts.state.clone(),
                                                            key,
                                                        }));
                                                        let mut s = submit;
                                                        s.restart();
                                                    }
                                                    None => validation.set(Some(
                                                        "Secure request key is unavailable. Reload the page, then try again."
                                                            .to_owned(),
                                                    )),
                                                }
                                            }
                                        }
                                    },
                                }
                            },
                            if submitting { "Placing…" } else { "Place hold" }
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                open.set(false);
                                intent.set(None);
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                            },
                            "Cancel"
                        }
                    }
                }
            }
            if let Some(done) = &receipt {
                div { class: "leg-done", role: "status",
                    p { class: "leg-empty-title", "Hold placed" }
                    p { class: "leg-muted", "Preservation hold {done.hold_id} was placed on {kind_name(&record.kind)} {done.id} (version {done.version}). Reload to review the updated record." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload record"
                    }
                }
            }
        }
    }
}

fn detail_block(detail: &LegalDetail) -> Element {
    let record = &detail.record;
    rsx! {
        dl { class: "leg-fields",
            div { class: "leg-field", dt { "Title" } dd { "{record.title}" } }
            div { class: "leg-field", dt { "State" } dd { "{record.state}" } }
            div { class: "leg-field", dt { "Priority" } dd { "{record.priority}" } }
            div { class: "leg-field", dt { "Classification" } dd { "{record.classification}" } }
            div { class: "leg-field", dt { "Jurisdiction" } dd { "{record.jurisdiction}" } }
            div { class: "leg-field", dt { "Due" } dd { "{record.due_date}" } }
            div { class: "leg-field", dt { "Owner" } dd { "{record.owner_id}" } }
            div { class: "leg-field", dt { "Documents" } dd { "{detail.doc_count}" } }
            div { class: "leg-field", dt { "Events" } dd { "{detail.event_count}" } }
            div { class: "leg-field", dt { "Comments" } dd { "{detail.comment_count}" } }
            div { class: "leg-field", dt { "Description" } dd { "{record.description}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn LegalHome(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let mut board = use_signal(String::new);
    let first = port.clone();
    let requests = use_resource(move || {
        let p = first.clone();
        async move { p.list_requests(1).await }
    });
    let second = port.clone();
    let contracts = use_resource(move || {
        let p = second.clone();
        async move { p.list_contracts(1).await }
    });
    let third = port.clone();
    let matters = use_resource(move || {
        let p = third.clone();
        async move { p.list_kind("matter", 1).await }
    });
    let got_requests = requests.read();
    let (req_value, req_caption) = tile(view((*got_requests).as_ref()), |page: &RecordPage| {
        (page.items.len(), page.has_more)
    });
    let got_contracts = contracts.read();
    let (con_value, con_caption) = tile(view((*got_contracts).as_ref()), |page: &RecordPage| {
        (page.items.len(), page.has_more)
    });
    let got_matters = matters.read();
    let (mat_value, mat_caption) = tile(view((*got_matters).as_ref()), |page: &RecordPage| {
        (page.items.len(), page.has_more)
    });
    let board_now = board.read().clone();
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Legal home", &holding_slug)}
            section { class: "leg-tiles", aria_label: "Legal summary",
                button { class: "leg-tile", type: "button",
                    onclick: move |_| board.set("request".to_owned()),
                    span { class: "leg-tile-label", "Requests" }
                    span { class: "leg-tile-value", "{req_value}" }
                    span { class: "leg-tile-caption", "{req_caption}" }
                }
                button { class: "leg-tile", type: "button",
                    onclick: move |_| board.set("contract".to_owned()),
                    span { class: "leg-tile-label", "Contracts" }
                    span { class: "leg-tile-value", "{con_value}" }
                    span { class: "leg-tile-caption", "{con_caption}" }
                }
                button { class: "leg-tile", type: "button",
                    onclick: move |_| board.set("matter".to_owned()),
                    span { class: "leg-tile-label", "Matters" }
                    span { class: "leg-tile-value", "{mat_value}" }
                    span { class: "leg-tile-caption", "{mat_caption}" }
                }
            }
            div { class: "leg-tools", role: "group", aria_label: "Legal records by kind",
                for kind in KINDS {
                    button {
                        key: "{kind}",
                        class: "leg-toggle",
                        aria_pressed: if board_now == kind { "true" } else { "false" },
                        onclick: move |_| board.set(kind.to_owned()),
                        "{kind_title(kind)}"
                    }
                }
            }
            match board_kind(&board_now) {
                Some(kind) => rsx! {
                    div { class: "leg-tools",
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| board.set(String::new()),
                            "Back to Legal home"
                        }
                    }
                    { record_list(port.clone(), holding_slug.clone(), kind) }
                },
                None => rsx! {
                    { DeadlineList(port.clone(), holding_slug.clone()) }
                    { MatterList(port.clone(), holding_slug.clone()) }
                },
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "leg-empty",
            p { class: "leg-empty-title", "{title}" }
            p { class: "leg-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn record_detail(
    port: Arc<dyn LegalPort>,
    holding_slug: String,
    kind: &'static str,
    id: String,
) -> Element {
    let name = kind_name(kind);
    let missing = format!("{name} not found");
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_kind(kind, &want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head(name, &holding_slug)}
            section { class: "leg-card", aria_label: "{name} record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {detail_block(detail)}
                        TransitionForm {
                            port: FormPort(port.clone()),
                            detail: detail.clone(),
                            on_saved: refresh_record,
                        }
                        AssignForm {
                            port: FormPort(port.clone()),
                            detail: detail.clone(),
                            on_saved: refresh_record,
                        }
                        CommentForm {
                            port: FormPort(port.clone()),
                            detail: detail.clone(),
                            on_saved: refresh_record,
                        }
                        LinkForm {
                            port: FormPort(port.clone()),
                            detail: detail.clone(),
                            on_saved: refresh_record,
                        }
                        DocForm {
                            port: FormPort(port.clone()),
                            detail: detail.clone(),
                            on_saved: refresh_record,
                        }
                        HoldForm {
                            port: FormPort(port.clone()),
                            detail: detail.clone(),
                            on_saved: refresh_record,
                        }
                    },
                    View::Ready(None) => not_found(&missing),
                }
            }
        }
    }
}

fn record_list(
    port: Arc<dyn LegalPort>,
    holding_slug: String,
    kind: &'static str,
) -> Element {
    let title = kind_title(kind);
    let name = kind_name(kind);
    let lower = title.to_lowercase();
    let missing = format!("{name} not found");
    let first = port.clone();
    let mut page_no = use_signal(|| 1i64);
    let mut contract_filter = use_signal(String::new);
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let page = page_no.read().clone();
            let filter = contract_filter.read().clone();
            match filter_state(&filter) {
                Some(state) => p.list_filtered(kind, page, state).await,
                None => Err(LegalError::Invalid(
                    "choose a current contract filter".to_owned(),
                )),
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_kind(kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let mut due_only = use_signal(|| false);
    let mut soonest = use_signal(|| false);
    let due_now = due_only.read().clone();
    let soon_now = soonest.read().clone();
    let is_contract = kind == "contract";
    let contract_now = contract_filter.read().clone();
    let got = list.read();
    let (rows, list_error, total, shown, more, unfiltered) = match view((*got).as_ref()) {
        View::Ready(page) => (
            due_rows(page, due_now, soon_now),
            None,
            page.total,
            page.page,
            page.has_more,
            page.items.len(),
        ),
        View::Fail(error) => (
            Vec::new(),
            Some(error.clone()),
            0,
            page_no.read().clone(),
            false,
            0,
        ),
        View::Wait => (Vec::new(), None, 0, page_no.read().clone(), false, 0),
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
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let ready = !waiting && list_error.is_none();
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "leg-card", aria_label: "Legal {title}",
                h2 { class: "leg-h2", "{title}" }
                if is_contract && !waiting {
                    div { class: "leg-tools", role: "group", aria_label: "Contract renewal and expiry filters",
                        for (value, label) in CONTRACT_FILTERS {
                            button {
                                key: "{value}",
                                class: "leg-toggle",
                                aria_pressed: if contract_now == value { "true" } else { "false" },
                                onclick: move |_| {
                                    if contract_filter.read().clone() != value {
                                        contract_filter.set(value.to_owned());
                                        page_no.set(1);
                                        picked.set(None);
                                    }
                                },
                                "{label}"
                            }
                        }
                        span { class: "leg-muted leg-tools-hint", "Totals and pages follow this filter" }
                    }
                }
                if ready {
                    div { class: "leg-tools", role: "group", aria_label: "Deadline tools",
                        button {
                            class: "leg-toggle",
                            aria_pressed: if due_now { "true" } else { "false" },
                            onclick: move |_| {
                                let now = due_only.read().clone();
                                due_only.set(!now);
                            },
                            "With deadline only"
                        }
                        button {
                            class: "leg-toggle",
                            aria_pressed: if soon_now { "true" } else { "false" },
                            onclick: move |_| {
                                let now = soonest.read().clone();
                                soonest.set(!now);
                            },
                            "Due soonest first"
                        }
                        span { class: "leg-muted leg-tools-hint", "Applies to this page" }
                    }
                }
                if waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if ready && unfiltered == 0 && contract_now.is_empty() {
                    div { class: "leg-empty",
                        p { class: "leg-empty-title", "No {lower} yet" }
                        p { class: "leg-muted", "New {lower} will appear here as soon as they arrive." }
                    }
                }
                if ready && unfiltered == 0 && !contract_now.is_empty() {
                    div { class: "leg-empty",
                        p { class: "leg-empty-title", "No {contract_now} contracts" }
                        p { class: "leg-muted", "When a contract reaches this state, it will appear here. Choose All contracts to see every contract." }
                    }
                }
                if ready && unfiltered > 0 && rows.is_empty() {
                    div { class: "leg-empty",
                        p { class: "leg-empty-title", "No deadlines on this page" }
                        p { class: "leg-muted", "No record on this page has a due date. Turn off the deadline tools to see every record." }
                    }
                }
                div { class: "leg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "leg-row leg-row-active" } else { "leg-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "leg-row-title", "{row.title}" }
                                span { class: "leg-row-sub", "{row.sub}" }
                            }
                            span { class: "leg-row-amount", "{row.amount}" }
                        }
                    }
                }
                if ready {
                    div { class: "leg-pager",
                        button {
                            class: "leg-btn leg-btn-ghost",
                            disabled: shown <= 1,
                            onclick: move |_| {
                                let now = page_no.read().clone();
                                page_no.set((now - 1).max(1));
                                picked.set(None);
                            },
                            "Previous"
                        }
                        span { class: "leg-muted", "Page {shown} · {total} total" }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            disabled: !more,
                            onclick: move |_| {
                                let now = page_no.read().clone();
                                page_no.set(now + 1);
                                picked.set(None);
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "leg-card", aria_label: "{name} record",
                    h2 { class: "leg-h2", "{name} {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {detail_block(detail)}
                            TransitionForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            AssignForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            CommentForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            LinkForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            DocForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            HoldForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                        },
                        View::Ready(None) => not_found(&missing),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DeadlineList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let mut matter_page = use_signal(|| 1i64);
    let mut contract_page = use_signal(|| 1i64);
    let mut request_page = use_signal(|| 1i64);
    let first = port.clone();
    let matters = use_resource(move || {
        let p = first.clone();
        async move {
            let page = matter_page.read().clone();
            p.list_kind("matter", page).await
        }
    });
    let second = port.clone();
    let contracts = use_resource(move || {
        let p = second.clone();
        async move {
            let page = contract_page.read().clone();
            p.list_kind("contract", page).await
        }
    });
    let third = port.clone();
    let requests = use_resource(move || {
        let p = third.clone();
        async move {
            let page = request_page.read().clone();
            p.list_kind("request", page).await
        }
    });
    let mut picked = use_signal(|| None::<(String, String)>);
    let fourth = port.clone();
    let record = use_resource(move || {
        let p = fourth.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some((kind, id)) => p.get_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let matter_want = matter_page.read().clone();
    let contract_want = contract_page.read().clone();
    let request_want = request_page.read().clone();
    let got_matters = matters.read();
    let got_contracts = contracts.read();
    let got_requests = requests.read();
    let waiting = (*got_matters).is_none()
        || (*got_contracts).is_none()
        || (*got_requests).is_none();
    let mut matter_shown: Option<RecordPage> = None;
    let mut contract_shown: Option<RecordPage> = None;
    let mut request_shown: Option<RecordPage> = None;
    let mut board_error: Option<LegalError> = None;
    match view((*got_matters).as_ref()) {
        View::Ready(page) if deadline_page_ok(page, "matter", matter_want) => {
            matter_shown = Some(page.clone());
        }
        View::Ready(_) => {
            if board_error.is_none() {
                board_error = Some(LegalError::Unavailable(
                    "A Legal list returned a different page than requested. Try again.".into(),
                ));
            }
        }
        View::Fail(error) => {
            if board_error.is_none() {
                board_error = Some(error.clone());
            }
        }
        View::Wait => {}
    }
    match view((*got_contracts).as_ref()) {
        View::Ready(page) if deadline_page_ok(page, "contract", contract_want) => {
            contract_shown = Some(page.clone());
        }
        View::Ready(_) => {
            if board_error.is_none() {
                board_error = Some(LegalError::Unavailable(
                    "A Legal list returned a different page than requested. Try again.".into(),
                ));
            }
        }
        View::Fail(error) => {
            if board_error.is_none() {
                board_error = Some(error.clone());
            }
        }
        View::Wait => {}
    }
    match view((*got_requests).as_ref()) {
        View::Ready(page) if deadline_page_ok(page, "request", request_want) => {
            request_shown = Some(page.clone());
        }
        View::Ready(_) => {
            if board_error.is_none() {
                board_error = Some(LegalError::Unavailable(
                    "A Legal list returned a different page than requested. Try again.".into(),
                ));
            }
        }
        View::Fail(error) => {
            if board_error.is_none() {
                board_error = Some(error.clone());
            }
        }
        View::Wait => {}
    }
    let pages: Vec<RecordPage> = [
        matter_shown.clone(),
        contract_shown.clone(),
        request_shown.clone(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let rows = if waiting || board_error.is_some() {
        Vec::new()
    } else {
        deadline_rows(&pages)
    };
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_board = Callback::new(move |_: ()| {
        let mut m = matters;
        m.restart();
        let mut c = contracts;
        c.restart();
        let mut r = requests;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut m = matters;
        m.restart();
        let mut c = contracts;
        c.restart();
        let mut r = requests;
        r.restart();
        let mut d = record;
        d.restart();
    });
    let board_ready = !waiting && board_error.is_none();
    let matter_more = matter_shown
        .as_ref()
        .is_some_and(|page| page.has_more);
    let contract_more = contract_shown
        .as_ref()
        .is_some_and(|page| page.has_more);
    let request_more = request_shown
        .as_ref()
        .is_some_and(|page| page.has_more);
    let matter_prev = Callback::new(move |_: ()| {
        let now = matter_page.read().clone();
        matter_page.set((now - 1).max(1));
        picked.set(None);
    });
    let matter_next = Callback::new(move |_: ()| {
        if matter_more {
            let now = matter_page.read().clone();
            matter_page.set(now.saturating_add(1).min(100_000));
            picked.set(None);
        }
    });
    let contract_prev = Callback::new(move |_: ()| {
        let now = contract_page.read().clone();
        contract_page.set((now - 1).max(1));
        picked.set(None);
    });
    let contract_next = Callback::new(move |_: ()| {
        if contract_more {
            let now = contract_page.read().clone();
            contract_page.set(now.saturating_add(1).min(100_000));
            picked.set(None);
        }
    });
    let request_prev = Callback::new(move |_: ()| {
        let now = request_page.read().clone();
        request_page.set((now - 1).max(1));
        picked.set(None);
    });
    let request_next = Callback::new(move |_: ()| {
        if request_more {
            let now = request_page.read().clone();
            request_page.set(now.saturating_add(1).min(100_000));
            picked.set(None);
        }
    });
    let (detail_name, detail_id, detail_missing) = match &want {
        Some((kind, id)) => (
            kind_name(kind).to_owned(),
            id.clone(),
            format!("{} not found", kind_name(kind)),
        ),
        None => (String::new(), String::new(), String::new()),
    };
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Deadlines", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal deadlines",
                h2 { class: "leg-h2", "Deadlines" }
                p { class: "leg-muted", "Soonest due dates across matters, contracts and requests. Page each list separately below; the board shows a new page only when every list has loaded the page you asked for." }
                if waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if let Some(error) = &board_error {
                    {fail_block(error, retry_board)}
                }
                if !waiting && board_error.is_none() && rows.is_empty() {
                    div { class: "leg-empty",
                        p { class: "leg-empty-title", "No deadlines yet" }
                        p { class: "leg-muted", "Records with a due date will appear here soonest first." }
                    }
                }
                div { class: "leg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.kind}-{row.id}",
                            class: if picked_is(&want, &row.kind, &row.id) { "leg-row leg-row-active" } else { "leg-row" },
                            aria_pressed: if picked_is(&want, &row.kind, &row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some((row.kind.clone(), row.id.clone()))),
                            span {
                                span { class: "leg-row-title", "{row.title}" }
                                span { class: "leg-row-sub", "{kind_name(&row.kind)} · {row.state} · {row.priority}" }
                            }
                            span { class: "leg-row-amount", "{row.due_date}" }
                        }
                    }
                }
                if board_ready {
                    if let Some(page) = &matter_shown {
                        {board_pager("Matters", page, matter_prev, matter_next)}
                    }
                    if let Some(page) = &contract_shown {
                        {board_pager("Contracts", page, contract_prev, contract_next)}
                    }
                    if let Some(page) = &request_shown {
                        {board_pager("Requests", page, request_prev, request_next)}
                    }
                }
            }
            if want.is_some() {
                section { class: "leg-card", aria_label: "{detail_name} record",
                    h2 { class: "leg-h2", "{detail_name} {detail_id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {detail_block(detail)}
                            TransitionForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            AssignForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            CommentForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            LinkForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            DocForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                            HoldForm {
                                port: FormPort(port.clone()),
                                detail: detail.clone(),
                                on_saved: refresh_all,
                            }
                        },
                        View::Ready(None) => not_found(&detail_missing),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequestList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    record_list(port, holding_slug, "request")
}

#[allow(non_snake_case)]
pub fn MatterList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    record_list(port, holding_slug, "matter")
}

#[allow(non_snake_case)]
pub fn ContractList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    record_list(port, holding_slug, "contract")
}

#[allow(non_snake_case)]
pub fn RequestRecord(port: Arc<dyn LegalPort>, holding_slug: String, id: String) -> Element {
    record_detail(port, holding_slug, "request", id)
}

#[allow(non_snake_case)]
pub fn MatterRecord(port: Arc<dyn LegalPort>, holding_slug: String, id: String) -> Element {
    record_detail(port, holding_slug, "matter", id)
}

#[allow(non_snake_case)]
pub fn ContractRecord(port: Arc<dyn LegalPort>, holding_slug: String, id: String) -> Element {
    record_detail(port, holding_slug, "contract", id)
}

#[allow(non_snake_case)]
pub fn KindList(port: Arc<dyn LegalPort>, holding_slug: String, kind: &'static str) -> Element {
    record_list(port, holding_slug, kind)
}

#[allow(non_snake_case)]
pub fn KindRecord(
    port: Arc<dyn LegalPort>,
    holding_slug: String,
    kind: &'static str,
    id: String,
) -> Element {
    record_detail(port, holding_slug, kind, id)
}
