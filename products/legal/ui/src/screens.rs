use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;

use erpx_client::new_intent_nonce;

use crate::port::{
    CONTRACT_FILTERS, CreateField, CreateValue, FeatureRow, FeatureSpec, KINDS, KnowledgeImport, LawApplicability, LawCheck, LawChunk,
    LawImpact, LawReceipt, LawRevision, LawRevisionImport, LawSource, LegalCitation, TextReview,
    checked_feature_data, checked_feature_title, feature_categories, feature_create_key,
    feature_editable_state, feature_field_choices, feature_next_states, feature_spec,
    feature_transition_key, feature_update_key, privacy_decision_error,
    LegalCreate, LegalDetail, LegalError, LegalKnowledgeSource, LegalPort, LegalRecord,
    RecordActivity, RELATIONS, RecordPage, ReleaseEvidence, ReleaseGate, ReleaseStatus,
    ReportAccess, ReportCost, ReportInvitation, ReportJob, ReportRegister, ReportUpcoming,
    ReportWorkflowRow, RetentionPolicy, RetentionState, RuntimeHealth, THAILAND_PACK_VERSION,
    THAILAND_REVIEW_PACK, THAILAND_TEMPLATES, assign_key, assignable_state, checked_basis,
    checked_comment, checked_create_item, checked_hold_id, checked_access, checked_ack_note,
    checked_document, checked_email, checked_knowledge_import, checked_knowledge_query, checked_law_import, checked_name,
    checked_official_url, checked_owner, checked_reason, checked_release_evidence,
    checked_source_title, checked_retention_id, checked_revision_title,
    checked_release_reason, checked_rule_id, checked_share_expiry, checked_source, checked_target,
    checked_text, comment_key, create_fields, create_key, destruction_actionable, doc_key,
    filter_state, hold_ack_key, hold_key, hold_release_key, hold_request_key,
    law_applicability_approve_key, law_applicability_propose_key, law_revision_approve_key,
    law_revision_import_key, law_revision_retire_key, law_source_key, link_key, member_key,
    checked_template_values, convert_key, next_states, release_review_key, release_revoke_key,
    release_submit_key, retention_assign_key, retention_assignable, retention_decide_key,
    knowledge_import_key, retention_request_key, revision_key, revisionable_kind, share_key, template_apply_key, text_review_approve_key,
    share_revoke_key, thailand_commit_key, transition_key, valid_citation_date, valid_relation,
};

use serde_json::Value;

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
        LegalError::Conflict(message) => {
            let guidance = "This record changed since you loaded it. Refresh the record, review the current version, then try again.";
            if message.is_empty() || message == "http 409" {
                guidance.to_owned()
            } else {
                format!("{guidance} ({message})")
            }
        }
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

pub fn template_choices(pages: &[RecordPage]) -> Vec<LegalRecord> {
    let mut choices: Vec<LegalRecord> = Vec::new();
    for record in pages.iter().flat_map(|page| page.items.iter()) {
        if record.kind == "template"
            && matches!(record.state.as_str(), "approved" | "active")
            && !choices.iter().any(|seen| seen.id == record.id)
        {
            choices.push(record.clone());
        }
    }
    choices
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct CreateRequest {
    create: LegalCreate,
    key: String,
}

#[component]
fn CreateForm(port: FormPort, kind: &'static str, on_saved: Callback<String>) -> Element {
    create_form(port.0, kind, on_saved)
}

fn create_form(port: Arc<dyn LegalPort>, kind: &'static str, on_saved: Callback<String>) -> Element {
    let specs = create_fields(kind);
    let name = kind_name(kind);
    let mut open = use_signal(|| true);
    let mut title = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut classification = use_signal(|| "confidential".to_owned());
    let mut priority = use_signal(|| "normal".to_owned());
    let mut due = use_signal(String::new);
    let mut owner = use_signal(String::new);
    let mut jurisdiction = use_signal(|| "Thailand".to_owned());
    let mut country = use_signal(|| "TH".to_owned());
    let mut language = use_signal(|| "th".to_owned());
    let mut currency = use_signal(|| "THB".to_owned());
    let mut timezone = use_signal(|| "Asia/Bangkok".to_owned());
    let field_count = specs.len();
    let mut values = use_signal(move || vec![String::new(); field_count]);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<CreateRequest>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p
                    .create_exact(&request.create, &request.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(request))
            if done.id == request.key && done.version == 1 =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent_now.is_some() && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let locked = submitting || uncertain;
    let open_now = open.read().clone();
    let held = intent_now.clone();
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reset = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
    });
    let view_id = receipt.as_ref().map(|done| done.id.clone());
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let classification_now = classification.read().clone();
    let priority_now = priority.read().clone();
    let due_now = due.read().clone();
    let owner_now = owner.read().clone();
    let jurisdiction_now = jurisdiction.read().clone();
    let country_now = country.read().clone();
    let language_now = language.read().clone();
    let currency_now = currency.read().clone();
    let timezone_now = timezone.read().clone();
    let values_now = values.read().clone();
    let validation_now = validation.read().clone();
    let specs_now = specs.clone();
    let create_label = if submitting {
        "Creating…".to_owned()
    } else if uncertain {
        "Try again".to_owned()
    } else {
        format!("Create {name}")
    };
    rsx! { div { class: "leg-transition", aria_label: "Create {name}",
        h3 { class: "leg-h3", "New {name}" }
        if receipt.is_none() && !open_now {
            p { class: "leg-muted", "Creating a record records it for your Company. Your role must include Legal create permission, and the server checks it again when the record is created." }
            button {
                class: "leg-btn leg-btn-ghost",
                type: "button",
                onclick: move |_| open.set(true),
                "New {name}…"
            }
        }
        if receipt.is_none() && open_now {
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
                            onclick: move |_| reset.call(()),
                            "Start over"
                        }
                    }
                }
            }
            label { class: "leg-form-label",
                "Title"
                input {
                    class: "leg-input",
                    value: "{title_now}",
                    disabled: locked,
                    oninput: move |event| title.set(event.value()),
                }
            }
            label { class: "leg-form-label",
                "Owner user ID"
                input {
                    class: "leg-input",
                    value: "{owner_now}",
                    disabled: locked,
                    oninput: move |event| owner.set(event.value()),
                }
            }
            label { class: "leg-form-label",
                "Description"
                textarea {
                    class: "leg-input",
                    rows: 3,
                    value: "{description_now}",
                    disabled: locked,
                    oninput: move |event| description.set(event.value()),
                }
            }
            label { class: "leg-form-label",
                "Classification"
                select {
                    class: "leg-input",
                    value: "{classification_now}",
                    disabled: locked,
                    onchange: move |event| classification.set(event.value()),
                    option { value: "internal", "Internal" }
                    option { value: "confidential", "Confidential" }
                    option { value: "restricted", "Restricted" }
                }
            }
            label { class: "leg-form-label",
                "Priority"
                select {
                    class: "leg-input",
                    value: "{priority_now}",
                    disabled: locked,
                    onchange: move |event| priority.set(event.value()),
                    option { value: "normal", "Normal" }
                    option { value: "high", "High" }
                    option { value: "urgent", "Urgent" }
                }
            }
            label { class: "leg-form-label",
                "Due date"
                input {
                    class: "leg-input",
                    type: "date",
                    value: "{due_now}",
                    disabled: locked,
                    oninput: move |event| due.set(event.value()),
                }
            }
            label { class: "leg-form-label",
                "Jurisdiction"
                input {
                    class: "leg-input",
                    value: "{jurisdiction_now}",
                    disabled: locked,
                    oninput: move |event| jurisdiction.set(event.value()),
                }
            }
            div { class: "leg-form-actions",
                label { class: "leg-form-label",
                    "Country"
                    input {
                        class: "leg-input",
                        value: "{country_now}",
                        disabled: locked,
                        oninput: move |event| country.set(event.value()),
                    }
                }
                label { class: "leg-form-label",
                    "Language"
                    input {
                        class: "leg-input",
                        value: "{language_now}",
                        disabled: locked,
                        oninput: move |event| language.set(event.value()),
                    }
                }
                label { class: "leg-form-label",
                    "Currency"
                    input {
                        class: "leg-input",
                        value: "{currency_now}",
                        disabled: locked,
                        oninput: move |event| currency.set(event.value()),
                    }
                }
                label { class: "leg-form-label",
                    "Timezone"
                    input {
                        class: "leg-input",
                        value: "{timezone_now}",
                        disabled: locked,
                        oninput: move |event| timezone.set(event.value()),
                    }
                }
            }
            for (index, spec) in specs_now.iter().enumerate() {
                label { key: "{spec.key}", class: "leg-form-label",
                    "{spec.label} "
                    if spec.required { "*" }
                    input {
                        class: "leg-input",
                        type: if spec.date { "date" } else { "text" },
                        value: "{at(&values_now, index)}",
                        disabled: locked,
                        oninput: move |event| {
                            let mut next = values.read().clone();
                            set_at(&mut next, index, event.value());
                            values.set(next);
                        },
                    }
                }
            }
            p { class: "leg-muted", "Fields marked * are required. A requester can create only a request owned by themselves, without Legal advice; the server checks this again." }
            if let Some(message) = &validation_now {
                p { class: "leg-error", role: "alert", "{message}" }
            }
            div { class: "leg-form-actions",
                button {
                    class: "leg-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        if uncertain && held.is_some() {
                            validation.set(None);
                            let mut s = submit;
                            s.restart();
                            return;
                        }
                        let raw_values = values.read().clone();
                        let mut data = Vec::new();
                        let mut bad_number = false;
                        for (index, spec) in specs_now.iter().enumerate() {
                            let text = at(&raw_values, index);
                            if text.trim().is_empty() {
                                continue;
                            }
                            if spec.number {
                                match text.trim().parse::<i64>() {
                                    Ok(number) => data.push(CreateField {
                                        key: spec.key.to_owned(),
                                        value: CreateValue::Number(number),
                                    }),
                                    Err(_) => bad_number = true,
                                }
                            } else {
                                data.push(CreateField {
                                    key: spec.key.to_owned(),
                                    value: CreateValue::Text(text),
                                });
                            }
                        }
                        if bad_number {
                            validation.set(Some(
                                "Use a whole number of at least 0 for amount fields."
                                    .to_owned(),
                            ));
                            return;
                        }
                        let due_text = due.read().clone();
                        let create = LegalCreate {
                            kind: kind.to_owned(),
                            title: title.read().clone(),
                            description: description.read().clone(),
                            classification: classification.read().clone(),
                            country: country.read().clone(),
                            jurisdiction: jurisdiction.read().clone(),
                            language: language.read().clone(),
                            currency: currency.read().clone(),
                            timezone: timezone.read().clone(),
                            priority: priority.read().clone(),
                            due_date: if due_text.trim().is_empty() {
                                None
                            } else {
                                Some(due_text)
                            },
                            owner_id: owner.read().clone(),
                            data,
                        };
                        match checked_create_item(&create) {
                            None => validation.set(Some(
                                "Complete the required fields with valid values, then try again."
                                    .to_owned(),
                            )),
                            Some(item) => match new_intent_nonce()
                                .and_then(|nonce| create_key(&item, &nonce))
                            {
                                Some(key) => {
                                    validation.set(None);
                                    intent.set(Some(CreateRequest { create, key }));
                                    let mut s = submit;
                                    s.restart();
                                }
                                None => validation.set(Some(
                                    "Secure request key is unavailable. Reload the page, then try again."
                                        .to_owned(),
                                )),
                            },
                        }
                    },
                    "{create_label}"
                }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        open.set(false);
                        reset.call(());
                    },
                    "Cancel"
                }
            }
        }
        if let Some(done) = &receipt {
            div { class: "leg-done", role: "status",
                p { class: "leg-empty-title", "{name} created" }
                p { class: "leg-muted", "{name} {done.id} (version {done.version})." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        if let Some(id) = &view_id {
                            on_saved.call(id.clone());
                        }
                    },
                    "View {name}"
                }
            }
        }
    } }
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
                                            let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_edit);
                                            if held_same && held_fresh {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else if held_same {
                                                validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                ));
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
struct RevisionRequest {
    kind: String,
    id: String,
    title: String,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn RevisionForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    revision_form(port.0, detail, on_saved)
}

fn revision_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut title = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<RevisionRequest>);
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
                    .revision_exact(
                        &request.kind,
                        &request.id,
                        &request.title,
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
    let eligible = revisionable_kind(&record.kind);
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
                && done.version == 1
                && done.id == format!("{}:create", request.key) =>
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
    let title_now = title.read().clone();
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
        title.set(String::new());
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
        if eligible {
            div { class: "leg-transition", aria_label: "Create revision draft",
                h3 { class: "leg-h3", "Revision draft" }
                if receipt.is_none() && !open_now {
                    p { class: "leg-muted", "Creating a revision drafts a copy of this record with your title and reason, linked as amends. Your permission is checked again when it is recorded." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            want_facts.set(Some((open_kind.clone(), open_id.clone())));
                            open.set(true);
                            let mut f = facts;
                            f.restart();
                        },
                        "Create revision draft…"
                    }
                }
                if receipt.is_none() && open_now {
                    if let Some(error) = &facts_error {
                        {fail_block(error, retry_facts)}
                    }
                    if facts_error.is_none() && facts_waiting {
                        p { class: "leg-muted", "Loading…" }
                    }
                    if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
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
                            p { class: "leg-muted", role: "status", "Check the current state of this record before trying again." }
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
                        p { class: "leg-muted", role: "status", "You can view this record, but your role cannot create a revision from it." }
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
                            "New draft title"
                            input {
                                class: "leg-input",
                                value: "{title_now}",
                                disabled: locked,
                                oninput: move |event| title.set(event.value()),
                            }
                        }
                        label { class: "leg-form-label",
                            "Reason and changes requested"
                            textarea {
                                class: "leg-input",
                                rows: 3,
                                value: "{reason_now}",
                                disabled: locked,
                                oninput: move |event| reason.set(event.value()),
                            }
                        }
                        p { class: "leg-muted", "The new draft copies this record. A reason of at least 3 characters is recorded as its description." }
                        if let Some(message) = &validation_now {
                            p { class: "leg-error", role: "alert", "{message}" }
                        }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn",
                                type: "button",
                                disabled: locked,
                                onclick: move |_| {
                                    let raw_title = title.read().clone();
                                    let text = reason.read().clone();
                                    match (checked_revision_title(&raw_title), checked_reason(&text)) {
                                        (None, _) => validation.set(Some(
                                            "Name the revision with at least 3 characters (at most 240)."
                                                .to_owned(),
                                        )),
                                        (_, None) => validation.set(Some(
                                            "Record a reason of at least 3 characters (at most 4000)."
                                                .to_owned(),
                                        )),
                                        (Some(clean_title), Some(clean)) if uncertain && matches!(&held_intent, Some(held) if held.title != clean_title || held.reason != clean) => {
                                            validation.set(Some(
                                                "Try again with the same details, or refresh the record."
                                                    .to_owned(),
                                            ));
                                        }
                                        (Some(clean_title), Some(clean)) => match &held_facts {
                                            None => validation.set(Some(
                                                "Check this record before trying again.".to_owned(),
                                            )),
                                            Some(facts) => {
                                                let held_same = uncertain && matches!(&held_intent, Some(held) if held.title == clean_title && held.reason == clean);
                                                let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_edit);
                                                if held_same && held_fresh {
                                                    validation.set(None);
                                                    let mut s = submit;
                                                    s.restart();
                                                } else if held_same {
                                                    validation.set(Some(
                                                        "Check this record before trying again.".to_owned(),
                                                    ));
                                                } else {
                                                    match new_intent_nonce().and_then(|nonce| {
                                                        revision_key(
                                                            &submit_id,
                                                            facts.version,
                                                            &clean_title,
                                                            &clean,
                                                            &nonce,
                                                        )
                                                    }) {
                                                        Some(key) => {
                                                            validation.set(None);
                                                            intent.set(Some(RevisionRequest {
                                                                kind: submit_kind.clone(),
                                                                id: submit_id.clone(),
                                                                title: clean_title,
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
                                if submitting { "Creating…" } else { "Create revision draft" }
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
                        p { class: "leg-empty-title", "Revision draft created" }
                        p { class: "leg-muted", "{kind_name(&record.kind)} {done.id} is a new draft copied from this record. Reload to review the updated record." }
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ConvertRequest {
    kind: String,
    id: String,
    create: LegalCreate,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn ConvertForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    convert_form(port.0, detail, on_saved)
}

fn convert_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let record = detail.record.clone();
    let seed_title = record.title.clone();
    let seed_description = record.description.clone();
    let seed_classification = record.classification.clone();
    let seed_priority = record.priority.clone();
    let seed_due = record.due_date.clone();
    let seed_owner = record.owner_id.clone();
    let seed_jurisdiction = record.jurisdiction.clone();
    let mut open = use_signal(|| false);
    let mut target = use_signal(|| "matter".to_owned());
    let mut title = use_signal(move || seed_title);
    let mut description = use_signal(move || seed_description);
    let mut classification = use_signal(move || seed_classification);
    let mut priority = use_signal(move || seed_priority);
    let mut due = use_signal(move || seed_due);
    let mut owner = use_signal(move || seed_owner);
    let mut jurisdiction = use_signal(move || seed_jurisdiction);
    let mut country = use_signal(|| "TH".to_owned());
    let mut language = use_signal(|| "th".to_owned());
    let mut currency = use_signal(|| "THB".to_owned());
    let mut timezone = use_signal(|| "Asia/Bangkok".to_owned());
    let initial_fields = create_fields("matter").len();
    let mut values = use_signal(move || vec![String::new(); initial_fields]);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<ConvertRequest>);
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
                    .convert_exact(
                        &request.kind,
                        &request.id,
                        &request.create,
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
    let eligible = record.kind == "request";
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
                && done.version == 1
                && !done.id.is_empty() =>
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
    let specs_now = create_fields(&target_now);
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let classification_now = classification.read().clone();
    let priority_now = priority.read().clone();
    let due_now = due.read().clone();
    let owner_now = owner.read().clone();
    let jurisdiction_now = jurisdiction.read().clone();
    let country_now = country.read().clone();
    let language_now = language.read().clone();
    let currency_now = currency.read().clone();
    let timezone_now = timezone.read().clone();
    let values_now = values.read().clone();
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
        if eligible {
            div { class: "leg-transition", aria_label: "Convert request",
                h3 { class: "leg-h3", "Convert request" }
                if receipt.is_none() && !open_now {
                    p { class: "leg-muted", "Converting creates a contract or matter from the details below and links this request to it as derived. Your permission is checked again when it is recorded." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            want_facts.set(Some((open_kind.clone(), open_id.clone())));
                            open.set(true);
                            let mut f = facts;
                            f.restart();
                        },
                        "Convert to contract or matter…"
                    }
                }
                if receipt.is_none() && open_now {
                    if let Some(error) = &facts_error {
                        {fail_block(error, retry_facts)}
                    }
                    if facts_error.is_none() && facts_waiting {
                        p { class: "leg-muted", "Loading…" }
                    }
                    if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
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
                            p { class: "leg-muted", role: "status", "Check the current state of this record before trying again." }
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
                        p { class: "leg-muted", role: "status", "You can view this request, but your role cannot convert it into a contract or matter." }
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
                            "Convert into"
                            select {
                                class: "leg-input",
                                value: "{target_now}",
                                disabled: locked,
                                onchange: move |event| {
                                    let next = event.value();
                                    target.set(next.clone());
                                    values.set(vec![String::new(); create_fields(&next).len()]);
                                },
                                option { value: "matter", "Matter" }
                                option { value: "contract", "Contract" }
                            }
                        }
                        label { class: "leg-form-label",
                            "Title"
                            input {
                                class: "leg-input",
                                value: "{title_now}",
                                disabled: locked,
                                oninput: move |event| title.set(event.value()),
                            }
                        }
                        label { class: "leg-form-label",
                            "Owner user ID"
                            input {
                                class: "leg-input",
                                value: "{owner_now}",
                                disabled: locked,
                                oninput: move |event| owner.set(event.value()),
                            }
                        }
                        label { class: "leg-form-label",
                            "Description"
                            textarea {
                                class: "leg-input",
                                rows: 3,
                                value: "{description_now}",
                                disabled: locked,
                                oninput: move |event| description.set(event.value()),
                            }
                        }
                        label { class: "leg-form-label",
                            "Classification"
                            select {
                                class: "leg-input",
                                value: "{classification_now}",
                                disabled: locked,
                                onchange: move |event| classification.set(event.value()),
                                option { value: "internal", "Internal" }
                                option { value: "confidential", "Confidential" }
                                option { value: "restricted", "Restricted" }
                            }
                        }
                        label { class: "leg-form-label",
                            "Priority"
                            select {
                                class: "leg-input",
                                value: "{priority_now}",
                                disabled: locked,
                                onchange: move |event| priority.set(event.value()),
                                option { value: "normal", "Normal" }
                                option { value: "high", "High" }
                                option { value: "urgent", "Urgent" }
                            }
                        }
                        label { class: "leg-form-label",
                            "Due date"
                            input {
                                class: "leg-input",
                                type: "date",
                                value: "{due_now}",
                                disabled: locked,
                                oninput: move |event| due.set(event.value()),
                            }
                        }
                        label { class: "leg-form-label",
                            "Jurisdiction"
                            input {
                                class: "leg-input",
                                value: "{jurisdiction_now}",
                                disabled: locked,
                                oninput: move |event| jurisdiction.set(event.value()),
                            }
                        }
                        div { class: "leg-form-actions",
                            label { class: "leg-form-label",
                                "Country"
                                input {
                                    class: "leg-input",
                                    value: "{country_now}",
                                    disabled: locked,
                                    oninput: move |event| country.set(event.value()),
                                }
                            }
                            label { class: "leg-form-label",
                                "Language"
                                input {
                                    class: "leg-input",
                                    value: "{language_now}",
                                    disabled: locked,
                                    oninput: move |event| language.set(event.value()),
                                }
                            }
                            label { class: "leg-form-label",
                                "Currency"
                                input {
                                    class: "leg-input",
                                    value: "{currency_now}",
                                    disabled: locked,
                                    oninput: move |event| currency.set(event.value()),
                                }
                            }
                            label { class: "leg-form-label",
                                "Timezone"
                                input {
                                    class: "leg-input",
                                    value: "{timezone_now}",
                                    disabled: locked,
                                    oninput: move |event| timezone.set(event.value()),
                                }
                            }
                        }
                        for (index, spec) in specs_now.iter().enumerate() {
                            label { key: "{spec.key}", class: "leg-form-label",
                                "{spec.label} "
                                if spec.required { "*" }
                                input {
                                    class: "leg-input",
                                    type: if spec.date { "date" } else { "text" },
                                    value: "{at(&values_now, index)}",
                                    disabled: locked,
                                    oninput: move |event| {
                                        let mut next = values.read().clone();
                                        set_at(&mut next, index, event.value());
                                        values.set(next);
                                    },
                                }
                            }
                        }
                        p { class: "leg-muted", "Fields marked * are required for the new record. The server checks your permission again when the conversion is recorded." }
                        if let Some(message) = &validation_now {
                            p { class: "leg-error", role: "alert", "{message}" }
                        }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn",
                                type: "button",
                                disabled: locked,
                                onclick: move |_| {
                                    let raw_values = values.read().clone();
                                    let mut data = Vec::new();
                                    let mut bad_number = false;
                                    for (index, spec) in specs_now.iter().enumerate() {
                                        let text = at(&raw_values, index);
                                        if text.trim().is_empty() {
                                            continue;
                                        }
                                        if spec.number {
                                            match text.trim().parse::<i64>() {
                                                Ok(number) => data.push(CreateField {
                                                    key: spec.key.to_owned(),
                                                    value: CreateValue::Number(number),
                                                }),
                                                Err(_) => bad_number = true,
                                            }
                                        } else {
                                            data.push(CreateField {
                                                key: spec.key.to_owned(),
                                                value: CreateValue::Text(text),
                                            });
                                        }
                                    }
                                    if bad_number {
                                        validation.set(Some(
                                            "Use a whole number of at least 0 for amount fields."
                                                .to_owned(),
                                        ));
                                        return;
                                    }
                                    let due_text = due.read().clone();
                                    let create = LegalCreate {
                                        kind: target.read().clone(),
                                        title: title.read().clone(),
                                        description: description.read().clone(),
                                        classification: classification.read().clone(),
                                        country: country.read().clone(),
                                        jurisdiction: jurisdiction.read().clone(),
                                        language: language.read().clone(),
                                        currency: currency.read().clone(),
                                        timezone: timezone.read().clone(),
                                        priority: priority.read().clone(),
                                        due_date: if due_text.trim().is_empty() {
                                            None
                                        } else {
                                            Some(due_text)
                                        },
                                        owner_id: owner.read().clone(),
                                        data,
                                    };
                                    let Some(item) = checked_create_item(&create) else {
                                        validation.set(Some(
                                            "Complete the required fields with valid values, then try again."
                                                .to_owned(),
                                        ));
                                        return;
                                    };
                                    if uncertain && matches!(&held_intent, Some(held) if held.create != create) {
                                        validation.set(Some(
                                            "Try again with the same details, or refresh the record."
                                                .to_owned(),
                                        ));
                                        return;
                                    }
                                    match &held_facts {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(facts) => {
                                            let held_same = uncertain && matches!(&held_intent, Some(held) if held.create == create);
                                            let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_edit);
                                            if held_same && held_fresh {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else if held_same {
                                                validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                ));
                                            } else {
                                                match new_intent_nonce().and_then(|nonce| {
                                                    convert_key(&submit_id, facts.version, &item, &nonce)
                                                }) {
                                                    Some(key) => {
                                                        validation.set(None);
                                                        intent.set(Some(ConvertRequest {
                                                            kind: submit_kind.clone(),
                                                            id: submit_id.clone(),
                                                            create,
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
                                    }
                                },
                                if submitting { "Converting…" } else { "Convert request" }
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
                        p { class: "leg-empty-title", "Request converted" }
                        p { class: "leg-muted", "New {kind_name(&target_now)} {done.id} (version {done.version}) was created and linked as derived from this request. Reload to review the updated record." }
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TemplateApplyRequest {
    kind: String,
    id: String,
    template_id: String,
    values: BTreeMap<String, String>,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn TemplateForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    template_form(port.0, detail, on_saved)
}

fn template_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<TemplateApplyRequest>);
    let mut want_facts = use_signal(|| None::<(String, String)>);
    let mut want_templates = use_signal(|| false);
    let mut want_template = use_signal(|| None::<String>);
    let mut values = use_signal(BTreeMap::<String, String>::new);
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
    let list_port = port.clone();
    let templates = use_resource(move || {
        let p = list_port.clone();
        async move {
            if !want_templates.read().clone() {
                return Ok(None);
            }
            let approved = p.list_filtered("template", 1, "approved").await?;
            let active = p.list_filtered("template", 1, "active").await?;
            Ok(Some((approved, active)))
        }
    });
    let detail_port = port.clone();
    let template = use_resource(move || {
        let p = detail_port.clone();
        async move {
            match want_template.read().clone() {
                Some(id) => p.template_detail(&id).await,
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
                    .template_apply_exact(
                        &request.kind,
                        &request.id,
                        &request.template_id,
                        &request.values,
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
    let eligible = record.state == "draft";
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
                && done.version == request.expected_version + 1
                && done.state == "draft"
                && !done.document_id.is_empty() =>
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
    let locked = submitting || uncertain;
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let editable = facts_current
        .as_ref()
        .is_some_and(|facts| facts.can_edit);
    let template_now = match view(template.read().as_ref()) {
        View::Ready(Some(found)) => Some(found.clone()),
        _ => None,
    }
    .filter(|found| {
        want_template
            .read()
            .as_ref()
            .is_some_and(|want| want == &found.record.id)
    });

    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let retry_templates = Callback::new(move |_: ()| {
        let mut t = templates;
        t.restart();
    });
    let retry_template = Callback::new(move |_: ()| {
        let mut t = template;
        t.restart();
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
        want_facts.set(None);
        want_templates.set(false);
        want_template.set(None);
        values.set(BTreeMap::new());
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
    let held_template = template_now.clone();
    let held_values = values.read().clone();
    let validation_now = validation.read().clone();
    let open_now = open.read().clone();
    let templates_now = match view(templates.read().as_ref()) {
        View::Ready(Some((approved, active))) => {
            Some(template_choices(&[approved.clone(), active.clone()]))
        }
        _ => None,
    };
    let templates_error = match view(templates.read().as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let template_error = match view(template.read().as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    rsx! {
        if eligible {
            div { class: "leg-transition", aria_label: "Prepare from approved template",
                h3 { class: "leg-h3", "Prepare from approved template" }
                if receipt.is_none() && !open_now {
                    p { class: "leg-muted", "Applying an approved template fills the variables you supply, adds the rendered text as a new document version of this draft, and links the template as derived. Your permission is checked again when it is recorded." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            want_facts.set(Some((open_kind.clone(), open_id.clone())));
                            open.set(true);
                            let mut f = facts;
                            f.restart();
                        },
                        "Prepare from approved template…"
                    }
                }
                if receipt.is_none() && open_now {
                    if let Some(error) = &facts_error {
                        {fail_block(error, retry_facts)}
                    }
                    if facts_error.is_none() && facts_waiting {
                        p { class: "leg-muted", "Loading…" }
                    }
                    if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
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
                            p { class: "leg-muted", role: "status", "Check the current state of this record before trying again." }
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
                        p { class: "leg-muted", role: "status", "You can view this record, but your role cannot apply a template to it." }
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
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                disabled: locked,
                                onclick: move |_| {
                                    want_templates.set(true);
                                    let mut t = templates;
                                    t.restart();
                                },
                                "Find approved templates"
                            }
                        }
                        if let Some(error) = &templates_error {
                            {fail_block(error, retry_templates)}
                        }
                        if want_templates.read().clone() && templates_error.is_none() && templates_now.is_none() {
                            p { class: "leg-muted", "Loading…" }
                        }
                        if let Some(choices) = &templates_now {
                            if choices.is_empty() {
                                p { class: "leg-muted", "No approved templates are available." }
                            }
                            for choice in choices {
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    disabled: locked,
                                    onclick: {
                                        let choice_id = choice.id.clone();
                                        move |_| {
                                            validation.set(None);
                                            values.set(BTreeMap::new());
                                            want_template.set(Some(choice_id.clone()));
                                            let mut t = template;
                                            t.restart();
                                        }
                                    },
                                    "{choice.title}"
                                }
                            }
                        }
                        if let Some(error) = &template_error {
                            {fail_block(error, retry_template)}
                        }
                        if want_template.read().clone().is_some() && template_error.is_none() && template_now.is_none() {
                            p { class: "leg-muted", "Loading…" }
                        }
                        if let Some(found) = &template_now {
                            h4 { class: "leg-h3", "{found.record.title} · v{found.version}" }
                            if found.variables.is_empty() {
                                p { class: "leg-muted", "This template has no variables." }
                            }
                            for name in &found.variables {
                                label { class: "leg-form-label", "{name}",
                                    input {
                                        class: "leg-input",
                                        value: "{held_values.get(name).cloned().unwrap_or_default()}",
                                        disabled: locked,
                                        oninput: {
                                            let field_name = name.clone();
                                            move |event| {
                                                values.write().insert(field_name.clone(), event.value());
                                            }
                                        },
                                    }
                                }
                            }
                            pre { class: "leg-muted", "{found.body}" }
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
                                    let raw_values = values.read().clone();
                                    match &held_template {
                                        None => validation.set(Some(
                                            "Choose an approved template.".to_owned(),
                                        )),
                                        Some(found)
                                            if found
                                                .variables
                                                .iter()
                                                .any(|name| !raw_values.contains_key(name)) =>
                                        {
                                            validation.set(Some(
                                                "Fill in every template variable.".to_owned(),
                                            ));
                                        }
                                        Some(found) => match checked_template_values(&raw_values) {
                                            None => validation.set(Some(
                                                "Supply template values of at most 10000 characters."
                                                    .to_owned(),
                                            )),
                                            Some(clean_values)
                                                if uncertain
                                                    && matches!(&held_intent, Some(held) if held.template_id != found.record.id || held.values != clean_values) =>
                                            {
                                                validation.set(Some(
                                                    "Try again with the same details, or refresh the record."
                                                        .to_owned(),
                                                ));
                                            }
                                            Some(clean_values) => match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_same = uncertain
                                                        && matches!(&held_intent, Some(held) if held.template_id == found.record.id && held.values == clean_values);
                                                    let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_edit);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this record before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            template_apply_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &found.record.id,
                                                                &clean_values,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(TemplateApplyRequest {
                                                                    kind: submit_kind.clone(),
                                                                    id: submit_id.clone(),
                                                                    template_id: found.record.id.clone(),
                                                                    values: clean_values,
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
                                if submitting { "Applying…" } else { "Create document version" }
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
                        p { class: "leg-empty-title", "Document version created" }
                        p { class: "leg-muted", "Document {done.document_id} was added to this {kind_name(&record.kind)} from the approved template. Reload to review the updated record." }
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
                                                let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_edit);
                                                if held_same && held_fresh {
                                                    validation.set(None);
                                                    let mut s = submit;
                                                    s.restart();
                                                } else if held_same {
                                                    validation.set(Some(
                                                        "Check this record before trying again.".to_owned(),
                                                    ));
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
                                            let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_edit);
                                            if held_same && held_fresh {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else if held_same {
                                                validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                ));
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
                                            let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_edit);
                                            if held_same && held_fresh {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else if held_same {
                                                validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                ));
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
                                            let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_edit && facts.state == "draft");
                                            if held_same && held_fresh {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else if held_same {
                                                validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                ));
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
                                            let held_fresh = matches!(&held_intent, Some(held) if held.expected_version == facts.version && held.expected_state == facts.state && facts.can_hold);
                                            if held_same && held_fresh {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else if held_same {
                                                validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                ));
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct HoldActionRequest {
    kind: String,
    id: String,
    hold_id: String,
    release: bool,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn HoldReleaseForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    hold_release_form(port.0, detail, on_saved)
}

fn hold_release_form(
    port: Arc<dyn LegalPort>,
    detail: LegalDetail,
    on_saved: Callback<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut hold_id = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<HoldActionRequest>);
    let mut want_activity = use_signal(|| None::<(String, String)>);
    let activity_port = port.clone();
    let activity = use_resource(move || {
        let p = activity_port.clone();
        async move {
            match want_activity.read().clone() {
                Some((kind, id)) => p.activity_kind(&kind, &id).await,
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
                    let done = if request.release {
                        p.hold_release_exact(
                            &request.kind,
                            &request.id,
                            &request.hold_id,
                            &request.reason,
                            request.expected_version,
                            &request.expected_state,
                            &request.key,
                        )
                        .await
                    } else {
                        p.hold_request_exact(
                            &request.kind,
                            &request.id,
                            &request.hold_id,
                            &request.reason,
                            request.expected_version,
                            &request.expected_state,
                            &request.key,
                        )
                        .await
                    };
                    done.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let got_activity = activity.read();
    let (activity_now, activity_error, activity_waiting) = match view((*got_activity).as_ref()) {
        View::Ready(Some(act)) => (Some(act.clone()), None, false),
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
                && done.hold_id == request.hold_id
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request))
            if request.kind == record.kind && request.id == record.id =>
        {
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
    let hold_now = hold_id.read().clone();
    let activity_current = match &activity_now {
        Some(act) if act.id == record.id && act.state == record.state => Some(act.clone()),
        _ => None,
    };
    let actionable: Vec<(String, bool)> = activity_current
        .as_ref()
        .map(|act| {
            act.holds
                .iter()
                .filter_map(|hold| {
                    if hold.state == "active" && act.can_hold {
                        Some((hold.id.clone(), false))
                    } else if hold.state == "release_requested" && act.can_release_hold {
                        Some((hold.id.clone(), true))
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let holdable = !actionable.is_empty();
    let awaiting = activity_current.as_ref().is_some_and(|act| {
        act.holds.iter().any(|hold| hold.state == "release_requested")
    });
    let active = activity_current
        .as_ref()
        .is_some_and(|act| act.holds.iter().any(|hold| hold.state == "active"));
    let chosen = if actionable.iter().any(|(seen, _)| seen == &hold_now) {
        hold_now.clone()
    } else {
        actionable.first().map(|(seen, _)| seen.clone()).unwrap_or_default()
    };
    let chosen_release = actionable
        .iter()
        .find(|(seen, _)| seen == &chosen)
        .map(|(_, release)| *release)
        .unwrap_or(false);
    let receipt = receipt.map(|done| (done, intent_now.as_ref().map(|r| r.release).unwrap_or(false)));
    let retry_activity = Callback::new(move |_: ()| {
        let mut a = activity;
        a.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_activity.set(Some((check_kind.clone(), check_id.clone())));
        let mut a = activity;
        a.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        hold_id.set(String::new());
        want_activity.set(None);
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
    let held_activity = activity_current.clone();
    let held_actionable = actionable.clone();
    let locked = submitting || uncertain;
    let submit_label = if submitting {
        if chosen_release { "Releasing…" } else { "Requesting…" }
    } else if chosen_release {
        "Release hold"
    } else {
        "Request release"
    };
    rsx! {
        div { class: "leg-transition", aria_label: "Release a preservation hold",
            h3 { class: "leg-h3", "Hold release" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Releasing a hold lets work continue on this record. Requesting release is checked against your Legal hold permission, and releasing is checked against the hold-release permission and independent review. The server checks both again when the change is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_activity.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut a = activity;
                        a.restart();
                    },
                    "Request hold release…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &activity_error {
                    {fail_block(error, retry_activity)}
                }
                if activity_error.is_none() && activity_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if activity_error.is_none() && !activity_waiting && activity_now.is_none() {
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
                if activity_error.is_none() && activity_now.is_some() && activity_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before changing its holds." }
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
                if activity_current.is_some() && !holdable {
                    if awaiting {
                        p { class: "leg-muted", role: "status", "This hold is awaiting release. An independent reviewer with the hold-release permission must release it." }
                    }
                    if !awaiting && active {
                        p { class: "leg-muted", role: "status", "Your role cannot request release of this hold." }
                    }
                    if !awaiting && !active {
                        p { class: "leg-muted", role: "status", "No hold on this record can be released right now." }
                    }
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
                        "Legal hold"
                        select {
                            class: "leg-input",
                            value: "{chosen}",
                            disabled: locked,
                            onchange: move |event| hold_id.set(event.value()),
                            for (seen, release) in actionable.clone() {
                                option { key: "{seen}", value: "{seen}",
                                    if release { "Release · {seen}" }
                                    if !release { "Request release · {seen}" }
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Release reason"
                        textarea {
                            class: "leg-input",
                            rows: 3,
                            value: "{reason_now}",
                            disabled: locked,
                            oninput: move |event| reason.set(event.value()),
                        }
                    }
                    if chosen_release {
                        p { class: "leg-muted", "An independent reviewer other than the hold creator and release requester must release this hold. A reason of at least 3 characters is recorded." }
                    }
                    if !chosen_release {
                        p { class: "leg-muted", "Requesting release records why this hold should be lifted. A reason of at least 3 characters is recorded." }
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
                                let text = reason.read().clone();
                                let picked = hold_id.read().clone();
                                match checked_reason(&text) {
                                    None => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000)."
                                            .to_owned(),
                                    )),
                                    Some(clean) => match &held_activity {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(act) => {
                                            let entry = held_actionable
                                                .iter()
                                                .find(|(seen, _)| seen == &picked)
                                                .or_else(|| held_actionable.first());
                                            match entry {
                                                None => validation.set(Some(
                                                    "Choose a current Legal hold.".to_owned(),
                                                )),
                                                Some((entry_id, release)) => {
                                                    let release = *release;
                                                    let entry_id = entry_id.clone();
                                                    if checked_hold_id(&entry_id).is_none() {
                                                        validation.set(Some(
                                                            "Choose a current Legal hold."
                                                                .to_owned(),
                                                        ));
                                                    } else if uncertain
                                                        && matches!(&held_intent, Some(held) if held.hold_id != entry_id || held.release != release || held.reason != clean)
                                                    {
                                                        validation.set(Some(
                                                            "Try again with the same hold and reason, or refresh the record."
                                                                .to_owned(),
                                                        ));
                                                    } else if uncertain
                                                        && matches!(&held_intent, Some(held) if held.hold_id == entry_id && held.release == release && held.reason == clean)
                                                        && !(matches!(&held_intent, Some(held) if held.expected_version == act.version && held.expected_state == act.state)
                                                            && act.holds.iter().any(|hold| hold.id == entry_id && hold.state == if release { "release_requested" } else { "active" })
                                                            && if release { act.can_release_hold } else { act.can_hold })
                                                    {
                                                        validation.set(Some(
                                                            "Check this record before trying again.".to_owned(),
                                                        ));
                                                    } else if uncertain
                                                        && matches!(&held_intent, Some(held) if held.hold_id == entry_id && held.release == release && held.reason == clean)
                                                    {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else {
                                                        let key = if release {
                                                            new_intent_nonce().and_then(|nonce| {
                                                                hold_release_key(
                                                                    &submit_id,
                                                                    act.version,
                                                                    &entry_id,
                                                                    &clean,
                                                                    &nonce,
                                                                )
                                                            })
                                                        } else {
                                                            new_intent_nonce().and_then(|nonce| {
                                                                hold_request_key(
                                                                    &submit_id,
                                                                    act.version,
                                                                    &entry_id,
                                                                    &clean,
                                                                    &nonce,
                                                                )
                                                            })
                                                        };
                                                        match key {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(HoldActionRequest {
                                                                    kind: submit_kind.clone(),
                                                                    id: submit_id.clone(),
                                                                    hold_id: entry_id,
                                                                    release,
                                                                    reason: clean,
                                                                    expected_version: act.version,
                                                                    expected_state: act.state.clone(),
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
                                            }
                                        }
                                    },
                                }
                            },
                            "{submit_label}"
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
            if let Some((done, was_release)) = &receipt {
                div { class: "leg-done", role: "status",
                    if *was_release {
                        p { class: "leg-empty-title", "Hold released" }
                    }
                    if !*was_release {
                        p { class: "leg-empty-title", "Hold release requested" }
                    }
                    p { class: "leg-muted", "Hold {done.hold_id} on {kind_name(&record.kind)} {done.id} (version {done.version}). Reload to review the updated record." }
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
struct MemberRequest {
    kind: String,
    id: String,
    user_id: String,
    access: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn MemberForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    member_form(port.0, detail, on_saved)
}

fn member_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut person = use_signal(String::new);
    let mut access = use_signal(|| "read".to_owned());
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<MemberRequest>);
    let mut want_activity = use_signal(|| None::<(String, String)>);
    let activity_port = port.clone();
    let activity = use_resource(move || {
        let p = activity_port.clone();
        async move {
            match want_activity.read().clone() {
                Some((kind, id)) => p.activity_kind(&kind, &id).await,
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
                    .member_exact(
                        &request.kind,
                        &request.id,
                        &request.user_id,
                        &request.access,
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
    let got_activity = activity.read();
    let (activity_now, activity_error, activity_waiting) = match view((*got_activity).as_ref()) {
        View::Ready(Some(act)) => (Some(act.clone()), None, false),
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
                && done.user_id == request.user_id
                && done.access == request.access
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request))
            if request.kind == record.kind && request.id == record.id =>
        {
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
    let person_now = person.read().clone();
    let access_now = access.read().clone();
    let validation_now = validation.read().clone();
    let activity_current = match &activity_now {
        Some(act) if act.id == record.id && act.state == record.state => Some(act.clone()),
        _ => None,
    };
    let shareable = activity_current.as_ref().is_some_and(|act| act.can_share);
    let retry_activity = Callback::new(move |_: ()| {
        let mut a = activity;
        a.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_activity.set(Some((check_kind.clone(), check_id.clone())));
        let mut a = activity;
        a.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        person.set(String::new());
        access.set("read".to_owned());
        want_activity.set(None);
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
    let held_activity = activity_current.clone();
    let locked = submitting || uncertain;
    let submit_label = if submitting {
        "Saving…"
    } else {
        "Save access"
    };
    rsx! {
        div { class: "leg-transition", aria_label: "Change access to this record",
            h3 { class: "leg-h3", "Record access" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "People with access can see this record in your Company. Changing access is checked against your Legal share permission, and the server checks it again when the change is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_activity.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut a = activity;
                        a.restart();
                    },
                    "Change access…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &activity_error {
                    {fail_block(error, retry_activity)}
                }
                if activity_error.is_none() && activity_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if activity_error.is_none() && !activity_waiting && activity_now.is_none() {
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
                if activity_error.is_none() && activity_now.is_some() && activity_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before changing its access." }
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
                if activity_current.is_some() && !shareable {
                    p { class: "leg-muted", role: "status", "Your role cannot change who can access this record." }
                }
                if shareable {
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
                        "Person user ID"
                        input {
                            class: "leg-input",
                            value: "{person_now}",
                            disabled: locked,
                            oninput: move |event| person.set(event.value()),
                        }
                    }
                    label { class: "leg-form-label",
                        "Access"
                        select {
                            class: "leg-input",
                            value: "{access_now}",
                            disabled: locked,
                            onchange: move |event| access.set(event.value()),
                            option { value: "read", "Read" }
                            option { value: "edit", "Edit" }
                            option { value: "remove", "Remove" }
                        }
                    }
                    p { class: "leg-muted", "Removing the record owner or creator is refused. Reassign ownership first." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let picked_person = person.read().clone();
                                let picked_access = access.read().clone();
                                match checked_owner(&picked_person) {
                                    None => validation.set(Some(
                                        "Choose an active person with access to this record."
                                            .to_owned(),
                                    )),
                                    Some(clean_person) => match checked_access(&picked_access) {
                                        None => validation.set(Some(
                                            "Choose read, edit or remove.".to_owned(),
                                        )),
                                        Some(clean_access) => match &held_activity {
                                            None => validation.set(Some(
                                                "Check this record before trying again.".to_owned(),
                                            )),
                                            Some(act) => {
                                                if uncertain
                                                    && matches!(&held_intent, Some(held) if held.user_id != clean_person || held.access != clean_access)
                                                {
                                                    validation.set(Some(
                                                        "Try again with the same person and access, or refresh the record."
                                                            .to_owned(),
                                                    ));
                                                } else if uncertain
                                                    && matches!(&held_intent, Some(held) if held.user_id == clean_person && held.access == clean_access)
                                                    && !(matches!(&held_intent, Some(held) if held.expected_version == act.version && held.expected_state == act.state) && act.can_share)
                                                {
                                                    validation.set(Some(
                                                        "Check this record before trying again.".to_owned(),
                                                    ));
                                                } else if uncertain
                                                    && matches!(&held_intent, Some(held) if held.user_id == clean_person && held.access == clean_access)
                                                {
                                                    validation.set(None);
                                                    let mut s = submit;
                                                    s.restart();
                                                } else {
                                                    let key = new_intent_nonce().and_then(|nonce| {
                                                        member_key(
                                                            &submit_id,
                                                            act.version,
                                                            &clean_person,
                                                            &clean_access,
                                                            &nonce,
                                                        )
                                                    });
                                                    match key {
                                                        Some(key) => {
                                                            validation.set(None);
                                                            intent.set(Some(MemberRequest {
                                                                kind: submit_kind.clone(),
                                                                id: submit_id.clone(),
                                                                user_id: clean_person,
                                                                access: clean_access,
                                                                expected_version: act.version,
                                                                expected_state: act.state.clone(),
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
                            "{submit_label}"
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
                    p { class: "leg-empty-title", "Access updated" }
                    p { class: "leg-muted", "{done.user_id}: {done.access} on {kind_name(&record.kind)} {done.id} (version {done.version}). Reload to review the updated record." }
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
enum ShareAction {
    Share {
        document_id: String,
        email: String,
        expires_at: i64,
    },
    Revoke {
        share_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ShareRequest {
    kind: String,
    id: String,
    action: ShareAction,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn ShareForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    share_form(port.0, detail, on_saved)
}

fn share_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut document_id = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut expiry = use_signal(String::new);
    let mut revoke_pick = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<ShareRequest>);
    let mut want_activity = use_signal(|| None::<(String, String)>);
    let activity_port = port.clone();
    let activity = use_resource(move || {
        let p = activity_port.clone();
        async move {
            match want_activity.read().clone() {
                Some((kind, id)) => p.activity_kind(&kind, &id).await,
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
                    let done = match &request.action {
                        ShareAction::Share {
                            document_id,
                            email,
                            expires_at,
                        } => {
                            p.share_exact(
                                &request.kind,
                                &request.id,
                                document_id,
                                email,
                                *expires_at,
                                request.expected_version,
                                &request.expected_state,
                                &request.key,
                            )
                            .await
                        }
                        ShareAction::Revoke { share_id } => {
                            p.share_revoke_exact(
                                &request.kind,
                                &request.id,
                                share_id,
                                request.expected_version,
                                &request.expected_state,
                                &request.key,
                            )
                            .await
                        }
                    };
                    done.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let got_activity = activity.read();
    let (activity_now, activity_error, activity_waiting) = match view((*got_activity).as_ref()) {
        View::Ready(Some(act)) => (Some(act.clone()), None, false),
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
            (Some((done.clone(), request.action.clone())), None)
        }
        (Some(Err(error)), Some(request))
            if request.kind == record.kind && request.id == record.id =>
        {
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
    let document_now = document_id.read().clone();
    let email_now = email.read().clone();
    let expiry_now = expiry.read().clone();
    let validation_now = validation.read().clone();
    let activity_current = match &activity_now {
        Some(act) if act.id == record.id && act.state == record.state => Some(act.clone()),
        _ => None,
    };
    let shareable = activity_current.as_ref().is_some_and(|act| act.can_share);
    let documents: Vec<(String, String)> = activity_current
        .as_ref()
        .map(|act| {
            act.documents
                .iter()
                .map(|document| {
                    (
                        document.id.clone(),
                        format!("{} v{}", document.name, document.version),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let has_documents = !documents.is_empty();
    let chosen_document = if documents.iter().any(|(seen, _)| seen == &document_now) {
        document_now.clone()
    } else {
        documents.first().map(|(seen, _)| seen.clone()).unwrap_or_default()
    };
    let active_shares: Vec<(String, String, String)> = activity_current
        .as_ref()
        .map(|act| {
            act.shares
                .iter()
                .filter(|share| share.revoked_at.is_none())
                .map(|share| {
                    (
                        share.id.clone(),
                        share.email.clone(),
                        share.document_id.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let retry_activity = Callback::new(move |_: ()| {
        let mut a = activity;
        a.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_activity.set(Some((check_kind.clone(), check_id.clone())));
        let mut a = activity;
        a.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        document_id.set(String::new());
        email.set(String::new());
        expiry.set(String::new());
        revoke_pick.set(String::new());
        want_activity.set(None);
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
    let held_activity = activity_current.clone();
    let held_documents = documents.clone();
    let revoke_now = revoke_pick.read().clone();
    let chosen_revoke = if active_shares.iter().any(|(seen, _, _)| seen == &revoke_now) {
        revoke_now.clone()
    } else {
        active_shares
            .first()
            .map(|(seen, _, _)| seen.clone())
            .unwrap_or_default()
    };
    let revoke_activity = held_activity.clone();
    let revoke_intent = held_intent.clone();
    let revoke_kind = submit_kind.clone();
    let revoke_id = submit_id.clone();
    let locked = submitting || uncertain;
    let submit_label = if submitting { "Sharing…" } else { "Share externally" };
    rsx! {
        div { class: "leg-transition", aria_label: "Share this record externally",
            h3 { class: "leg-h3", "External sharing" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Share one document version with a verified external email for a bounded time. Sharing is checked against your Legal share permission, and the server checks it again when the share is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_activity.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut a = activity;
                        a.restart();
                    },
                    "Share externally…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &activity_error {
                    {fail_block(error, retry_activity)}
                }
                if activity_error.is_none() && activity_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if activity_error.is_none() && !activity_waiting && activity_now.is_none() {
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
                if activity_error.is_none() && activity_now.is_some() && activity_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before sharing it externally." }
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
                if activity_current.is_some() && !shareable {
                    p { class: "leg-muted", role: "status", "Your role cannot share this record externally." }
                }
                if shareable && activity_current.is_some() && !has_documents {
                    p { class: "leg-muted", role: "status", "Add a document version before sharing this record externally." }
                }
                if shareable {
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
                    if has_documents {
                        label { class: "leg-form-label",
                            "Document version"
                            select {
                                class: "leg-input",
                                value: "{chosen_document}",
                                disabled: locked,
                                onchange: move |event| document_id.set(event.value()),
                                for (seen, label) in documents.clone() {
                                    option { key: "{seen}", value: "{seen}", "{label}" }
                                }
                            }
                        }
                        label { class: "leg-form-label",
                            "Verified email"
                            input {
                                class: "leg-input",
                                type: "email",
                                value: "{email_now}",
                                disabled: locked,
                                oninput: move |event| email.set(event.value()),
                            }
                        }
                        label { class: "leg-form-label",
                            "Access expires on"
                            input {
                                class: "leg-input",
                                type: "date",
                                value: "{expiry_now}",
                                disabled: locked,
                                oninput: move |event| expiry.set(event.value()),
                            }
                        }
                        p { class: "leg-muted", "Choose a future expiry date. External access ends at the start of that day." }
                        if let Some(message) = &validation_now {
                            p { class: "leg-error", role: "alert", "{message}" }
                        }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn",
                                type: "button",
                                disabled: locked,
                                onclick: move |_| {
                                    let raw_document = document_id.read().clone();
                                    let picked_document =
                                        if held_documents.iter().any(|(seen, _)| seen == &raw_document) {
                                            raw_document
                                        } else {
                                            held_documents
                                                .first()
                                                .map(|(seen, _)| seen.clone())
                                                .unwrap_or_default()
                                        };
                                    let picked_email = email.read().clone();
                                    let picked_expiry = expiry.read().clone();
                                    match checked_document(&picked_document) {
                                        None => validation.set(Some(
                                            "Select a document from this record.".to_owned(),
                                        )),
                                        Some(clean_document) => match checked_email(&picked_email) {
                                            None => validation.set(Some(
                                                "Enter the verified account email.".to_owned(),
                                            )),
                                            Some(clean_email) => match checked_share_expiry(&picked_expiry) {
                                                None => validation.set(Some(
                                                    "Choose a future expiry date in YYYY-MM-DD form."
                                                        .to_owned(),
                                                )),
                                                Some(clean_expiry) => match &held_activity {
                                                    None => validation.set(Some(
                                                        "Check this record before trying again."
                                                            .to_owned(),
                                                    )),
                                                    Some(act) => {
                                                        let action = ShareAction::Share {
                                                            document_id: clean_document,
                                                            email: clean_email,
                                                            expires_at: clean_expiry,
                                                        };
                                                        if uncertain
                                                            && matches!(&held_intent, Some(held) if held.action != action)
                                                        {
                                                            validation.set(Some(
                                                                "Try again with the same share, or refresh the record."
                                                                    .to_owned(),
                                                            ));
                                                        } else if uncertain
                                                            && matches!(&held_intent, Some(held) if held.action == action)
                                                            && !(matches!(&held_intent, Some(held) if held.expected_version == act.version && held.expected_state == act.state)
                                                                && act.can_share
                                                                && matches!(&action, ShareAction::Share { document_id, .. } if act.documents.iter().any(|seen| &seen.id == document_id)))
                                                        {
                                                            validation.set(Some(
                                                                "Check this record before trying again.".to_owned(),
                                                            ));
                                                        } else if uncertain
                                                            && matches!(&held_intent, Some(held) if held.action == action)
                                                        {
                                                            validation.set(None);
                                                            let mut s = submit;
                                                            s.restart();
                                                        } else {
                                                            let key = new_intent_nonce().and_then(|nonce| {
                                                                match &action {
                                                                    ShareAction::Share {
                                                                        document_id,
                                                                        email,
                                                                        expires_at,
                                                                    } => share_key(
                                                                        &submit_id,
                                                                        act.version,
                                                                        document_id,
                                                                        email,
                                                                        *expires_at,
                                                                        &nonce,
                                                                    ),
                                                                    ShareAction::Revoke { .. } => None,
                                                                }
                                                            });
                                                            match key {
                                                                Some(key) => {
                                                                    validation.set(None);
                                                                    intent.set(Some(ShareRequest {
                                                                        kind: submit_kind.clone(),
                                                                        id: submit_id.clone(),
                                                                        action,
                                                                        expected_version: act.version,
                                                                        expected_state: act.state.clone(),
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
                                        },
                                    }
                                },
                                "{submit_label}"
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
                    if !active_shares.is_empty() {
                        div { class: "leg-rows",
                            for (share_id, share_email, share_document) in active_shares.clone() {
                                div { class: "leg-row", key: "{share_id}",
                                    span {
                                        span { class: "leg-row-title", "{share_email}" }
                                        span { class: "leg-row-sub", "{share_document}" }
                                    }
                                    span { class: "leg-row-amount", "Active" }
                                }
                            }
                        }
                        label { class: "leg-form-label",
                            "External share to revoke"
                            select {
                                class: "leg-input",
                                value: "{chosen_revoke}",
                                disabled: locked,
                                onchange: move |event| revoke_pick.set(event.value()),
                                for (seen, seen_email, _) in active_shares.clone() {
                                    option { key: "{seen}", value: "{seen}", "{seen_email}" }
                                }
                            }
                        }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                disabled: locked,
                                onclick: move |_| {
                                    match &revoke_activity {
                                        None => validation.set(Some(
                                            "Check this record before trying again."
                                                .to_owned(),
                                        )),
                                        Some(act) => {
                                            let picked = revoke_pick.read().clone();
                                            let entry = act
                                                .shares
                                                .iter()
                                                .filter(|share| share.revoked_at.is_none())
                                                .find(|share| share.id == picked)
                                                .or_else(|| {
                                                    act.shares
                                                        .iter()
                                                        .find(|share| share.revoked_at.is_none())
                                                });
                                            match entry {
                                                None => validation.set(Some(
                                                    "Choose a current external share.".to_owned(),
                                                )),
                                                Some(share) => {
                                                    let share_id = share.id.clone();
                                                    let action = ShareAction::Revoke {
                                                        share_id: share_id.clone(),
                                                    };
                                                    if uncertain
                                                        && matches!(&revoke_intent, Some(held) if held.action != action)
                                                    {
                                                        validation.set(Some(
                                                            "Try again with the same share, or refresh the record."
                                                                .to_owned(),
                                                        ));
                                                    } else if uncertain
                                                        && matches!(&revoke_intent, Some(held) if held.action == action)
                                                        && !(matches!(&revoke_intent, Some(held) if held.expected_version == act.version && held.expected_state == act.state)
                                                            && act.can_share
                                                            && act.shares.iter().any(|seen| seen.id == share_id && seen.revoked_at.is_none()))
                                                    {
                                                        validation.set(Some(
                                                            "Check this record before trying again.".to_owned(),
                                                        ));
                                                    } else if uncertain
                                                        && matches!(&revoke_intent, Some(held) if held.action == action)
                                                    {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else {
                                                        let key = new_intent_nonce().and_then(|nonce| {
                                                            share_revoke_key(
                                                                &revoke_id,
                                                                act.version,
                                                                &share_id,
                                                                &nonce,
                                                            )
                                                        });
                                                        match key {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(ShareRequest {
                                                                    kind: revoke_kind.clone(),
                                                                    id: revoke_id.clone(),
                                                                    action,
                                                                    expected_version: act.version,
                                                                    expected_state: act.state.clone(),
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
                                            }
                                        }
                                    }
                                },
                                "Revoke selected share"
                            }
                        }
                    }
                }
            }
            if let Some((done, action)) = &receipt {
                div { class: "leg-done", role: "status",
                    match action {
                        ShareAction::Share { email, .. } => rsx! {
                            p { class: "leg-empty-title", "Document shared externally" }
                            p { class: "leg-muted", "Shared with {email} on {kind_name(&record.kind)} {done.id} (version {done.version}). Reload to review the updated record." }
                        },
                        ShareAction::Revoke { share_id } => rsx! {
                            p { class: "leg-empty-title", "External access revoked" }
                            p { class: "leg-muted", "Share {share_id} on {kind_name(&record.kind)} {done.id} (version {done.version}) is revoked. Reload to review the updated record." }
                        },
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
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HoldAckRequest {
    kind: String,
    id: String,
    hold_id: String,
    note: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn HoldAckForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    hold_ack_form(port.0, detail, on_saved)
}

fn hold_ack_form(
    port: Arc<dyn LegalPort>,
    detail: LegalDetail,
    on_saved: Callback<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut hold_id = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<HoldAckRequest>);
    let mut want_activity = use_signal(|| None::<(String, String)>);
    let activity_port = port.clone();
    let activity = use_resource(move || {
        let p = activity_port.clone();
        async move {
            match want_activity.read().clone() {
                Some((kind, id)) => p.activity_kind(&kind, &id).await,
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
                    .hold_ack_exact(
                        &request.kind,
                        &request.id,
                        &request.hold_id,
                        &request.note,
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
    let got_activity = activity.read();
    let (activity_now, activity_error, activity_waiting) = match view((*got_activity).as_ref()) {
        View::Ready(Some(act)) => (Some(act.clone()), None, false),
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
                && done.hold_id == request.hold_id
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request))
            if request.kind == record.kind && request.id == record.id =>
        {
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
    let hold_now = hold_id.read().clone();
    let note_now = note.read().clone();
    let validation_now = validation.read().clone();
    let activity_current = match &activity_now {
        Some(act) if act.id == record.id && act.state == record.state => Some(act.clone()),
        _ => None,
    };
    let actionable: Vec<String> = activity_current
        .as_ref()
        .map(|act| {
            act.holds
                .iter()
                .filter(|hold| hold.state == "active" && hold.acknowledged_at.is_none())
                .map(|hold| hold.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let ackable = !actionable.is_empty();
    let acknowledged = activity_current.as_ref().is_some_and(|act| {
        act.holds.iter().any(|hold| {
            hold.state == "active" && hold.acknowledged_at.is_some()
        })
    });
    let has_hold = activity_current
        .as_ref()
        .is_some_and(|act| !act.holds.is_empty());
    let chosen = if actionable.iter().any(|seen| seen == &hold_now) {
        hold_now.clone()
    } else {
        actionable.first().cloned().unwrap_or_default()
    };
    let retry_activity = Callback::new(move |_: ()| {
        let mut a = activity;
        a.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_activity.set(Some((check_kind.clone(), check_id.clone())));
        let mut a = activity;
        a.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        hold_id.set(String::new());
        note.set(String::new());
        want_activity.set(None);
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
    let held_activity = activity_current.clone();
    let held_actionable = actionable.clone();
    let locked = submitting || uncertain;
    let submit_label = if submitting {
        "Acknowledging…"
    } else {
        "Acknowledge hold"
    };
    rsx! {
        div { class: "leg-transition", aria_label: "Acknowledge a preservation hold",
            h3 { class: "leg-h3", "Hold acknowledgement" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Acknowledge that you received a preservation hold on this record. A note of at least 10 characters is recorded, and your permission is checked again when the acknowledgement is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_activity.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut a = activity;
                        a.restart();
                    },
                    "Acknowledge hold…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &activity_error {
                    {fail_block(error, retry_activity)}
                }
                if activity_error.is_none() && activity_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if activity_error.is_none() && !activity_waiting && activity_now.is_none() {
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
                if activity_error.is_none() && activity_now.is_some() && activity_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before acknowledging its holds." }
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
                if activity_current.is_some() && !ackable {
                    if acknowledged && has_hold {
                        p { class: "leg-muted", role: "status", "Every active hold on this record has been acknowledged." }
                    }
                    if !acknowledged {
                        p { class: "leg-muted", role: "status", "No active Legal hold on this record is waiting for acknowledgement." }
                    }
                }
                if ackable {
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
                        "Legal hold"
                        select {
                            class: "leg-input",
                            value: "{chosen}",
                            disabled: locked,
                            onchange: move |event| hold_id.set(event.value()),
                            for seen in actionable.clone() {
                                option { key: "{seen}", value: "{seen}", "{seen}" }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Acknowledgement note"
                        textarea {
                            class: "leg-input",
                            rows: 3,
                            value: "{note_now}",
                            disabled: locked,
                            oninput: move |event| note.set(event.value()),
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
                                let text = note.read().clone();
                                let picked = hold_id.read().clone();
                                match checked_ack_note(&text) {
                                    None => validation.set(Some(
                                        "Record a preservation acknowledgement between 10 and 4000 characters."
                                            .to_owned(),
                                    )),
                                    Some(clean) => match &held_activity {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(act) => {
                                            let entry = held_actionable
                                                .iter()
                                                .find(|seen| *seen == &picked)
                                                .or_else(|| held_actionable.first());
                                            match entry {
                                                None => validation.set(Some(
                                                    "Choose a current Legal hold.".to_owned(),
                                                )),
                                                Some(entry_id) => {
                                                    let entry_id = entry_id.clone();
                                                    if checked_hold_id(&entry_id).is_none() {
                                                        validation.set(Some(
                                                            "Choose a current Legal hold."
                                                                .to_owned(),
                                                        ));
                                                    } else if uncertain
                                                        && matches!(&held_intent, Some(held) if held.hold_id != entry_id || held.note != clean)
                                                    {
                                                        validation.set(Some(
                                                            "Try again with the same hold and note, or refresh the record."
                                                                .to_owned(),
                                                        ));
                                                    } else if uncertain
                                                        && matches!(&held_intent, Some(held) if held.hold_id == entry_id && held.note == clean)
                                                        && !(matches!(&held_intent, Some(held) if held.expected_version == act.version && held.expected_state == act.state)
                                                            && act.holds.iter().any(|hold| hold.id == entry_id && hold.state == "active" && hold.acknowledged_at.is_none()))
                                                    {
                                                        validation.set(Some(
                                                            "Check this record before trying again.".to_owned(),
                                                        ));
                                                    } else if uncertain
                                                        && matches!(&held_intent, Some(held) if held.hold_id == entry_id && held.note == clean)
                                                    {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else {
                                                        let key = new_intent_nonce().and_then(|nonce| {
                                                            hold_ack_key(
                                                                &submit_id,
                                                                act.version,
                                                                &entry_id,
                                                                &clean,
                                                                &nonce,
                                                            )
                                                        });
                                                        match key {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(HoldAckRequest {
                                                                    kind: submit_kind.clone(),
                                                                    id: submit_id.clone(),
                                                                    hold_id: entry_id,
                                                                    note: clean,
                                                                    expected_version: act.version,
                                                                    expected_state: act.state.clone(),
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
                                            }
                                        }
                                    },
                                }
                            },
                            "{submit_label}"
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
                    p { class: "leg-empty-title", "Hold acknowledged" }
                    p { class: "leg-muted", "Hold {done.hold_id} on {kind_name(&record.kind)} {done.id} (version {done.version}) is acknowledged. Reload to review the updated record." }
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

pub fn approved_policies(state: &RetentionState) -> Vec<RetentionPolicy> {
    state
        .policies
        .iter()
        .filter(|policy| policy.state == "approved")
        .cloned()
        .collect()
}

pub fn decide_requests(state: &RetentionState) -> Vec<String> {
    state
        .requests
        .iter()
        .filter(|request| {
            ["approve", "cancel", "retry"]
                .iter()
                .any(|action| destruction_actionable(action, &request.state))
        })
        .map(|request| request.id.clone())
        .collect()
}

pub fn decide_actions(request_state: &str) -> Vec<&'static str> {
    ["approve", "cancel", "retry"]
        .iter()
        .copied()
        .filter(|action| destruction_actionable(action, request_state))
        .collect()
}

fn retention_action_label(action: &str) -> &'static str {
    match action {
        "assign" => "Assign retention policy",
        "request" => "Request destruction",
        "approve" => "Approve destruction",
        "cancel" => "Cancel destruction",
        _ => "Retry destruction",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RetentionIntent {
    action: String,
    kind: String,
    id: String,
    policy_id: String,
    request_id: String,
    confirmation: String,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn RetentionForm(port: FormPort, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    retention_form(port.0, detail, on_saved)
}

fn retention_form(port: Arc<dyn LegalPort>, detail: LegalDetail, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut action = use_signal(String::new);
    let mut policy_id = use_signal(String::new);
    let mut request_id = use_signal(String::new);
    let mut confirmation = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<RetentionIntent>);
    let mut want_activity = use_signal(|| None::<(String, String)>);
    let mut want_retention = use_signal(|| None::<String>);
    let activity_port = port.clone();
    let activity = use_resource(move || {
        let p = activity_port.clone();
        async move {
            match want_activity.read().clone() {
                Some((kind, id)) => p.activity_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let retention_port = port.clone();
    let retention = use_resource(move || {
        let p = retention_port.clone();
        async move {
            match want_retention.read().clone() {
                Some(id) => p.retention_state(&id).await.map(Some),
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
                    let call = match request.action.as_str() {
                        "assign" => p
                            .retention_assign_exact(
                                &request.kind,
                                &request.id,
                                &request.policy_id,
                                &request.reason,
                                request.expected_version,
                                &request.expected_state,
                                &request.key,
                            )
                            .await,
                        "request" => p
                            .retention_request_exact(
                                &request.kind,
                                &request.id,
                                &request.reason,
                                request.expected_version,
                                &request.expected_state,
                                &request.key,
                            )
                            .await,
                        _ => p
                            .retention_decide_exact(
                                &request.kind,
                                &request.id,
                                &request.request_id,
                                &request.action,
                                &request.confirmation,
                                &request.reason,
                                request.expected_version,
                                &request.expected_state,
                                &request.key,
                            )
                            .await,
                    };
                    call.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let record = detail.record.clone();
    let got_activity = activity.read();
    let (activity_now, activity_error, activity_waiting) = match view((*got_activity).as_ref()) {
        View::Ready(Some(act)) => (Some(act.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_retention = retention.read();
    let (retention_now, retention_error, retention_waiting) = match view((*got_retention).as_ref())
    {
        View::Ready(Some(state)) => (Some(state.clone()), None, false),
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
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request))
            if request.kind == record.kind && request.id == record.id =>
        {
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
    let action_now = action.read().clone();
    let policy_now = policy_id.read().clone();
    let request_now = request_id.read().clone();
    let confirmation_now = confirmation.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let activity_current = match &activity_now {
        Some(act) if act.id == record.id && act.state == record.state => Some(act.clone()),
        _ => None,
    };
    let approved = retention_now
        .as_ref()
        .map(approved_policies)
        .unwrap_or_default();
    let has_assignment = retention_now
        .as_ref()
        .is_some_and(|state| state.assignment.is_some());
    let assignable = activity_current
        .as_ref()
        .is_some_and(|act| retention_assignable(&act.state));
    let actionable_requests = retention_now
        .as_ref()
        .map(decide_requests)
        .unwrap_or_default();
    let chosen_request = if actionable_requests.iter().any(|seen| seen == &request_now) {
        request_now.clone()
    } else {
        actionable_requests.first().cloned().unwrap_or_default()
    };
    let chosen_request_state = retention_now
        .as_ref()
        .and_then(|state| {
            state
                .requests
                .iter()
                .find(|seen| seen.id == chosen_request)
        })
        .map(|seen| seen.state.clone())
        .unwrap_or_default();
    let mut actions: Vec<&'static str> = Vec::new();
    if assignable && !approved.is_empty() {
        actions.push("assign");
    }
    if assignable && has_assignment {
        actions.push("request");
    }
    if !chosen_request.is_empty() {
        actions.extend(decide_actions(&chosen_request_state));
    }
    let chosen_action = if actions.contains(&action_now.as_str()) {
        action_now.clone()
    } else {
        actions.first().copied().unwrap_or_default().to_owned()
    };
    let chosen_policy = if approved.iter().any(|seen| seen.id == policy_now) {
        policy_now.clone()
    } else {
        approved.first().map(|seen| seen.id.clone()).unwrap_or_default()
    };
    let retry_retention = Callback::new(move |_: ()| {
        let mut next = retention;
        next.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut next = submit;
        next.restart();
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_activity.set(Some((check_kind.clone(), check_id.clone())));
        want_retention.set(Some(check_id.clone()));
        let mut a = activity;
        a.restart();
        let mut r = retention;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        action.set(String::new());
        policy_id.set(String::new());
        request_id.set(String::new());
        confirmation.set(String::new());
        reason.set(String::new());
        want_activity.set(None);
        want_retention.set(None);
        open.set(false);
        let mut next = submit;
        next.restart();
        on_saved.call(());
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let held_intent = intent_now.clone();
    let held_activity = activity_current.clone();
    let locked = submitting || uncertain;
    let submit_label = if submitting {
        "Saving…".to_owned()
    } else {
        retention_action_label(&chosen_action).to_owned()
    };
    let load_error = activity_error.clone().or_else(|| retention_error.clone());
    let loading = activity_waiting || retention_waiting;
    rsx! {
        div { class: "leg-transition", aria_label: "Retention and destruction",
            h3 { class: "leg-h3", "Retention & destruction" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Assign an approved retention policy to this record, then request and independently approve its destruction when the period has elapsed. Your role must include Legal destruction permission, and the server checks it again when the change is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_activity.set(Some((open_kind.clone(), open_id.clone())));
                        want_retention.set(Some(open_id.clone()));
                        open.set(true);
                        let mut a = activity;
                        a.restart();
                        let mut r = retention;
                        r.restart();
                    },
                    "Manage retention…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &load_error {
                    {fail_block(error, check_record)}
                }
                if load_error.is_none() && loading {
                    p { class: "leg-muted", "Loading…" }
                }
                if load_error.is_none() && !loading && activity_now.is_none() {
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
                if load_error.is_none() && activity_now.is_some() && activity_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this record before managing its retention." }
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
                if let Some(state) = &retention_now {
                    div { class: "leg-rows",
                        if let Some(assigned) = &state.assignment {
                            div { class: "leg-row",
                                span {
                                    span { class: "leg-row-title", "Retention policy {assigned.policy_id}" }
                                    span { class: "leg-row-sub", "Assigned by {assigned.assigned_by} · policy version {assigned.policy_version}" }
                                }
                                span { class: "leg-row-amount", "{assigned.eligible_at}" }
                            }
                        }
                        if state.assignment.is_none() {
                            p { class: "leg-muted", "No retention policy is assigned to this record yet." }
                        }
                        for request in &state.requests {
                            div { class: "leg-row", key: "{request.id}",
                                span {
                                    span { class: "leg-row-title", "Destruction {request.id}" }
                                    span { class: "leg-row-sub", "{join_bits(&[&request.requested_by, &request.reason])}" }
                                }
                                span { class: "leg-row-amount", "{request.state}" }
                            }
                            if let Some(message) = &request.error {
                                p { class: "leg-muted", "{message}" }
                            }
                        }
                    }
                }
                if activity_current.is_some() && retention_now.is_some() && actions.is_empty() {
                    p { class: "leg-muted", role: "status", "No retention action is available for this record in its current state." }
                }
                if activity_current.is_some() && !actions.is_empty() {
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
                        "Retention action"
                        select {
                            class: "leg-input",
                            value: "{chosen_action}",
                            disabled: locked,
                            onchange: move |event| action.set(event.value()),
                            for seen in actions.clone() {
                                option { key: "{seen}", value: "{seen}", "{retention_action_label(seen)}" }
                            }
                        }
                    }
                    if chosen_action == "assign" {
                        label { class: "leg-form-label",
                            "Retention policy"
                            select {
                                class: "leg-input",
                                value: "{chosen_policy}",
                                disabled: locked,
                                onchange: move |event| policy_id.set(event.value()),
                                for policy in approved.clone() {
                                    option { key: "{policy.id}", value: "{policy.id}", "{policy.name} · {policy.days} days" }
                                }
                            }
                        }
                    }
                    if matches!(chosen_action.as_str(), "approve" | "cancel" | "retry") {
                        label { class: "leg-form-label",
                            "Destruction request"
                            select {
                                class: "leg-input",
                                value: "{chosen_request}",
                                disabled: locked,
                                onchange: move |event| request_id.set(event.value()),
                                for seen in actionable_requests.clone() {
                                    option { key: "{seen}", value: "{seen}", "{seen}" }
                                }
                            }
                        }
                    }
                    if chosen_action == "approve" {
                        label { class: "leg-form-label",
                            "Confirm destruction request ID"
                            input {
                                class: "leg-input",
                                value: "{confirmation_now}",
                                disabled: locked,
                                oninput: move |event| confirmation.set(event.value()),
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
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let picked_action = action.read().clone();
                                let picked_action = if actions.contains(&picked_action.as_str()) {
                                    picked_action
                                } else {
                                    chosen_action.clone()
                                };
                                let picked_policy = policy_id.read().clone();
                                let picked_policy = if approved.iter().any(|seen| seen.id == picked_policy) {
                                    picked_policy
                                } else {
                                    chosen_policy.clone()
                                };
                                let picked_request = request_id.read().clone();
                                let picked_request = if actionable_requests.iter().any(|seen| seen == &picked_request) {
                                    picked_request
                                } else {
                                    chosen_request.clone()
                                };
                                let picked_confirmation = confirmation.read().clone();
                                let text = reason.read().clone();
                                match checked_reason(&text) {
                                    None => validation.set(Some(
                                        "Explain the decision in 3 to 4000 characters.".to_owned(),
                                    )),
                                    Some(clean) => match &held_activity {
                                        None => validation.set(Some(
                                            "Check this record before trying again.".to_owned(),
                                        )),
                                        Some(act) => {
                                            let key_for = |nonce: &str| match picked_action.as_str() {
                                                "assign" => retention_assign_key(
                                                    &submit_id, act.version, &picked_policy, &clean, nonce,
                                                ),
                                                "request" => retention_request_key(
                                                    &submit_id, act.version, &clean, nonce,
                                                ),
                                                _ => retention_decide_key(
                                                    &submit_id,
                                                    act.version,
                                                    &picked_request,
                                                    &picked_action,
                                                    &picked_confirmation,
                                                    &clean,
                                                    nonce,
                                                ),
                                            };
                                            let policy_ok = picked_action != "assign"
                                                || (checked_retention_id(&picked_policy).is_some()
                                                    && approved.iter().any(|seen| seen.id == picked_policy));
                                            let request_ok = !matches!(picked_action.as_str(), "approve" | "cancel" | "retry")
                                                || (checked_retention_id(&picked_request).is_some()
                                                    && actionable_requests.iter().any(|seen| seen == &picked_request)
                                                    && retention_now.as_ref().is_some_and(|state| state.requests.iter().any(|seen| seen.id == picked_request && destruction_actionable(&picked_action, &seen.state))));
                                            let confirm_ok = picked_action != "approve"
                                                || picked_confirmation.trim() == picked_request;
                                            if !policy_ok {
                                                validation.set(Some(
                                                    "Choose an approved Company retention policy.".to_owned(),
                                                ));
                                            } else if !request_ok {
                                                validation.set(Some(
                                                    "Choose a current destruction request.".to_owned(),
                                                ));
                                            } else if !confirm_ok {
                                                validation.set(Some(
                                                    "Confirm the exact destruction request ID.".to_owned(),
                                                ));
                                            } else if uncertain
                                                && matches!(&held_intent, Some(held) if held.action != picked_action || held.policy_id != picked_policy || held.request_id != picked_request || held.confirmation != picked_confirmation || held.reason != clean)
                                            {
                                                validation.set(Some(
                                                    "Try again with the same choices, or refresh the record.".to_owned(),
                                                ));
                                            } else if uncertain
                                                && !(matches!(&held_intent, Some(held) if held.expected_version == act.version && held.expected_state == act.state))
                                            {
                                                validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                ));
                                            } else if uncertain
                                                && matches!(&held_intent, Some(held) if held.action == picked_action && held.policy_id == picked_policy && held.request_id == picked_request && held.confirmation == picked_confirmation && held.reason == clean)
                                            {
                                                validation.set(None);
                                                let mut next = submit;
                                                next.restart();
                                            } else {
                                                let key = new_intent_nonce().and_then(|nonce| key_for(&nonce));
                                                match key {
                                                    Some(key) => {
                                                        validation.set(None);
                                                        intent.set(Some(RetentionIntent {
                                                            action: picked_action,
                                                            kind: submit_kind.clone(),
                                                            id: submit_id.clone(),
                                                            policy_id: picked_policy,
                                                            request_id: picked_request,
                                                            confirmation: picked_confirmation,
                                                            reason: clean,
                                                            expected_version: act.version,
                                                            expected_state: act.state.clone(),
                                                            key,
                                                        }));
                                                        let mut next = submit;
                                                        next.restart();
                                                    }
                                                    None => validation.set(Some(
                                                        "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                    )),
                                                }
                                            }
                                        }
                                    },
                                }
                            },
                            "{submit_label}"
                        }
                        if retention_error.is_some() {
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_retention.call(()),
                                "Retry retention"
                            }
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                open.set(false);
                                intent.set(None);
                                validation.set(None);
                                let mut next = submit;
                                next.restart();
                            },
                            "Cancel"
                        }
                    }
                }
            }
            if let Some(done) = &receipt {
                div { class: "leg-done", role: "status",
                    p { class: "leg-empty-title", "Retention saved" }
                    p { class: "leg-muted", "{kind_name(&record.kind)} {done.id} (version {done.version}) now reflects the retention change. Reload to review the updated record." }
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

pub fn feature_values(spec: &FeatureSpec, row: &FeatureRow) -> Vec<String> {
    spec.fields
        .iter()
        .map(|field| row.data.get(field.key).cloned().unwrap_or_default())
        .collect()
}

pub fn feature_map(spec: &FeatureSpec, values: &[String]) -> BTreeMap<String, String> {
    spec.fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            (
                field.key.to_owned(),
                values.get(index).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FeatureIntent {
    Create {
        title: String,
        owner: String,
        due: String,
        data: BTreeMap<String, String>,
        expected_version: i64,
        expected_state: String,
        key: String,
    },
    Update {
        feature_id: String,
        feature_version: i64,
        data: BTreeMap<String, String>,
        reason: String,
        expected_version: i64,
        expected_state: String,
        key: String,
    },
    Transition {
        feature_id: String,
        feature_version: i64,
        state: String,
        data: BTreeMap<String, String>,
        reason: String,
        expected_version: i64,
        expected_state: String,
        key: String,
    },
}

impl FeatureIntent {
    fn expected(&self) -> (i64, &str) {
        match self {
            FeatureIntent::Create {
                expected_version,
                expected_state,
                ..
            } => (*expected_version, expected_state),
            FeatureIntent::Update {
                expected_version,
                expected_state,
                ..
            } => (*expected_version, expected_state),
            FeatureIntent::Transition {
                expected_version,
                expected_state,
                ..
            } => (*expected_version, expected_state),
        }
    }

    fn with_key(self, key: String) -> Self {
        match self {
            FeatureIntent::Create {
                title,
                owner,
                due,
                data,
                expected_version,
                expected_state,
                ..
            } => FeatureIntent::Create {
                title,
                owner,
                due,
                data,
                expected_version,
                expected_state,
                key,
            },
            FeatureIntent::Update {
                feature_id,
                feature_version,
                data,
                reason,
                expected_version,
                expected_state,
                ..
            } => FeatureIntent::Update {
                feature_id,
                feature_version,
                data,
                reason,
                expected_version,
                expected_state,
                key,
            },
            FeatureIntent::Transition {
                feature_id,
                feature_version,
                state,
                data,
                reason,
                expected_version,
                expected_state,
                ..
            } => FeatureIntent::Transition {
                feature_id,
                feature_version,
                state,
                data,
                reason,
                expected_version,
                expected_state,
                key,
            },
        }
    }

    fn same_payload(&self, other: &Self) -> bool {
        match (self, other) {
            (
                FeatureIntent::Create {
                    title: a,
                    owner: b,
                    due: c,
                    data: d,
                    expected_version: e,
                    expected_state: f,
                    ..
                },
                FeatureIntent::Create {
                    title: a2,
                    owner: b2,
                    due: c2,
                    data: d2,
                    expected_version: e2,
                    expected_state: f2,
                    ..
                },
            ) => a == a2 && b == b2 && c == c2 && d == d2 && e == e2 && f == f2,
            (
                FeatureIntent::Update {
                    feature_id: a,
                    feature_version: b,
                    data: c,
                    reason: d,
                    expected_version: e,
                    expected_state: f,
                    ..
                },
                FeatureIntent::Update {
                    feature_id: a2,
                    feature_version: b2,
                    data: c2,
                    reason: d2,
                    expected_version: e2,
                    expected_state: f2,
                    ..
                },
            ) => a == a2 && b == b2 && c == c2 && d == d2 && e == e2 && f == f2,
            (
                FeatureIntent::Transition {
                    feature_id: a,
                    feature_version: b,
                    state: c,
                    data: d,
                    reason: e,
                    expected_version: f,
                    expected_state: g,
                    ..
                },
                FeatureIntent::Transition {
                    feature_id: a2,
                    feature_version: b2,
                    state: c2,
                    data: d2,
                    reason: e2,
                    expected_version: f2,
                    expected_state: g2,
                    ..
                },
            ) => a == a2 && b == b2 && c == c2 && d == d2 && e == e2 && f == f2 && g == g2,
            _ => false,
        }
    }
}

#[component]
fn FeatureSection(
    port: FormPort,
    detail: LegalDetail,
    activity: Option<RecordActivity>,
    on_saved: Callback<()>,
) -> Element {
    feature_section(port.0, detail, activity, on_saved)
}

fn feature_inputs(
    fields: &[crate::port::FeatureField],
    category: &str,
    mut values: Signal<Vec<String>>,
    documents: &[crate::port::RecordDocument],
    locked: bool,
) -> Element {
    let indexed: Vec<(usize, crate::port::FeatureField)> =
        fields.iter().cloned().enumerate().collect();
    rsx! {
        for (index, field) in indexed {
            {
                let current = at(&values.read().clone(), index);
                let choices = feature_field_choices(category, field.key);
                if field.key == "documentId" {
                    rsx! {
                        label { class: "leg-form-label",
                            "{field.label}"
                            select {
                                class: "leg-input",
                                value: "{current}",
                                disabled: locked,
                                onchange: move |event| {
                                    let mut next = values.read().clone();
                                    set_at(&mut next, index, event.value());
                                    values.set(next);
                                },
                                option { value: "", "Choose a document version" }
                                for document in documents {
                                    option { value: "{document.id}", "{document.name} · v{document.version}" }
                                }
                                if !current.is_empty()
                                    && !documents.iter().any(|seen| seen.id == current)
                                {
                                    option { value: "{current}", "{current}" }
                                }
                            }
                        }
                    }
                } else if !choices.is_empty() {
                    rsx! {
                        label { class: "leg-form-label",
                            "{field.label}"
                            select {
                                class: "leg-input",
                                value: "{current}",
                                disabled: locked,
                                onchange: move |event| {
                                    let mut next = values.read().clone();
                                    set_at(&mut next, index, event.value());
                                    values.set(next);
                                },
                                option { value: "", "Select when applicable" }
                                for choice in choices {
                                    option { value: "{choice}", "{choice}" }
                                }
                            }
                        }
                    }
                } else if field.number {
                    rsx! {
                        label { class: "leg-form-label",
                            "{field.label}"
                            input {
                                class: "leg-input",
                                type: "text",
                                value: "{current}",
                                disabled: locked,
                                oninput: move |event| {
                                    let mut next = values.read().clone();
                                    set_at(&mut next, index, event.value());
                                    values.set(next);
                                },
                            }
                        }
                    }
                } else {
                    rsx! {
                        label { class: "leg-form-label",
                            "{field.label}"
                            textarea {
                                class: "leg-input",
                                rows: 3,
                                value: "{current}",
                                disabled: locked,
                                oninput: move |event| {
                                    let mut next = values.read().clone();
                                    set_at(&mut next, index, event.value());
                                    values.set(next);
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

fn feature_section(
    port: Arc<dyn LegalPort>,
    detail: LegalDetail,
    activity: Option<RecordActivity>,
    on_saved: Callback<()>,
) -> Element {
    let record = detail.record.clone();
    let categories = feature_categories(&record.kind);
    if categories.is_empty() {
        return rsx! { div {} };
    }
    let first_category = categories[0].category.to_owned();
    let first_fields = categories[0].fields.len();
    let members: Vec<String> = activity
        .as_ref()
        .map(|act| act.members.iter().map(|member| member.user_id.clone()).collect())
        .unwrap_or_default();
    let documents = activity
        .as_ref()
        .map(|act| act.documents.clone())
        .unwrap_or_default();
    let mut open = use_signal(|| false);
    let mut category = use_signal(move || first_category.clone());
    let mut search_in = use_signal(String::new);
    let mut search_sub = use_signal(String::new);
    let mut page_no = use_signal(|| 1i64);
    let mut picked = use_signal(|| None::<FeatureRow>);
    let mut create_values = use_signal(move || vec![String::new(); first_fields]);
    let mut update_values = use_signal(Vec::<String>::new);
    let mut trans_values = use_signal(Vec::<String>::new);
    let mut create_title = use_signal(String::new);
    let mut create_owner = use_signal(String::new);
    let mut create_due = use_signal(String::new);
    let mut update_reason = use_signal(String::new);
    let mut trans_reason = use_signal(String::new);
    let mut trans_state = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<FeatureIntent>);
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
    let groups_port = port.clone();
    let groups_kind = record.kind.clone();
    let groups_id = record.id.clone();
    let groups = use_resource(move || {
        let p = groups_port.clone();
        let kind = groups_kind.clone();
        let id = groups_id.clone();
        async move {
            if !open.read().clone() {
                return Ok(Vec::new());
            }
            let cat = category.read().clone();
            if cat.is_empty() {
                return Ok(Vec::new());
            }
            p.feature_groups_kind(
                &kind,
                &id,
                &cat,
                page_no.read().clone(),
                &search_sub.read().clone(),
            )
            .await
        }
    });
    let submit_port = port.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let kind = submit_kind.clone();
        let id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(FeatureIntent::Create {
                    title,
                    owner,
                    due,
                    data,
                    expected_version,
                    expected_state,
                    key,
                }) => {
                    p.feature_create_exact(
                        &kind,
                        &id,
                        &category.read().clone(),
                        &title,
                        &owner,
                        &due,
                        &data,
                        expected_version,
                        &expected_state,
                        &key,
                    )
                    .await
                    .map(Some)
                }
                Some(FeatureIntent::Update {
                    feature_id,
                    feature_version,
                    data,
                    reason,
                    expected_version,
                    expected_state,
                    key,
                }) => {
                    p.feature_update_exact(
                        &kind,
                        &id,
                        &category.read().clone(),
                        &feature_id,
                        feature_version,
                        &data,
                        &reason,
                        expected_version,
                        &expected_state,
                        &key,
                    )
                    .await
                    .map(Some)
                }
                Some(FeatureIntent::Transition {
                    feature_id,
                    feature_version,
                    state,
                    data,
                    reason,
                    expected_version,
                    expected_state,
                    key,
                }) => {
                    p.feature_transition_exact(
                        &kind,
                        &id,
                        &category.read().clone(),
                        &feature_id,
                        feature_version,
                        &state,
                        &data,
                        &reason,
                        expected_version,
                        &expected_state,
                        &key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let category_now = category.read().clone();
    let spec_now = feature_spec(&category_now);
    let got_groups = groups.read();
    let (group_rows, group_total, groups_error) = match view((*got_groups).as_ref()) {
        View::Ready(list) => {
            let group = list.iter().find(|group| group.category == category_now);
            (
                group.map(|group| group.rows.clone()).unwrap_or_default(),
                group.map(|group| group.total).unwrap_or(0),
                None,
            )
        }
        View::Fail(error) => (Vec::new(), 0, Some(error.clone())),
        View::Wait => (Vec::new(), 0, None),
    };
    let groups_waiting = (*got_groups).is_none() && open.read().clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let editable = facts_current.as_ref().is_some_and(|facts| facts.can_edit);
    let can_decide =
        editable || matches!(category_now.as_str(), "intake" | "policy_ack");
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == record.id
                && held.expected().0.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent_now.is_some() && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let locked = submitting || uncertain;
    let done_label = match &intent_now {
        Some(FeatureIntent::Create { .. }) => "Workflow item created",
        Some(FeatureIntent::Update { .. }) => "Workflow item updated",
        Some(FeatureIntent::Transition { .. }) => "Workflow decision recorded",
        None => "Workflow item saved",
    };
    let picked_now = picked.read().clone();
    let picked_id = picked_now
        .as_ref()
        .map(|row| row.id.clone())
        .unwrap_or_default();
    let picked_version = picked_now.as_ref().map(|row| row.version).unwrap_or(0);
    let picked_state = picked_now
        .as_ref()
        .map(|row| row.state.clone())
        .unwrap_or_default();
    let picked_due = match &picked_now {
        Some(row) if row.due_date.is_empty() => "not set".to_owned(),
        Some(row) => row.due_date.clone(),
        None => String::new(),
    };
    let cat_for_pick = category_now.clone();
    let missing_value = "\u{2014}";
    let next_now: Vec<&'static str> = picked_now
        .as_ref()
        .map(|row| feature_next_states(&cat_for_pick, &row.state).to_vec())
        .unwrap_or_default();
    let retry_groups = Callback::new(move |_: ()| {
        let mut g = groups;
        g.restart();
    });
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
        picked.set(None);
        create_title.set(String::new());
        create_owner.set(String::new());
        create_due.set(String::new());
        update_reason.set(String::new());
        trans_reason.set(String::new());
        trans_state.set(String::new());
        want_facts.set(None);
        let mut s = submit;
        s.restart();
        let mut g = groups;
        g.restart();
        let mut f = facts;
        f.restart();
        on_saved.call(());
    });
    let open_now = open.read().clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let held_facts_upd = held_facts.clone();
    let held_facts_tr = held_facts.clone();
    let held_intent_upd = held_intent.clone();
    let held_intent_tr = held_intent.clone();
    let picked_id_upd = picked_id.clone();
    let picked_id_tr = picked_id.clone();
    let spec_fields: Vec<crate::port::FeatureField> = spec_now
        .map(|spec| spec.fields.to_vec())
        .unwrap_or_default();
    let spec_label = spec_now.map(|spec| spec.label).unwrap_or_default();
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let act_id_create = record.id.clone();
    let act_id_upd = record.id.clone();
    let act_id_tr = record.id.clone();
    let cat_create = category_now.clone();
    let cat_upd = category_now.clone();
    let cat_tr = category_now.clone();
    let validation_now = validation.read().clone();
    let search_now = search_in.read().clone();
    let page_now = page_no.read().clone();
    let trans_target_now = trans_state.read().clone();
    let independent_target = spec_now
        .is_some_and(|spec| spec.independent_states.contains(&trans_target_now.as_str()));
    let evidence_target = spec_now
        .is_some_and(|spec| spec.evidence_states.contains(&trans_target_now.as_str()));
    rsx! {
        div { class: "leg-transition", aria_label: "Workflow items",
            h3 { class: "leg-h3", "Workflow items" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Workflow items for this record, such as hearings, schedules, custody or intake. Your permission is checked again when an item is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_facts.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                        let mut g = groups;
                        g.restart();
                    },
                    "Workflow items…"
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
                        p { class: "leg-muted", role: "status", "Check the current state of this record before changing its workflow items." }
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
                    "Workflow"
                    select {
                        class: "leg-input",
                        value: "{category_now}",
                        disabled: locked,
                        onchange: move |event| {
                            let chosen = event.value();
                            category.set(chosen.clone());
                            page_no.set(1);
                            picked.set(None);
                            intent.set(None);
                            validation.set(None);
                            if let Some(spec) = feature_spec(&chosen) {
                                create_values.set(vec![String::new(); spec.fields.len()]);
                            }
                            let mut g = groups;
                            g.restart();
                            let mut s = submit;
                            s.restart();
                        },
                        for spec in categories.clone() {
                            option { value: "{spec.category}", "{spec.label}" }
                        }
                    }
                }
                label { class: "leg-form-label",
                    "Filter workflow items"
                    input {
                        class: "leg-input",
                        type: "text",
                        value: "{search_now}",
                        disabled: locked,
                        oninput: move |event| search_in.set(event.value()),
                    }
                }
                div { class: "leg-form-actions",
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        disabled: locked,
                        onclick: move |_| {
                            search_sub.set(search_in.read().clone());
                            page_no.set(1);
                            picked.set(None);
                            let mut g = groups;
                            g.restart();
                        },
                        "Filter"
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "leg-error", role: "alert", "{message}" }
                }
                if let Some(error) = &groups_error {
                    {fail_block(error, retry_groups)}
                }
                if groups_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if !groups_waiting && groups_error.is_none() && !group_rows.is_empty() {
                    h4 { class: "leg-h3", "{spec_label}" }
                    div { class: "leg-rows",
                        for row in group_rows.clone() {
                            button {
                                key: "{row.id}-{row.version}",
                                class: if picked_now.as_ref().is_some_and(|seen| seen.id == row.id) { "leg-row leg-row-active" } else { "leg-row" },
                                aria_pressed: if picked_now.as_ref().is_some_and(|seen| seen.id == row.id) { "true" } else { "false" },
                                type: "button",
                                onclick: move |_| {
                                    let values = spec_now
                                        .map(|spec| feature_values(spec, &row))
                                        .unwrap_or_default();
                                    picked.set(Some(row.clone()));
                                    update_values.set(values.clone());
                                    trans_values.set(values);
                                    trans_state.set(
                                        feature_next_states(&category.read().clone(), &row.state)
                                            .first()
                                            .map(|state| state.to_string())
                                            .unwrap_or_default(),
                                    );
                                    update_reason.set(String::new());
                                    trans_reason.set(String::new());
                                    validation.set(None);
                                },
                                span {
                                    span { class: "leg-row-title", "{row.title}" }
                                    span { class: "leg-row-sub", "{join_bits(&[&row.state, &row.owner_id])}" }
                                }
                                span { class: "leg-row-amount", "v{row.version}" }
                            }
                        }
                    }
                }
                if !groups_waiting && groups_error.is_none() && group_rows.is_empty() {
                    div { class: "leg-empty",
                        p { class: "leg-empty-title", "No {spec_label} yet" }
                        p { class: "leg-muted", "Workflow items you add to this record will appear here." }
                    }
                }
                if !groups_waiting && groups_error.is_none() {
                    div { class: "leg-pager",
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            disabled: page_now <= 1,
                            onclick: move |_| {
                                let now = page_no.read().clone();
                                page_no.set((now - 1).max(1));
                                picked.set(None);
                                let mut g = groups;
                                g.restart();
                            },
                            "Previous"
                        }
                        span { class: "leg-muted", "Page {page_now} · {group_total} total" }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            disabled: page_now * 50 >= group_total,
                            onclick: move |_| {
                                let now = page_no.read().clone();
                                page_no.set(now.saturating_add(1).min(10_000));
                                picked.set(None);
                                let mut g = groups;
                                g.restart();
                            },
                            "Next"
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this record, but your role cannot add or edit workflow items. {spec_label} decisions remain available only where you own the workflow item." }
                }
                if editable {
                    h4 { class: "leg-h3", "New {spec_label} item" }
                    label { class: "leg-form-label",
                        "Title"
                        input {
                            class: "leg-input",
                            type: "text",
                            value: "{create_title.read().clone()}",
                            disabled: locked,
                            oninput: move |event| create_title.set(event.value()),
                        }
                    }
                    label { class: "leg-form-label",
                        "Owner"
                        select {
                            class: "leg-input",
                            value: "{create_owner.read().clone()}",
                            disabled: locked,
                            onchange: move |event| create_owner.set(event.value()),
                            option { value: "", "Choose a record member" }
                            for member in members.clone() {
                                option { value: "{member}", "{member}" }
                            }
                        }
                    }
                    if members.is_empty() {
                        p { class: "leg-muted", "Grant explicit record access to the workflow owner first. Only record members can own a workflow item." }
                    }
                    label { class: "leg-form-label",
                        "Due date"
                        input {
                            class: "leg-input",
                            type: "date",
                            value: "{create_due.read().clone()}",
                            disabled: locked,
                            oninput: move |event| create_due.set(event.value()),
                        }
                    }
                    {feature_inputs(&spec_fields, &category_now, create_values, &documents, locked)}
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked || members.is_empty(),
                            onclick: move |_| {
                                let clean_title = checked_feature_title(&create_title.read().clone());
                                let clean_owner = checked_owner(&create_owner.read().clone());
                                let clean_due = create_due.read().clone().trim().to_owned();
                                let clean_data = spec_now.and_then(|spec| {
                                    checked_feature_data(
                                        &cat_create,
                                        &feature_map(spec, &create_values.read().clone()),
                                    )
                                });
                                match (clean_title, clean_owner, clean_data) {
                                    (Some(title), Some(owner), Some(data))
                                        if clean_due.is_empty()
                                            || valid_citation_date(&clean_due) =>
                                    {
                                        match &held_facts {
                                            None => validation.set(Some(
                                                "Check this record before trying again.".to_owned(),
                                            )),
                                            Some(facts) => {
                                                let candidate = FeatureIntent::Create {
                                                    title,
                                                    owner,
                                                    due: clean_due,
                                                    data,
                                                    expected_version: facts.version,
                                                    expected_state: facts.state.clone(),
                                                    key: String::new(),
                                                };
                                                let held_same = uncertain
                                                    && matches!(&held_intent, Some(held) if held.same_payload(&candidate));
                                                if held_same {
                                                    validation.set(None);
                                                    let mut s = submit;
                                                    s.restart();
                                                } else if uncertain && held_intent.is_some() {
                                                    validation.set(Some(
                                                        "Try again with the same workflow item, or refresh the record.".to_owned(),
                                                    ));
                                                } else {
                                                    match new_intent_nonce().and_then(|nonce| {
                                                        if let FeatureIntent::Create {
                                                            title,
                                                            owner,
                                                            due,
                                                            data,
                                                            expected_version,
                                                            ..
                                                        } = &candidate
                                                        {
                                                            feature_create_key(
                                                                &act_id_create,
                                                                *expected_version,
                                                                &cat_create,
                                                                title,
                                                                owner,
                                                                due,
                                                                data,
                                                                &nonce,
                                                            )
                                                        } else {
                                                            None
                                                        }
                                                    }) {
                                                        Some(key) => {
                                                            validation.set(None);
                                                            intent.set(Some(candidate.with_key(key)));
                                                            let mut s = submit;
                                                            s.restart();
                                                        }
                                                        None => validation.set(Some(
                                                            "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                        )),
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    _ => validation.set(Some(
                                        "Name the workflow with 3 to 200 characters, choose a record member as owner, use a valid due date, and complete the required workflow fields.".to_owned(),
                                    )),
                                }
                            },
                            if submitting { "Creating…" } else { "Create workflow item" }
                        }
                    }
                }
                if let Some(row) = &picked_now {
                    div { class: "leg-transition",
                        h4 { class: "leg-h3", "{row.title}" }
                        dl { class: "leg-fields",
                            div { class: "leg-field", dt { "State" } dd { "{row.state}" } }
                            div { class: "leg-field", dt { "Owner" } dd { "{row.owner_id}" } }
                            div { class: "leg-field", dt { "Due" } dd { "{picked_due}" } }
                            div { class: "leg-field", dt { "Version" } dd { "v{row.version}" } }
                            for field in &spec_fields {
                                div { class: "leg-field", key: "{field.key}",
                                    dt { "{field.label}" }
                                    dd { "{row.data.get(field.key).map(String::as_str).unwrap_or(missing_value)}" }
                                }
                            }
                        }
                        if editable && feature_editable_state(&row.state) {
                            h5 { class: "leg-h3", "Edit workflow details" }
                            {feature_inputs(&spec_fields, &cat_upd, update_values, &documents, locked)}
                            label { class: "leg-form-label",
                                "Change reason"
                                input {
                                    class: "leg-input",
                                    type: "text",
                                    value: "{update_reason.read().clone()}",
                                    disabled: locked,
                                    oninput: move |event| update_reason.set(event.value()),
                                }
                            }
                            div { class: "leg-form-actions",
                                button {
                                    class: "leg-btn",
                                    type: "button",
                                    disabled: locked,
                                    onclick: move |_| {
                                        let clean_reason = checked_reason(&update_reason.read().clone());
                                        let clean_data = spec_now.and_then(|spec| {
                                            checked_feature_data(
                                                &cat_upd,
                                                &feature_map(spec, &update_values.read().clone()),
                                            )
                                        });
                                        match (clean_reason, clean_data) {
                                            (Some(reason), Some(data)) => {
                                                match &held_facts_upd {
                                                    None => validation.set(Some(
                                                        "Check this record before trying again.".to_owned(),
                                                    )),
                                                    Some(facts) => {
                                                        let candidate = FeatureIntent::Update {
                                                            feature_id: picked_id_upd.clone(),
                                                            feature_version: picked_version,
                                                            data,
                                                            reason,
                                                            expected_version: facts.version,
                                                            expected_state: facts.state.clone(),
                                                            key: String::new(),
                                                        };
                                                        let held_same = uncertain
                                                            && matches!(&held_intent_upd, Some(held) if held.same_payload(&candidate));
                                                        if held_same {
                                                            validation.set(None);
                                                            let mut s = submit;
                                                            s.restart();
                                                        } else if uncertain && held_intent_upd.is_some() {
                                                            validation.set(Some(
                                                                "Try again with the same workflow change, or refresh the record.".to_owned(),
                                                            ));
                                                        } else {
                                                            match new_intent_nonce().and_then(|nonce| {
                                                                if let FeatureIntent::Update {
                                                                    feature_id,
                                                                    feature_version,
                                                                    data,
                                                                    reason,
                                                                    expected_version,
                                                                    ..
                                                                } = &candidate
                                                                {
                                                                    feature_update_key(
                                                                        &act_id_upd,
                                                                        *expected_version,
                                                                        &cat_upd,
                                                                        feature_id,
                                                                        *feature_version,
                                                                        data,
                                                                        reason,
                                                                        &nonce,
                                                                    )
                                                                } else {
                                                                    None
                                                                }
                                                            }) {
                                                                Some(key) => {
                                                                    validation.set(None);
                                                                    intent.set(Some(candidate.with_key(key)));
                                                                    let mut s = submit;
                                                                    s.restart();
                                                                }
                                                                None => validation.set(Some(
                                                                    "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                                )),
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            _ => validation.set(Some(
                                                "Complete the required workflow fields and record a change reason of 3 to 4000 characters.".to_owned(),
                                            )),
                                        }
                                    },
                                    if submitting { "Saving…" } else { "Save workflow details" }
                                }
                            }
                        }
                        if editable && !feature_editable_state(&row.state) {
                            p { class: "leg-muted", role: "status", "Return this workflow for changes before editing it." }
                        }
                        if can_decide && !next_now.is_empty() {
                            h5 { class: "leg-h3", "Apply workflow decision" }
                            label { class: "leg-form-label",
                                "Next state"
                                select {
                                    class: "leg-input",
                                    value: "{trans_target_now}",
                                    disabled: locked,
                                    onchange: move |event| trans_state.set(event.value()),
                                    for state in next_now.clone() {
                                        option { value: "{state}", "{state}" }
                                    }
                                }
                            }
                            if evidence_target {
                                p { class: "leg-muted", "Evidence is required for this decision." }
                            }
                            if independent_target {
                                p { class: "leg-muted", "Independent review: the person who created or last changed this item cannot approve it, and substantive fields cannot change with the decision." }
                            }
                            if !editable {
                                p { class: "leg-muted", "You can respond to this workflow item as its owner. The server checks that you are the assigned recipient before recording the decision." }
                            }
                            {feature_inputs(&spec_fields, &cat_tr, trans_values, &documents, locked)}
                            label { class: "leg-form-label",
                                "Decision reason"
                                input {
                                    class: "leg-input",
                                    type: "text",
                                    value: "{trans_reason.read().clone()}",
                                    disabled: locked,
                                    oninput: move |event| trans_reason.set(event.value()),
                                }
                            }
                            div { class: "leg-form-actions",
                                button {
                                    class: "leg-btn",
                                    type: "button",
                                    disabled: locked,
                                    onclick: move |_| {
                                        let clean_reason = checked_reason(&trans_reason.read().clone());
                                        let clean_state = trans_state.read().clone();
                                        let clean_data = spec_now.and_then(|spec| {
                                            checked_feature_data(
                                                &cat_tr,
                                                &feature_map(spec, &trans_values.read().clone()),
                                            )
                                        });
                                        let gate = match (&clean_data, spec_now) {
                                            (Some(data), Some(spec))
                                                if spec.evidence_states.contains(&clean_state.as_str())
                                                    && data.get("evidence").is_none_or(|value| value.is_empty()) =>
                                            {
                                                Some("Evidence is required for this decision.".to_owned())
                                            }
                                            (Some(data), Some(_))
                                                if cat_tr == "intake"
                                                    && clean_state == "responded"
                                                    && data.get("response").is_none_or(|value| value.is_empty()) =>
                                            {
                                                Some("A response is required.".to_owned())
                                            }
                                            (Some(data), Some(_)) if cat_tr == "privacy_case" => {
                                                privacy_decision_error(data, &clean_state).map(str::to_owned)
                                            }
                                            _ => None,
                                        };
                                        match (clean_reason, clean_data, gate) {
                                            (Some(reason), Some(data), None)
                                                if feature_next_states(&cat_tr, &picked_state)
                                                    .contains(&clean_state.as_str()) =>
                                            {
                                                match &held_facts_tr {
                                                    None => validation.set(Some(
                                                        "Check this record before trying again.".to_owned(),
                                                    )),
                                                    Some(facts) => {
                                                        let candidate = FeatureIntent::Transition {
                                                            feature_id: picked_id_tr.clone(),
                                                            feature_version: picked_version,
                                                            state: clean_state,
                                                            data,
                                                            reason,
                                                            expected_version: facts.version,
                                                            expected_state: facts.state.clone(),
                                                            key: String::new(),
                                                        };
                                                        let held_same = uncertain
                                                            && matches!(&held_intent_tr, Some(held) if held.same_payload(&candidate));
                                                        if held_same {
                                                            validation.set(None);
                                                            let mut s = submit;
                                                            s.restart();
                                                        } else if uncertain && held_intent_tr.is_some() {
                                                            validation.set(Some(
                                                                "Try again with the same workflow decision, or refresh the record.".to_owned(),
                                                            ));
                                                        } else {
                                                            match new_intent_nonce().and_then(|nonce| {
                                                                if let FeatureIntent::Transition {
                                                                    feature_id,
                                                                    feature_version,
                                                                    state,
                                                                    data,
                                                                    reason,
                                                                    expected_version,
                                                                    ..
                                                                } = &candidate
                                                                {
                                                                    feature_transition_key(
                                                                        &act_id_tr,
                                                                        *expected_version,
                                                                        &cat_tr,
                                                                        feature_id,
                                                                        *feature_version,
                                                                        state,
                                                                        data,
                                                                        reason,
                                                                        &nonce,
                                                                    )
                                                                } else {
                                                                    None
                                                                }
                                                            }) {
                                                                Some(key) => {
                                                                    validation.set(None);
                                                                    intent.set(Some(candidate.with_key(key)));
                                                                    let mut s = submit;
                                                                    s.restart();
                                                                }
                                                                None => validation.set(Some(
                                                                    "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                                )),
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            (_, _, Some(message)) => validation.set(Some(message)),
                                            _ => validation.set(Some(
                                                "Choose a valid next state, complete the required workflow fields, and record a decision reason of 3 to 4000 characters.".to_owned(),
                                            )),
                                        }
                                    },
                                    if submitting { "Applying…" } else { "Apply workflow decision" }
                                }
                            }
                        }
                        if !can_decide && !next_now.is_empty() {
                            p { class: "leg-muted", role: "status", "You can view this workflow item, but your role cannot record a decision on it." }
                        }
                    }
                }
            }
            if let Some(done) = &receipt {
                div { class: "leg-done", role: "status",
                    p { class: "leg-empty-title", "{done_label}" }
                    p { class: "leg-muted", "Your workflow change on {kind_name(&record.kind)} {done.id} was recorded (version {done.version}). Reload to review the updated record." }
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

fn activity_block(activity: &RecordActivity) -> Element {
    let empty = activity.documents.is_empty()
        && activity.comments.is_empty()
        && activity.links.is_empty()
        && activity.holds.is_empty()
        && activity.members.is_empty()
        && activity.shares.is_empty()
        && activity.events.is_empty();
    rsx! {
        div { class: "leg-transition", aria_label: "Record activity",
            h3 { class: "leg-h3", "Record activity" }
            if empty {
                p { class: "leg-muted", "No documents, comments, links, holds or events are recorded yet." }
            }
            if !activity.documents.is_empty() {
                div { class: "leg-rows",
                    for document in &activity.documents {
                        div { class: "leg-row", key: "{document.id}",
                            span {
                                span { class: "leg-row-title", "{document.name}" }
                                span { class: "leg-row-sub", "{join_bits(&[&document.created_by, &document.checksum])}" }
                            }
                            span { class: "leg-row-amount", "v{document.version}" }
                        }
                        if document.locked {
                            p { class: "leg-muted", "Locked version {document.version} · {document.name}" }
                        }
                    }
                }
            }
            if !activity.comments.is_empty() {
                div { class: "leg-rows",
                    for comment in &activity.comments {
                        div { class: "leg-row", key: "{comment.id}",
                            span {
                                span { class: "leg-row-title", "{comment.body}" }
                                span { class: "leg-row-sub", "{join_bits(&[&comment.created_by, &comment.visibility])}" }
                            }
                        }
                    }
                }
            }
            if !activity.links.is_empty() {
                div { class: "leg-rows",
                    for link in &activity.links {
                        div { class: "leg-row", key: "{link.target_id}",
                            span {
                                span { class: "leg-row-title", "{link.title}" }
                                span { class: "leg-row-sub", "{join_bits(&[&link.relation, &link.target_id])}" }
                            }
                        }
                    }
                }
            }
            if !activity.holds.is_empty() {
                div { class: "leg-rows",
                    for hold in &activity.holds {
                        div { class: "leg-row", key: "{hold.id}",
                            span {
                                span { class: "leg-row-title", "{hold.reason}" }
                                span { class: "leg-row-sub", "{hold.state}" }
                            }
                            span { class: "leg-row-amount", "{hold.id}" }
                        }
                    }
                }
            }
            if !activity.members.is_empty() {
                div { class: "leg-rows",
                    for member in &activity.members {
                        div { class: "leg-row", key: "{member.user_id}",
                            span {
                                span { class: "leg-row-title", "{member.user_id}" }
                            }
                            span { class: "leg-row-amount", "{member.access}" }
                        }
                    }
                }
            }
            if !activity.shares.is_empty() {
                div { class: "leg-rows",
                    for share in &activity.shares {
                        div { class: "leg-row", key: "{share.id}",
                            span {
                                span { class: "leg-row-title", "{share.email}" }
                                span { class: "leg-row-sub", "{share.document_id}" }
                            }
                            span { class: "leg-row-amount",
                                if share.revoked_at.is_some() { "Revoked" }
                                if share.revoked_at.is_none() { "Active" }
                            }
                        }
                    }
                }
            }
            if !activity.events.is_empty() {
                div { class: "leg-rows",
                    for event in &activity.events {
                        div { class: "leg-row", key: "{event.id}",
                            span {
                                span { class: "leg-row-title", "{event.action}" }
                                span { class: "leg-row-sub", "{join_bits(&[&event.actor_id, &event.note])}" }
                            }
                            span { class: "leg-row-amount", "v{event.version}" }
                        }
                    }
                }
            }
        }
    }
}

fn activity_for(
    value: Option<&Result<Option<RecordActivity>, LegalError>>,
    want: &str,
) -> Option<RecordActivity> {
    match value {
        Some(Ok(Some(act))) if act.id == want => Some(act.clone()),
        _ => None,
    }
}

fn record_actions(
    port: Arc<dyn LegalPort>,
    detail: LegalDetail,
    activity: Option<RecordActivity>,
    on_saved: Callback<()>,
) -> Element {
    rsx! {
        if let Some(act) = &activity {
            {activity_block(act)}
        }
        TransitionForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        RevisionForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        ConvertForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        TemplateForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        AssignForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        CommentForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        LinkForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        DocForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        HoldForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        HoldReleaseForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        MemberForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        ShareForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        HoldAckForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        RetentionForm {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            on_saved,
        }
        FeatureSection {
            port: FormPort(port.clone()),
            detail: detail.clone(),
            activity: activity.clone(),
            on_saved,
        }
        if detail.record.kind != "rule" {
            KnowledgeTextSection {
                port: FormPort(port.clone()),
                detail: detail.clone(),
                on_saved,
            }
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
                button {
                    class: "leg-toggle",
                    aria_pressed: if board_now == "mine" { "true" } else { "false" },
                    onclick: move |_| board.set("mine".to_owned()),
                    "My work"
                }
                button {
                    class: "leg-toggle",
                    aria_pressed: if board_now == "citations" { "true" } else { "false" },
                    onclick: move |_| board.set("citations".to_owned()),
                    "Citations"
                }
                button {
                    class: "leg-toggle",
                    aria_pressed: if board_now == "laws" { "true" } else { "false" },
                    onclick: move |_| board.set("laws".to_owned()),
                    "Laws"
                }
                button {
                    class: "leg-toggle",
                    aria_pressed: if board_now == "reports" { "true" } else { "false" },
                    onclick: move |_| board.set("reports".to_owned()),
                    "Reports"
                }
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
                None if board_now == "mine" => rsx! {
                    div { class: "leg-tools",
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| board.set(String::new()),
                            "Back to Legal home"
                        }
                    }
                    { MineList(port.clone(), holding_slug.clone()) }
                },
                None if board_now == "citations" => rsx! {
                    div { class: "leg-tools",
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| board.set(String::new()),
                            "Back to Legal home"
                        }
                    }
                    { CitationList(port.clone(), holding_slug.clone()) }
                },
                None if board_now == "laws" => rsx! {
                    div { class: "leg-tools",
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| board.set(String::new()),
                            "Back to Legal home"
                        }
                    }
                    { LawsList(port.clone(), holding_slug.clone()) }
                },
                None if board_now == "reports" => rsx! {
                    div { class: "leg-tools",
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| board.set(String::new()),
                            "Back to Legal home"
                        }
                    }
                    { ReportsList(port.clone(), holding_slug.clone()) }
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
    let activity_port = port.clone();
    let activity_want = id.clone();
    let activity = use_resource(move || {
        let p = activity_port.clone();
        let want = activity_want.clone();
        async move { p.activity_kind(kind, &want).await }
    });
    let got = record.read();
    let got_activity = activity.read();
    let activity_now = activity_for((*got_activity).as_ref(), &id);
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut a = activity;
        a.restart();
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
                        {record_actions(port.clone(), detail.clone(), activity_now.clone(), refresh_record)}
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
    let third = port.clone();
    let activity = use_resource(move || {
        let p = third.clone();
        async move {
            match picked.read().clone() {
                Some(id) => p.activity_kind(kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let mut show_create = use_signal(|| false);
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
    let got_activity = activity.read();
    let activity_now = match &want {
        Some(id) => activity_for((*got_activity).as_ref(), id),
        None => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut a = activity;
        a.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut a = activity;
        a.restart();
    });
    let show_create_now = show_create.read().clone();
    let created_record = Callback::new(move |id: String| {
        show_create.set(false);
        picked.set(Some(id));
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut a = activity;
        a.restart();
    });
    let ready = !waiting && list_error.is_none();
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "leg-card", aria_label: "Legal {title}",
                h2 { class: "leg-h2", "{title}" }
                div { class: "leg-tools", role: "group", aria_label: "Create a {name}",
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        aria_pressed: if show_create_now { "true" } else { "false" },
                        onclick: move |_| {
                            let now = show_create.read().clone();
                            show_create.set(!now);
                        },
                        "New {name}…"
                    }
                }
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
            if show_create_now {
                section { class: "leg-card", aria_label: "Create {name}",
                    CreateForm {
                        port: FormPort(port.clone()),
                        kind,
                        on_saved: created_record,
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
                            {record_actions(port.clone(), detail.clone(), activity_now.clone(), refresh_all)}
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
    let fifth = port.clone();
    let activity = use_resource(move || {
        let p = fifth.clone();
        async move {
            match picked.read().clone() {
                Some((kind, id)) => p.activity_kind(&kind, &id).await,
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
    let got_activity = activity.read();
    let activity_now = match &want {
        Some((_, id)) => activity_for((*got_activity).as_ref(), id),
        None => None,
    };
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
        let mut a = activity;
        a.restart();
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
        let mut a = activity;
        a.restart();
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
                            {record_actions(port.clone(), detail.clone(), activity_now.clone(), refresh_all)}
                        },
                        View::Ready(None) => not_found(&detail_missing),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn MineList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let mut board = use_signal(|| "request".to_owned());
    let mut page_no = use_signal(|| 1i64);
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let page = page_no.read().clone();
            match board_kind(&board.read().clone()) {
                Some(kind) => p.list_mine(kind, page).await,
                None => Err(LegalError::Invalid(
                    "choose a current Legal record type".to_owned(),
                )),
            }
        }
    });
    let mut picked = use_signal(|| None::<(String, String)>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some((kind, id)) => p.get_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let activity = use_resource(move || {
        let p = third.clone();
        async move {
            match picked.read().clone() {
                Some((kind, id)) => p.activity_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let board_now = board.read().clone();
    let got = list.read();
    let (rows, list_error, total, shown, more) = match view((*got).as_ref()) {
        View::Ready(page) => (
            page.items.clone(),
            None,
            page.total,
            page.page,
            page.has_more,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), 0, page_no.read().clone(), false),
        View::Wait => (Vec::new(), None, 0, page_no.read().clone(), false),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_activity = activity.read();
    let activity_now = match &want {
        Some((_, id)) => activity_for((*got_activity).as_ref(), id),
        None => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut a = activity;
        a.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut a = activity;
        a.restart();
    });
    let ready = !waiting && list_error.is_none();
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
            {head("My legal work", &holding_slug)}
            section { class: "leg-card", aria_label: "My legal work",
                h2 { class: "leg-h2", "My legal work" }
                p { class: "leg-muted", "Legal records assigned to you, by kind. Choose a kind, then page through your work." }
                div { class: "leg-tools", role: "group", aria_label: "My legal work by kind",
                    for kind in KINDS {
                        button {
                            key: "{kind}",
                            class: "leg-toggle",
                            aria_pressed: if board_now == kind { "true" } else { "false" },
                            onclick: move |_| {
                                board.set(kind.to_owned());
                                page_no.set(1);
                                picked.set(None);
                            },
                            "{kind_title(kind)}"
                        }
                    }
                }
                if waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if ready && rows.is_empty() {
                    div { class: "leg-empty",
                        p { class: "leg-empty-title", "No legal work assigned to you yet" }
                        p { class: "leg-muted", "Legal records assigned to you will appear here." }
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
            if want.is_some() {
                section { class: "leg-card", aria_label: "{detail_name} record",
                    h2 { class: "leg-h2", "{detail_name} {detail_id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {detail_block(detail)}
                            {record_actions(port.clone(), detail.clone(), activity_now.clone(), refresh_all)}
                        },
                        View::Ready(None) => not_found(&detail_missing),
                    }
                }
            }
        }
    }
}

fn citation_block(citation: &LegalCitation) -> Element {
    let kind_label = if citation.kind == "law" { "Law" } else { "Document" };
    let document_label = if citation.name.is_empty() {
        citation.document_id.clone()
    } else {
        citation.name.clone()
    };
    rsx! {
        dl { class: "leg-fields",
            div { class: "leg-field", dt { "Title" } dd { "{citation.title}" } }
            div { class: "leg-field", dt { "Source record" } dd { "{citation.item_id}" } }
            div { class: "leg-field", dt { "Source kind" } dd { "{kind_label}" } }
            div { class: "leg-field", dt { "Document" } dd { "{document_label}" } }
            div { class: "leg-field", dt { "Immutable version" } dd { "{citation.version}" } }
            if let Some(page) = citation.page {
                div { class: "leg-field", dt { "Page" } dd { "{page}" } }
            }
            if !citation.section.is_empty() {
                div { class: "leg-field", dt { "Section" } dd { "{citation.section}" } }
            }
            if !citation.revision_label.is_empty() {
                div { class: "leg-field", dt { "Law revision" } dd { "{citation.revision_label}" } }
                div { class: "leg-field", dt { "Published" } dd { "{citation.published_on}" } }
                div { class: "leg-field", dt { "Effective" } dd { "{citation.effective_from}" } }
                if let Some(until) = &citation.effective_until {
                    div { class: "leg-field", dt { "Effective until" } dd { "{until}" } }
                }
                div { class: "leg-field", dt { "Applicable as of" } dd { "{citation.as_of}" } }
            }
        }
        blockquote { "{citation.text}" }
        p { class: "leg-muted", "{citation.notice}" }
        if !citation.original_url.is_empty() {
            p {
                a { href: "{citation.original_url}", "Official publication" }
            }
        }
        details {
            summary { "Source integrity" }
            p { class: "leg-muted", "SHA-256 {citation.checksum}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn CitationRecord(port: Arc<dyn LegalPort>, holding_slug: String, source_id: String) -> Element {
    let first = port.clone();
    let want = source_id.clone();
    let citation = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_citation(&want, "").await }
    });
    let got = citation.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = citation;
        r.restart();
    });
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Citation", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal citation",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(citation)) => rsx! { {citation_block(citation)} },
                    View::Ready(None) => not_found("Citation not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CitationList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let mut source = use_signal(String::new);
    let mut as_of = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut picked = use_signal(|| None::<(String, String)>);
    let first = port.clone();
    let citation = use_resource(move || {
        let p = first.clone();
        async move {
            match picked.read().clone() {
                Some((source_id, as_of)) => p.get_citation(&source_id, &as_of).await,
                None => Ok(None),
            }
        }
    });
    let got = citation.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = citation;
        r.restart();
    });
    let want = picked.read().clone();
    let source_now = source.read().clone();
    let as_of_now = as_of.read().clone();
    let validation_now = validation.read().clone();
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Citations", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal citations",
                h2 { class: "leg-h2", "Citations" }
                p { class: "leg-muted", "Open a reviewed passage or a law source by its citation source ID. Law sources may fix the date they apply as of." }
                label { class: "leg-form-label",
                    "Citation source"
                    input {
                        class: "leg-input",
                        type: "text",
                        value: "{source_now}",
                        oninput: move |event| source.set(event.value()),
                    }
                }
                label { class: "leg-form-label",
                    "Applicable as of (law sources)"
                    input {
                        class: "leg-input",
                        type: "text",
                        value: "{as_of_now}",
                        placeholder: "YYYY-MM-DD",
                        oninput: move |event| as_of.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "leg-error", role: "alert", "{message}" }
                }
                div { class: "leg-form-actions",
                    button {
                        class: "leg-btn",
                        type: "button",
                        onclick: move |_| {
                            match checked_source(&source.read().clone()) {
                                None => validation.set(Some(
                                    "Choose a current Legal citation source.".to_owned(),
                                )),
                                Some(clean_source) => {
                                    let clean_as_of = as_of.read().clone();
                                    let clean_as_of = clean_as_of.trim().to_owned();
                                    if !clean_as_of.is_empty() && !valid_citation_date(&clean_as_of) {
                                        validation.set(Some(
                                            "Use a Gregorian date in YYYY-MM-DD form.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        picked.set(Some((clean_source, clean_as_of)));
                                        let mut r = citation;
                                        r.restart();
                                    }
                                }
                            }
                        },
                        "Open citation"
                    }
                }
                if want.is_some() {
                    match view((*got).as_ref()) {
                        View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(Some(citation)) => rsx! { {citation_block(citation)} },
                        View::Ready(None) => not_found("Citation not found"),
                    }
                }
            }
        }
    }
}

fn knowledge_block(source: &LegalKnowledgeSource) -> Element {
    let kind_label = if source.kind == "law" { "Law" } else { "Reviewed document" };
    let document_label = if source.name.is_empty() {
        if source.revision_label.is_empty() {
            "Official source".to_owned()
        } else {
            source.revision_label.clone()
        }
    } else {
        source.name.clone()
    };
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Title" } dd { "{source.title}" } }
                div { class: "leg-field", dt { "Source kind" } dd { "{kind_label}" } }
                div { class: "leg-field", dt { "Document" } dd { "{document_label}" } }
                div { class: "leg-field", dt { "Immutable version" } dd { "v{source.version}" } }
                if let Some(page) = source.page {
                    div { class: "leg-field", dt { "Page" } dd { "{page}" } }
                }
                if !source.section.is_empty() {
                    div { class: "leg-field", dt { "Section" } dd { "{source.section}" } }
                }
                if !source.effective_from.is_empty() {
                    div { class: "leg-field", dt { "Effective" } dd { "{source.effective_from}" } }
                }
                div { class: "leg-field", dt { "Citation source" } dd { "{source.source_id}" } }
            }
            blockquote { "{source.excerpt}" }
            p { class: "leg-muted", "{source.document_id} · SHA-256 {source.checksum}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn KnowledgeList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let mut query = use_signal(String::new);
    let mut as_of = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut submitted = use_signal(|| None::<(String, String)>);
    let first = port.clone();
    let found = use_resource(move || {
        let p = first.clone();
        async move {
            match submitted.read().clone() {
                Some((want_query, want_as_of)) => {
                    p.search_knowledge(&want_query, &want_as_of).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got = found.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = found;
        r.restart();
    });
    let want = submitted.read().clone();
    let query_now = query.read().clone();
    let as_of_now = as_of.read().clone();
    let validation_now = validation.read().clone();
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Knowledge", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal knowledge",
                h2 { class: "leg-h2", "Knowledge" }
                p { class: "leg-muted", "Search reviewed documents and official laws by clause, document, or topic. Review each cited immutable version before relying on its text." }
                label { class: "leg-form-label",
                    "Search term"
                    input {
                        class: "leg-input",
                        type: "text",
                        value: "{query_now}",
                        placeholder: "Search clauses, documents or a legal topic…",
                        oninput: move |event| query.set(event.value()),
                    }
                }
                label { class: "leg-form-label",
                    "Applicable as of (Gregorian)"
                    input {
                        class: "leg-input",
                        type: "text",
                        value: "{as_of_now}",
                        placeholder: "YYYY-MM-DD",
                        oninput: move |event| as_of.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "leg-error", role: "alert", "{message}" }
                }
                div { class: "leg-form-actions",
                    button {
                        class: "leg-btn",
                        type: "button",
                        onclick: move |_| {
                            match checked_knowledge_query(&query.read().clone()) {
                                None => validation.set(Some(
                                    "Search for Legal knowledge with 2 to 200 characters.".to_owned(),
                                )),
                                Some(clean_query) => {
                                    let clean_as_of =
                                        as_of.read().clone().trim().to_owned();
                                    if !clean_as_of.is_empty()
                                        && !valid_citation_date(&clean_as_of)
                                    {
                                        validation.set(Some(
                                            "Use a Gregorian date in YYYY-MM-DD form.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        submitted.set(Some((clean_query, clean_as_of)));
                                        let mut r = found;
                                        r.restart();
                                    }
                                }
                            }
                        },
                        "Search documents and laws"
                    }
                }
                if want.is_some() {
                    match view((*got).as_ref()) {
                        View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(Some(result)) => rsx! {
                            p { class: "leg-muted", "{result.notice}" }
                            if result.sources.is_empty() && result.authored_items.is_empty() {
                                div { class: "leg-empty",
                                    p { class: "leg-empty-title", "No matching sources" }
                                    p { class: "leg-muted", "No accessible reviewed source matched your search." }
                                }
                            }
                            div { class: "leg-rows",
                                for source in result.sources.clone() {
                                    {knowledge_block(&source)}
                                }
                            }
                            if !result.authored_items.is_empty() {
                                h3 { class: "leg-h2", "Authored items" }
                                div { class: "leg-rows",
                                    for source in result.authored_items.clone() {
                                        {knowledge_block(&source)}
                                    }
                                }
                            }
                        },
                        View::Ready(None) => rsx! {},
                    }
                }
            }
        }
    }
}

fn law_source_block(source: &LawSource) -> Element {
    let rule_label = if source.record_title.is_empty() {
        source.rule_id.clone()
    } else {
        source.record_title.clone()
    };
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Title" } dd { "{source.title}" } }
                div { class: "leg-field", dt { "Jurisdiction rule" } dd { "{rule_label}" } }
                div { class: "leg-field", dt { "State" } dd { "{source.state}" } }
                div { class: "leg-field", dt { "Immutable version" } dd { "v{source.version}" } }
            }
            a { href: "{source.source_url}", target: "_blank", rel: "noreferrer", "Official source" }
        }
    }
}

fn law_revision_block(revision: &LawRevision) -> Element {
    let label = if revision.revision_label.is_empty() {
        revision.id.clone()
    } else {
        revision.revision_label.clone()
    };
    let rule_label = if revision.record_title.is_empty() {
        revision.rule_id.clone()
    } else {
        revision.record_title.clone()
    };
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Revision" } dd { "{label}" } }
                div { class: "leg-field", dt { "Jurisdiction rule" } dd { "{rule_label}" } }
                div { class: "leg-field", dt { "State" } dd { "{revision.state}" } }
                div { class: "leg-field", dt { "Published" } dd { "{revision.published_on}" } }
                div { class: "leg-field", dt { "Effective from" } dd { "{revision.effective_from}" } }
                if let Some(until) = &revision.effective_until {
                    div { class: "leg-field", dt { "Effective until" } dd { "{until}" } }
                }
                div { class: "leg-field", dt { "Immutable version" } dd { "v{revision.version}" } }
            }
            p { class: "leg-muted", "{revision.source_id} · {revision.document_id}" }
        }
    }
}

fn law_applicability_block(entry: &LawApplicability) -> Element {
    let applies_label = if entry.applies { "Applies" } else { "Does not apply" };
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Applicability" } dd { "{applies_label}" } }
                div { class: "leg-field", dt { "Basis" } dd { "{entry.basis}" } }
                div { class: "leg-field", dt { "State" } dd { "{entry.state}" } }
                div { class: "leg-field", dt { "Immutable version" } dd { "v{entry.version}" } }
            }
            p { class: "leg-muted", "{entry.revision_id}" }
        }
    }
}

fn law_check_block(check: &LawCheck) -> Element {
    let rule_label = if check.record_title.is_empty() {
        check.rule_id.clone()
    } else {
        check.record_title.clone()
    };
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Jurisdiction rule" } dd { "{rule_label}" } }
                div { class: "leg-field", dt { "State" } dd { "{check.state}" } }
                div { class: "leg-field", dt { "Check date" } dd { "{check.check_date}" } }
                div { class: "leg-field", dt { "Attempts" } dd { "{check.attempts}" } }
            }
            if let Some(message) = &check.error {
                p { class: "leg-error", role: "alert", "{message}" }
            }
            p { class: "leg-muted", "{check.source_id}" }
        }
    }
}

fn law_impact_block(impact: &LawImpact) -> Element {
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Title" } dd { "{impact.title}" } }
                div { class: "leg-field", dt { "State" } dd { "{impact.state}" } }
                if !impact.due_date.is_empty() {
                    div { class: "leg-field", dt { "Due" } dd { "{impact.due_date}" } }
                }
                div { class: "leg-field", dt { "Immutable version" } dd { "v{impact.version}" } }
            }
            p { class: "leg-muted", "{impact.item_id}" }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LawSourceRequest {
    rule_id: String,
    title: String,
    source_url: String,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn LawSourceForm(port: FormPort, rule: LegalRecord, on_saved: Callback<()>) -> Element {
    law_source_form(port.0, rule, on_saved)
}

fn law_source_form(port: Arc<dyn LegalPort>, rule: LegalRecord, on_saved: Callback<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut title = use_signal(String::new);
    let mut source_url = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<LawSourceRequest>);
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
                    p.register_law_source_exact(
                        &request.rule_id,
                        &request.title,
                        &request.source_url,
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
    let record = rule.clone();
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
            if request.rule_id == record.id
                && done.id == record.id
                && done.state == "pending"
                && done.evidence_id == request.key
                && request.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(request)) if request.rule_id == record.id => {
            (None, Some(error.clone()))
        }
        _ => (None, None),
    };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.rule_id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let open_now = open.read().clone();
    let title_now = title.read().clone();
    let source_url_now = source_url.read().clone();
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
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want_facts.set(Some(("rule".to_owned(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        title.set(String::new());
        source_url.set(String::new());
        reason.set(String::new());
        want_facts.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let open_id = record.id.clone();
    let submit_id = record.id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let locked = submitting || uncertain;
    rsx! {
        div { class: "leg-transition", aria_label: "Register an official law source",
            h3 { class: "leg-h3", "Register an official source" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Registering a source records its official URL for {record.title}. Your role must include Legal manage permission, and the server checks it again when the source is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want_facts.set(Some(("rule".to_owned(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Register an official source…"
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
                        p { class: "leg-muted", role: "status", "This rule is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload laws"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this rule before registering a source." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this rule"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload laws"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this rule, but your role cannot register a law source for it." }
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
                                    "Reload laws"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Source title"
                        input {
                            class: "leg-input",
                            value: "{title_now}",
                            disabled: locked,
                            oninput: move |event| title.set(event.value()),
                        }
                    }
                    label { class: "leg-form-label",
                        "Official HTTPS URL"
                        input {
                            class: "leg-input",
                            type: "url",
                            value: "{source_url_now}",
                            disabled: locked,
                            oninput: move |event| source_url.set(event.value()),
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
                    p { class: "leg-muted", "Use an official Thai government HTTPS source without credentials, a port or a fragment. The source stays pending independent review." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let clean_title = checked_source_title(&title.read().clone());
                                let clean_url = checked_official_url(&source_url.read().clone());
                                let clean_reason = checked_reason(&reason.read().clone());
                                let held_same = uncertain && matches!(&held_intent, Some(held)
                                    if clean_title.as_ref() == Some(&held.title)
                                        && clean_url.as_ref() == Some(&held.source_url)
                                        && clean_reason.as_ref() == Some(&held.reason));
                                match (clean_title, clean_url, clean_reason) {
                                    (None, _, _) => validation.set(Some(
                                        "Name the official source in 3 to 300 characters.".to_owned(),
                                    )),
                                    (_, None, _) => validation.set(Some(
                                        "Use an official Thai government HTTPS source without credentials, a port or a fragment.".to_owned(),
                                    )),
                                    (_, _, None) => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000).".to_owned(),
                                    )),
                                    (Some(clean_title), Some(clean_url), Some(clean_reason)) => {
                                        if uncertain && !held_same {
                                            validation.set(Some(
                                                "Try again with the same details, or reload the laws.".to_owned(),
                                            ));
                                        } else {
                                            match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this rule before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_fresh = matches!(&held_intent, Some(held)
                                                        if held.expected_version == facts.version
                                                            && held.expected_state == facts.state
                                                            && facts.can_edit);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this rule before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            law_source_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &clean_title,
                                                                &clean_url,
                                                                &clean_reason,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(LawSourceRequest {
                                                                    rule_id: submit_id.clone(),
                                                                    title: clean_title,
                                                                    source_url: clean_url,
                                                                    reason: clean_reason,
                                                                    expected_version: facts.version,
                                                                    expected_state: facts.state.clone(),
                                                                    key,
                                                                }));
                                                                let mut s = submit;
                                                                s.restart();
                                                            }
                                                            None => validation.set(Some(
                                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                            )),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            if submitting { "Registering…" } else { "Register source" }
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
                    p { class: "leg-empty-title", "Official source registered" }
                    p { class: "leg-muted", "Source {done.evidence_id} was registered for {record.title} (version {done.version}) and is pending review. Reload to review the updated corpus." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload laws"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChunkDraft {
    page: String,
    section: String,
    text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LawImportRequest {
    rule_id: String,
    import: LawRevisionImport,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn LawImportForm(
    port: FormPort,
    rule: LegalRecord,
    sources: Vec<LawSource>,
    on_saved: Callback<()>,
) -> Element {
    law_import_form(port.0, rule, sources, on_saved)
}

fn law_import_form(
    port: Arc<dyn LegalPort>,
    rule: LegalRecord,
    sources: Vec<LawSource>,
    on_saved: Callback<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut source_id = use_signal(String::new);
    let mut document_id = use_signal(String::new);
    let mut method = use_signal(|| "manual".to_owned());
    let mut inspection = use_signal(String::new);
    let mut label = use_signal(String::new);
    let mut published = use_signal(String::new);
    let mut eff_from = use_signal(String::new);
    let mut eff_until = use_signal(String::new);
    let mut chunks = use_signal(|| {
        vec![ChunkDraft {
            page: String::new(),
            section: String::new(),
            text: String::new(),
        }]
    });
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<LawImportRequest>);
    let mut want = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want.read().clone() {
                Some((kind, id)) => p.facts_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let act_port = port.clone();
    let act_want = rule.id.clone();
    let activity = use_resource(move || {
        let p = act_port.clone();
        let want_id = act_want.clone();
        async move { p.activity_kind("rule", &want_id).await }
    });
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p
                    .import_law_revision_exact(
                        &request.rule_id,
                        &request.import,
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
    let record = rule.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_act = activity.read();
    let documents = match (*got_act).as_ref() {
        Some(Ok(Some(act))) if act.id == record.id => act.documents.clone(),
        _ => Vec::new(),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error): (Option<LawReceipt>, Option<LegalError>) =
        match ((*got_submit).as_ref(), intent_now.as_ref()) {
            (Some(Ok(Some(done))), Some(request))
                if request.rule_id == record.id
                    && done.id == record.id
                    && done.state == "pending"
                    && done.evidence_id == request.key
                    && request.expected_version.checked_add(1) == Some(done.version) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Err(error)), Some(request)) if request.rule_id == record.id => {
                (None, Some(error.clone()))
            }
            _ => (None, None),
        };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.rule_id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let locked = submitting || uncertain;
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
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        want.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want.set(Some(("rule".to_owned(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let open_id = record.id.clone();
    let submit_id = record.id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let held_sources = sources.clone();
    let held_documents = documents.clone();
    let source_now = source_id.read().clone();
    let document_now = document_id.read().clone();
    let method_now = method.read().clone();
    let inspection_now = inspection.read().clone();
    let label_now = label.read().clone();
    let published_now = published.read().clone();
    let eff_from_now = eff_from.read().clone();
    let eff_until_now = eff_until.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let chunks_now = chunks.read().clone();
    let open_now = open.read().clone();
    let can_import = !sources.is_empty() && !documents.is_empty();
    rsx! {
        div { class: "leg-transition", aria_label: "Import a law revision",
            h3 { class: "leg-h3", "Import a law revision" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Importing a revision saves transcribed passages from an official original on {record.title} for independent review. Your role must include Legal edit permission, and the server checks it again when the revision is saved." }
                if !can_import {
                    p { class: "leg-muted", role: "status", "Register an official source and attach its original to this rule before importing a revision." }
                }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    disabled: !can_import,
                    onclick: move |_| {
                        want.set(Some(("rule".to_owned(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Import a law revision…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
                    div {
                        p { class: "leg-muted", role: "status", "This rule is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload laws"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this rule before importing a revision." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this rule"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload laws"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this rule, but your role cannot import a law revision for it." }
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
                                    "Reload laws"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Registered official source"
                        select {
                            class: "leg-input",
                            value: "{source_now}",
                            disabled: locked,
                            onchange: move |event| source_id.set(event.value()),
                            option { value: "", "Choose a registered source" }
                            for source in held_sources.clone() {
                                option { value: "{source.id}", "{source.title}" }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Immutable official original"
                        select {
                            class: "leg-input",
                            value: "{document_now}",
                            disabled: locked,
                            onchange: move |event| document_id.set(event.value()),
                            option { value: "", "Choose an attached original" }
                            for document in held_documents.clone() {
                                option { value: "{document.id}", "{document.name} · v{document.version}" }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Revision label"
                        input {
                            class: "leg-input",
                            value: "{label_now}",
                            disabled: locked,
                            oninput: move |event| label.set(event.value()),
                        }
                    }
                    label { class: "leg-form-label",
                        "Published on"
                        input {
                            class: "leg-input",
                            type: "date",
                            value: "{published_now}",
                            disabled: locked,
                            oninput: move |event| published.set(event.value()),
                        }
                    }
                    label { class: "leg-form-label",
                        "Effective from"
                        input {
                            class: "leg-input",
                            type: "date",
                            value: "{eff_from_now}",
                            disabled: locked,
                            oninput: move |event| eff_from.set(event.value()),
                        }
                    }
                    label { class: "leg-form-label",
                        "Effective until (exclusive, optional)"
                        input {
                            class: "leg-input",
                            type: "date",
                            value: "{eff_until_now}",
                            disabled: locked,
                            oninput: move |event| eff_until.set(event.value()),
                        }
                    }
                    label { class: "leg-form-label",
                        "Text extraction"
                        select {
                            class: "leg-input",
                            value: "{method_now}",
                            disabled: locked,
                            onchange: move |event| method.set(event.value()),
                            option { value: "manual", "Manual transcription checked against original" }
                            option { value: "ocr", "OCR inspection of this original" }
                        }
                    }
                    if method_now == "ocr" {
                        label { class: "leg-form-label",
                            "OCR inspection reference"
                            input {
                                class: "leg-input",
                                value: "{inspection_now}",
                                disabled: locked,
                                oninput: move |event| inspection.set(event.value()),
                            }
                        }
                    }
                    for (index, draft) in chunks_now.iter().enumerate() {
                        div { class: "leg-fields",
                            label { class: "leg-form-label",
                                "Passage {index + 1} page"
                                input {
                                    class: "leg-input",
                                    type: "number",
                                    value: "{draft.page}",
                                    disabled: locked,
                                    oninput: {
                                        let index = index;
                                        move |event: FormEvent| {
                                            let value = event.value();
                                            let mut all = chunks.read().clone();
                                            if let Some(item) = all.get_mut(index) {
                                                item.page = value;
                                            }
                                            chunks.set(all);
                                        }
                                    },
                                }
                            }
                            label { class: "leg-form-label",
                                "Passage {index + 1} section or provision"
                                input {
                                    class: "leg-input",
                                    value: "{draft.section}",
                                    disabled: locked,
                                    oninput: {
                                        let index = index;
                                        move |event: FormEvent| {
                                            let value = event.value();
                                            let mut all = chunks.read().clone();
                                            if let Some(item) = all.get_mut(index) {
                                                item.section = value;
                                            }
                                            chunks.set(all);
                                        }
                                    },
                                }
                            }
                            label { class: "leg-form-label",
                                "Passage {index + 1} text from the official original"
                                textarea {
                                    class: "leg-input",
                                    rows: 4,
                                    value: "{draft.text}",
                                    disabled: locked,
                                    oninput: {
                                        let index = index;
                                        move |event: FormEvent| {
                                            let value = event.value();
                                            let mut all = chunks.read().clone();
                                            if let Some(item) = all.get_mut(index) {
                                                item.text = value;
                                            }
                                            chunks.set(all);
                                        }
                                    },
                                }
                            }
                            if chunks_now.len() > 1 {
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    disabled: locked,
                                    onclick: {
                                        let index = index;
                                        move |_| {
                                            let mut all = chunks.read().clone();
                                            if index < all.len() {
                                                all.remove(index);
                                            }
                                            chunks.set(all);
                                        }
                                    },
                                    "Remove passage {index + 1}"
                                }
                            }
                        }
                    }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        disabled: locked || chunks_now.len() >= 300,
                        onclick: move |_| {
                            let mut all = chunks.read().clone();
                            if all.len() < 300 {
                                all.push(ChunkDraft {
                                    page: String::new(),
                                    section: String::new(),
                                    text: String::new(),
                                });
                            }
                            chunks.set(all);
                        },
                        "Add source passage"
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
                    p { class: "leg-muted", "Each passage is 1 to 12000 characters, up to 300 passages and 200000 characters in total. The revision stays pending independent review." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let drafts = chunks.read().clone();
                                let mut built: Vec<LawChunk> = Vec::new();
                                let mut pages_ok = true;
                                for draft in &drafts {
                                    match draft.page.trim().parse::<i64>() {
                                        Ok(page) => built.push(LawChunk {
                                            page,
                                            page_mapping: true,
                                            section: draft.section.clone(),
                                            text: draft.text.clone(),
                                        }),
                                        Err(_) => pages_ok = false,
                                    }
                                }
                                let until_raw = eff_until.read().clone();
                                let inspection_raw = inspection.read().clone();
                                let candidate = LawRevisionImport {
                                    source_id: source_id.read().clone(),
                                    document_id: document_id.read().clone(),
                                    extraction_method: method.read().clone(),
                                    inspection_id: if inspection_raw.trim().is_empty() {
                                        None
                                    } else {
                                        Some(inspection_raw)
                                    },
                                    revision_label: label.read().clone(),
                                    published_on: published.read().clone(),
                                    effective_from: eff_from.read().clone(),
                                    effective_until: if until_raw.trim().is_empty() {
                                        None
                                    } else {
                                        Some(until_raw)
                                    },
                                    chunks: built,
                                    reason: reason.read().clone(),
                                };
                                let clean = if pages_ok {
                                    checked_law_import(&candidate)
                                } else {
                                    None
                                };
                                let held_same = uncertain
                                    && matches!(&held_intent, Some(held) if clean.as_ref() == Some(&held.import));
                                match clean {
                                    None => validation.set(Some(
                                        "Check the registered source, original, label, dates, extraction and every passage text, then try again.".to_owned(),
                                    )),
                                    Some(clean) => {
                                        if uncertain && !held_same {
                                            validation.set(Some(
                                                "Try again with the same details, or reload the laws.".to_owned(),
                                            ));
                                        } else {
                                            match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this rule before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_fresh = matches!(&held_intent, Some(held)
                                                        if held.expected_version == facts.version
                                                            && held.expected_state == facts.state
                                                            && facts.can_edit);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this rule before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            law_revision_import_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &clean,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(LawImportRequest {
                                                                    rule_id: submit_id.clone(),
                                                                    import: clean,
                                                                    expected_version: facts.version,
                                                                    expected_state: facts.state.clone(),
                                                                    key,
                                                                }));
                                                                let mut s = submit;
                                                                s.restart();
                                                            }
                                                            None => validation.set(Some(
                                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                            )),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            if submitting { "Importing…" } else { "Import revision" }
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
                    p { class: "leg-empty-title", "Law revision imported" }
                    p { class: "leg-muted", "Revision {done.evidence_id} was imported for {record.title} (version {done.version}) and is pending independent review. Reload to review the updated corpus." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload laws"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LawApproveRequest {
    rule_id: String,
    revision_id: String,
    revision_version: i64,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn LawRevisionApproveForm(
    port: FormPort,
    rule: LegalRecord,
    revision: LawRevision,
    on_saved: Callback<()>,
) -> Element {
    law_revision_approve_form(port.0, rule, revision, on_saved)
}

fn law_revision_approve_form(
    port: Arc<dyn LegalPort>,
    rule: LegalRecord,
    revision: LawRevision,
    on_saved: Callback<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut original = use_signal(|| false);
    let mut dates = use_signal(|| false);
    let mut text = use_signal(|| false);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<LawApproveRequest>);
    let mut want = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want.read().clone() {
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
                    .approve_law_revision_exact(
                        &request.rule_id,
                        &request.revision_id,
                        request.revision_version,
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
    let record = rule.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error): (Option<LawReceipt>, Option<LegalError>) =
        match ((*got_submit).as_ref(), intent_now.as_ref()) {
            (Some(Ok(Some(done))), Some(request))
                if request.rule_id == record.id
                    && request.revision_id == revision.id
                    && done.id == record.id
                    && done.state == "approved"
                    && done.evidence_id == revision.id
                    && request.expected_version.checked_add(1) == Some(done.version) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Err(error)), Some(request)) if request.rule_id == record.id => {
                (None, Some(error.clone()))
            }
            _ => (None, None),
        };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.rule_id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let locked = submitting || uncertain;
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        want.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want.set(Some(("rule".to_owned(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let open_id = record.id.clone();
    let submit_id = record.id.clone();
    let revision_id = revision.id.clone();
    let revision_version = revision.version;
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let original_now = original.read().clone();
    let dates_now = dates.read().clone();
    let text_now = text.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let open_now = open.read().clone();
    rsx! {
        div { class: "leg-transition", aria_label: "Approve law revision",
            h3 { class: "leg-h3", "Approve revision {revision.revision_label}" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Approving confirms the original, dates and every passage were checked. Your role must include Legal approve permission, you must differ from the importer, and the server checks both again when the approval is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want.set(Some(("rule".to_owned(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Approve this revision…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
                    div {
                        p { class: "leg-muted", role: "status", "This rule is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload laws"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this rule before approving." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this rule"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload laws"
                            }
                        }
                    }
                }
                if facts_current.is_some() {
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
                                    "Reload laws"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        input {
                            class: "leg-input",
                            r#type: "checkbox",
                            checked: original_now,
                            disabled: locked,
                            onchange: move |_| {
                                let now = original.read().clone();
                                original.set(!now);
                            },
                        }
                        " Original and official publication verified"
                    }
                    label { class: "leg-form-label",
                        input {
                            class: "leg-input",
                            r#type: "checkbox",
                            checked: dates_now,
                            disabled: locked,
                            onchange: move |_| {
                                let now = dates.read().clone();
                                dates.set(!now);
                            },
                        }
                        " Publication, effective and amendment dates verified"
                    }
                    label { class: "leg-form-label",
                        input {
                            class: "leg-input",
                            r#type: "checkbox",
                            checked: text_now,
                            disabled: locked,
                            onchange: move |_| {
                                let now = text.read().clone();
                                text.set(!now);
                            },
                        }
                        " Every page and provision checked against the original"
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
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let clean_reason = checked_reason(&reason.read().clone());
                                let held_same = uncertain
                                    && matches!(&held_intent, Some(held) if clean_reason.as_ref() == Some(&held.reason));
                                match clean_reason {
                                    None => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000).".to_owned(),
                                    )),
                                    Some(clean_reason) => {
                                        if !original.read().clone()
                                            || !dates.read().clone()
                                            || !text.read().clone()
                                        {
                                            validation.set(Some(
                                                "Confirm every verification statement before approving.".to_owned(),
                                            ));
                                        } else if uncertain && !held_same {
                                            validation.set(Some(
                                                "Try again with the same details, or reload the laws.".to_owned(),
                                            ));
                                        } else {
                                            match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this rule before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_fresh = matches!(&held_intent, Some(held)
                                                        if held.expected_version == facts.version
                                                            && held.expected_state == facts.state);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this rule before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            law_revision_approve_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &revision_id,
                                                                revision_version,
                                                                &clean_reason,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(LawApproveRequest {
                                                                    rule_id: submit_id.clone(),
                                                                    revision_id: revision_id.clone(),
                                                                    revision_version,
                                                                    reason: clean_reason,
                                                                    expected_version: facts.version,
                                                                    expected_state: facts.state.clone(),
                                                                    key,
                                                                }));
                                                                let mut s = submit;
                                                                s.restart();
                                                            }
                                                            None => validation.set(Some(
                                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                            )),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            if submitting { "Approving…" } else { "Approve revision" }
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
                    p { class: "leg-empty-title", "Law revision approved" }
                    p { class: "leg-muted", "Revision {done.evidence_id} was approved for {record.title} (version {done.version}). Reload to propose Company applicability." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload laws"
                    }
                }
            }
        }
    }
}

#[component]
fn LawRevisionRetireForm(
    port: FormPort,
    rule: LegalRecord,
    revision: LawRevision,
    on_saved: Callback<()>,
) -> Element {
    law_revision_retire_form(port.0, rule, revision, on_saved)
}

fn law_revision_retire_form(
    port: Arc<dyn LegalPort>,
    rule: LegalRecord,
    revision: LawRevision,
    on_saved: Callback<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<LawApproveRequest>);
    let mut want = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want.read().clone() {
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
                    .retire_law_revision_exact(
                        &request.rule_id,
                        &request.revision_id,
                        request.revision_version,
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
    let record = rule.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error): (Option<LawReceipt>, Option<LegalError>) =
        match ((*got_submit).as_ref(), intent_now.as_ref()) {
            (Some(Ok(Some(done))), Some(request))
                if request.rule_id == record.id
                    && request.revision_id == revision.id
                    && done.id == record.id
                    && done.state == "retired"
                    && done.evidence_id == revision.id
                    && request.expected_version.checked_add(1) == Some(done.version) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Err(error)), Some(request)) if request.rule_id == record.id => {
                (None, Some(error.clone()))
            }
            _ => (None, None),
        };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.rule_id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let locked = submitting || uncertain;
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        want.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want.set(Some(("rule".to_owned(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let open_id = record.id.clone();
    let submit_id = record.id.clone();
    let revision_id = revision.id.clone();
    let revision_version = revision.version;
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let open_now = open.read().clone();
    rsx! {
        div { class: "leg-transition", aria_label: "Retire law revision",
            h3 { class: "leg-h3", "Retire revision {revision.revision_label}" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Retiring this approved revision stops it supporting new applicability assessments. Your role must include Legal approve permission, and the server checks it again when the retirement is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want.set(Some(("rule".to_owned(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Retire this revision…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
                    div {
                        p { class: "leg-muted", role: "status", "This rule is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload laws"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this rule before retiring." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this rule"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload laws"
                            }
                        }
                    }
                }
                if facts_current.is_some() {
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
                                    "Reload laws"
                                }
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
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let clean_reason = checked_reason(&reason.read().clone());
                                let held_same = uncertain
                                    && matches!(&held_intent, Some(held) if clean_reason.as_ref() == Some(&held.reason));
                                match clean_reason {
                                    None => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000).".to_owned(),
                                    )),
                                    Some(clean_reason) => {
                                        if uncertain && !held_same {
                                            validation.set(Some(
                                                "Try again with the same details, or reload the laws.".to_owned(),
                                            ));
                                        } else {
                                            match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this rule before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_fresh = matches!(&held_intent, Some(held)
                                                        if held.expected_version == facts.version
                                                            && held.expected_state == facts.state);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this rule before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            law_revision_retire_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &revision_id,
                                                                revision_version,
                                                                &clean_reason,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(LawApproveRequest {
                                                                    rule_id: submit_id.clone(),
                                                                    revision_id: revision_id.clone(),
                                                                    revision_version,
                                                                    reason: clean_reason,
                                                                    expected_version: facts.version,
                                                                    expected_state: facts.state.clone(),
                                                                    key,
                                                                }));
                                                                let mut s = submit;
                                                                s.restart();
                                                            }
                                                            None => validation.set(Some(
                                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                            )),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            if submitting { "Retiring…" } else { "Retire revision" }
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
                    p { class: "leg-empty-title", "Law revision retired" }
                    p { class: "leg-muted", "Revision {done.evidence_id} was retired for {record.title} (version {done.version}). Reload to review the updated corpus." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload laws"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LawProposeRequest {
    rule_id: String,
    revision_id: String,
    applies: bool,
    basis: String,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn LawProposeForm(
    port: FormPort,
    rule: LegalRecord,
    revision: LawRevision,
    on_saved: Callback<()>,
) -> Element {
    law_propose_form(port.0, rule, revision, on_saved)
}

fn law_propose_form(
    port: Arc<dyn LegalPort>,
    rule: LegalRecord,
    revision: LawRevision,
    on_saved: Callback<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut applies = use_signal(|| "true".to_owned());
    let mut basis = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<LawProposeRequest>);
    let mut want = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want.read().clone() {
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
                    .propose_applicability_exact(
                        &request.rule_id,
                        &request.revision_id,
                        request.applies,
                        &request.basis,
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
    let record = rule.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error): (Option<LawReceipt>, Option<LegalError>) =
        match ((*got_submit).as_ref(), intent_now.as_ref()) {
            (Some(Ok(Some(done))), Some(request))
                if request.rule_id == record.id
                    && request.revision_id == revision.id
                    && done.id == record.id
                    && done.state == "pending"
                    && done.evidence_id == request.key
                    && request.expected_version.checked_add(1) == Some(done.version) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Err(error)), Some(request)) if request.rule_id == record.id => {
                (None, Some(error.clone()))
            }
            _ => (None, None),
        };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.rule_id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let locked = submitting || uncertain;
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
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        want.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want.set(Some(("rule".to_owned(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let open_id = record.id.clone();
    let submit_id = record.id.clone();
    let revision_id = revision.id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let applies_now = applies.read().clone();
    let basis_now = basis.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let open_now = open.read().clone();
    rsx! {
        div { class: "leg-transition", aria_label: "Propose Company applicability",
            h3 { class: "leg-h3", "Propose applicability for {revision.revision_label}" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Proposing applicability records whether this approved revision applies to your Company, for independent review. Your role must include Legal edit permission, and the server checks it again when the proposal is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want.set(Some(("rule".to_owned(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Propose applicability…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
                    div {
                        p { class: "leg-muted", role: "status", "This rule is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload laws"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this rule before proposing." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this rule"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload laws"
                            }
                        }
                    }
                }
                if facts_current.is_some() && !editable {
                    p { class: "leg-muted", role: "status", "You can view this rule, but your role cannot propose applicability for it." }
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
                                    "Reload laws"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Company applicability"
                        select {
                            class: "leg-input",
                            value: "{applies_now}",
                            disabled: locked,
                            onchange: move |event| applies.set(event.value()),
                            option { value: "true", "Applies to this Company" }
                            option { value: "false", "Does not apply to this Company" }
                        }
                    }
                    label { class: "leg-form-label",
                        "Applicability assessment"
                        textarea {
                            class: "leg-input",
                            rows: 4,
                            value: "{basis_now}",
                            disabled: locked,
                            oninput: move |event| basis.set(event.value()),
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
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let clean_basis = checked_basis(&basis.read().clone());
                                let clean_reason = checked_reason(&reason.read().clone());
                                let clean_applies = applies.read().clone() == "true";
                                let held_same = uncertain
                                    && matches!(&held_intent, Some(held)
                                        if clean_basis.as_ref() == Some(&held.basis)
                                            && clean_reason.as_ref() == Some(&held.reason)
                                            && clean_applies == held.applies);
                                match (clean_basis, clean_reason) {
                                    (None, _) => validation.set(Some(
                                        "Explain applicability in 10 to 12000 characters.".to_owned(),
                                    )),
                                    (_, None) => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000).".to_owned(),
                                    )),
                                    (Some(clean_basis), Some(clean_reason)) => {
                                        if uncertain && !held_same {
                                            validation.set(Some(
                                                "Try again with the same details, or reload the laws.".to_owned(),
                                            ));
                                        } else {
                                            match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this rule before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_fresh = matches!(&held_intent, Some(held)
                                                        if held.expected_version == facts.version
                                                            && held.expected_state == facts.state
                                                            && facts.can_edit);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this rule before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            law_applicability_propose_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &revision_id,
                                                                clean_applies,
                                                                &clean_basis,
                                                                &clean_reason,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(LawProposeRequest {
                                                                    rule_id: submit_id.clone(),
                                                                    revision_id: revision_id.clone(),
                                                                    applies: clean_applies,
                                                                    basis: clean_basis,
                                                                    reason: clean_reason,
                                                                    expected_version: facts.version,
                                                                    expected_state: facts.state.clone(),
                                                                    key,
                                                                }));
                                                                let mut s = submit;
                                                                s.restart();
                                                            }
                                                            None => validation.set(Some(
                                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                            )),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            if submitting { "Proposing…" } else { "Propose applicability" }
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
                    p { class: "leg-empty-title", "Applicability proposed" }
                    p { class: "leg-muted", "Assessment {done.evidence_id} was proposed for {record.title} (version {done.version}) and is pending independent review. Reload to review the updated corpus." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload laws"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LawApplicabilityRequest {
    rule_id: String,
    applicability_id: String,
    applicability_version: i64,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn LawApplicabilityForm(
    port: FormPort,
    rule: LegalRecord,
    entry: LawApplicability,
    on_saved: Callback<()>,
) -> Element {
    law_applicability_form(port.0, rule, entry, on_saved)
}

fn law_applicability_form(
    port: Arc<dyn LegalPort>,
    rule: LegalRecord,
    entry: LawApplicability,
    on_saved: Callback<()>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<LawApplicabilityRequest>);
    let mut want = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want.read().clone() {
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
                    .approve_applicability_exact(
                        &request.rule_id,
                        &request.applicability_id,
                        request.applicability_version,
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
    let record = rule.clone();
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error): (Option<LawReceipt>, Option<LegalError>) =
        match ((*got_submit).as_ref(), intent_now.as_ref()) {
            (Some(Ok(Some(done))), Some(request))
                if request.rule_id == record.id
                    && request.applicability_id == entry.id
                    && done.id == record.id
                    && done.state == "approved"
                    && done.evidence_id == entry.id
                    && request.expected_version.checked_add(1) == Some(done.version) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Err(error)), Some(request)) if request.rule_id == record.id => {
                (None, Some(error.clone()))
            }
            _ => (None, None),
        };
    let submitting = intent_now
        .as_ref()
        .is_some_and(|request| request.rule_id == record.id)
        && (*got_submit).is_none();
    let uncertain = intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let locked = submitting || uncertain;
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        want.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want.set(Some(("rule".to_owned(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let open_id = record.id.clone();
    let submit_id = record.id.clone();
    let entry_id = entry.id.clone();
    let entry_version = entry.version;
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let open_now = open.read().clone();
    rsx! {
        div { class: "leg-transition", aria_label: "Approve Company applicability",
            h3 { class: "leg-h3", "Approve Company applicability" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Approving confirms this Company applicability assessment. Your role must include Legal approve permission, you must differ from the proposer, and the server checks both again when the approval is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want.set(Some(("rule".to_owned(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Approve applicability…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
                    div {
                        p { class: "leg-muted", role: "status", "This rule is no longer available in your current scope." }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload laws"
                        }
                    }
                }
                if facts_error.is_none() && facts_now.is_some() && facts_current.is_none() {
                    div {
                        p { class: "leg-muted", role: "status", "Check the current state of this rule before approving." }
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| check_record.call(()),
                                "Check this rule"
                            }
                            button {
                                class: "leg-btn leg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload laws"
                            }
                        }
                    }
                }
                if facts_current.is_some() {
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
                                    "Reload laws"
                                }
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
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let clean_reason = checked_reason(&reason.read().clone());
                                let held_same = uncertain
                                    && matches!(&held_intent, Some(held) if clean_reason.as_ref() == Some(&held.reason));
                                match clean_reason {
                                    None => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000).".to_owned(),
                                    )),
                                    Some(clean_reason) => {
                                        if uncertain && !held_same {
                                            validation.set(Some(
                                                "Try again with the same details, or reload the laws.".to_owned(),
                                            ));
                                        } else {
                                            match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this rule before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_fresh = matches!(&held_intent, Some(held)
                                                        if held.expected_version == facts.version
                                                            && held.expected_state == facts.state);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this rule before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            law_applicability_approve_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &entry_id,
                                                                entry_version,
                                                                &clean_reason,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(LawApplicabilityRequest {
                                                                    rule_id: submit_id.clone(),
                                                                    applicability_id: entry_id.clone(),
                                                                    applicability_version: entry_version,
                                                                    reason: clean_reason,
                                                                    expected_version: facts.version,
                                                                    expected_state: facts.state.clone(),
                                                                    key,
                                                                }));
                                                                let mut s = submit;
                                                                s.restart();
                                                            }
                                                            None => validation.set(Some(
                                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                            )),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            if submitting { "Approving…" } else { "Approve applicability" }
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
                    p { class: "leg-empty-title", "Company applicability approved" }
                    p { class: "leg-muted", "Assessment {done.evidence_id} was approved for {record.title} (version {done.version}). Reload to review the updated corpus." }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| reload.call(()),
                        "Reload laws"
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct KnowledgeImportRequest {
    kind: String,
    id: String,
    import: KnowledgeImport,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TextReviewApproveRequest {
    kind: String,
    id: String,
    text_review_id: String,
    text_review_version: i64,
    reason: String,
    expected_version: i64,
    expected_state: String,
    key: String,
}

#[component]
fn KnowledgeTextSection(
    port: FormPort,
    detail: LegalDetail,
    on_saved: Callback<()>,
) -> Element {
    knowledge_text_section(port.0, detail, on_saved)
}

fn knowledge_text_section(
    port: Arc<dyn LegalPort>,
    detail: LegalDetail,
    on_saved: Callback<()>,
) -> Element {
    let record = detail.record.clone();
    let reviews_port = port.clone();
    let want_kind = record.kind.clone();
    let want_id = record.id.clone();
    let reviews = use_resource(move || {
        let p = reviews_port.clone();
        let kind = want_kind.clone();
        let id = want_id.clone();
        async move { p.reviews_kind(&kind, &id).await }
    });
    let reload = Callback::new(move |_: ()| {
        let mut r = reviews;
        r.restart();
        on_saved.call(());
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = reviews;
        r.restart();
    });
    let got = reviews.read();
    rsx! {
        div { class: "leg-transition", aria_label: "Document text reviews",
            h3 { class: "leg-h3", "Document text reviews" }
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(list) => rsx! {
                    if list.is_empty() {
                        p { class: "leg-muted", "No document text has been imported for {record.title} yet. Import transcribed passages from an attached original to make them searchable once independently approved." }
                    }
                    for review in list.clone() {
                        if review.state == "pending" {
                            div {
                                p { class: "leg-muted", "Pending text review {review.id} from {review.document_id} ({review.extraction_method})" }
                                TextReviewApproveForm {
                                    port: FormPort(port.clone()),
                                    detail: detail.clone(),
                                    review: review.clone(),
                                    on_saved: reload,
                                }
                            }
                        } else {
                            p { class: "leg-muted", "Text review {review.id} from {review.document_id} is approved and searchable." }
                        }
                    }
                },
            }
            KnowledgeImportForm {
                port: FormPort(port.clone()),
                detail: detail.clone(),
                on_saved: reload,
            }
        }
    }
}

#[component]
fn KnowledgeImportForm(
    port: FormPort,
    detail: LegalDetail,
    on_saved: Callback<()>,
) -> Element {
    knowledge_import_form(port.0, detail, on_saved)
}

fn knowledge_import_form(
    port: Arc<dyn LegalPort>,
    detail: LegalDetail,
    on_saved: Callback<()>,
) -> Element {
    let record = detail.record.clone();
    let mut open = use_signal(|| false);
    let mut document_id = use_signal(String::new);
    let mut method = use_signal(|| "manual".to_owned());
    let mut inspection = use_signal(String::new);
    let mut chunks = use_signal(|| {
        vec![ChunkDraft {
            page: String::new(),
            section: String::new(),
            text: String::new(),
        }]
    });
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<KnowledgeImportRequest>);
    let mut want = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want.read().clone() {
                Some((kind, id)) => p.facts_kind(&kind, &id).await,
                None => Ok(None),
            }
        }
    });
    let act_port = port.clone();
    let act_kind = record.kind.clone();
    let act_want = record.id.clone();
    let activity = use_resource(move || {
        let p = act_port.clone();
        let kind = act_kind.clone();
        let want_id = act_want.clone();
        async move { p.activity_kind(&kind, &want_id).await }
    });
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p
                    .import_knowledge_exact(
                        &request.kind,
                        &request.id,
                        &request.import,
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
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_act = activity.read();
    let documents = match (*got_act).as_ref() {
        Some(Ok(Some(act))) if act.id == record.id => act.documents.clone(),
        _ => Vec::new(),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error): (Option<LawReceipt>, Option<LegalError>) =
        match ((*got_submit).as_ref(), intent_now.as_ref()) {
            (Some(Ok(Some(done))), Some(request))
                if request.kind == record.kind
                    && request.id == record.id
                    && done.id == record.id
                    && done.state == "pending"
                    && done.evidence_id == request.key
                    && request.expected_version.checked_add(1) == Some(done.version) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Err(error)), Some(request)) if request.id == record.id => {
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
    let locked = submitting || uncertain;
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
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        want.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want.set(Some((check_kind.clone(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let held_documents = documents.clone();
    let document_now = document_id.read().clone();
    let method_now = method.read().clone();
    let inspection_now = inspection.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let chunks_now = chunks.read().clone();
    let open_now = open.read().clone();
    let can_import = !documents.is_empty();
    rsx! {
        div { class: "leg-transition", aria_label: "Import document text",
            h3 { class: "leg-h3", "Import document text" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Importing document text saves transcribed passages from an attached original on {record.title} for independent review. Your role must include Legal edit permission, and the server checks it again when the text is saved." }
                if !can_import {
                    p { class: "leg-muted", role: "status", "Attach an original to this record before importing document text." }
                }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    disabled: !can_import,
                    onclick: move |_| {
                        want.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Import document text…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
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
                        p { class: "leg-muted", role: "status", "Check the current state of this record before importing document text." }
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
                    p { class: "leg-muted", role: "status", "You can view this record, but your role cannot import document text for it." }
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
                                    "Reload record"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Attached original"
                        select {
                            class: "leg-input",
                            value: "{document_now}",
                            disabled: locked,
                            onchange: move |event| document_id.set(event.value()),
                            option { value: "", "Choose an attached original" }
                            for document in held_documents.clone() {
                                option { value: "{document.id}", "{document.name} · v{document.version}" }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        "Text extraction"
                        select {
                            class: "leg-input",
                            value: "{method_now}",
                            disabled: locked,
                            onchange: move |event| method.set(event.value()),
                            option { value: "manual", "Manual transcription checked against original" }
                            option { value: "ocr", "OCR inspection of this original" }
                        }
                    }
                    if method_now == "ocr" {
                        label { class: "leg-form-label",
                            "OCR inspection reference"
                            input {
                                class: "leg-input",
                                value: "{inspection_now}",
                                disabled: locked,
                                oninput: move |event| inspection.set(event.value()),
                            }
                        }
                    }
                    for (index, draft) in chunks_now.iter().enumerate() {
                        div { class: "leg-fields",
                            label { class: "leg-form-label",
                                "Passage {index + 1} page"
                                input {
                                    class: "leg-input",
                                    type: "number",
                                    value: "{draft.page}",
                                    disabled: locked,
                                    oninput: {
                                        let index = index;
                                        move |event: FormEvent| {
                                            let value = event.value();
                                            let mut all = chunks.read().clone();
                                            if let Some(item) = all.get_mut(index) {
                                                item.page = value;
                                            }
                                            chunks.set(all);
                                        }
                                    },
                                }
                            }
                            label { class: "leg-form-label",
                                "Passage {index + 1} section or provision"
                                input {
                                    class: "leg-input",
                                    value: "{draft.section}",
                                    disabled: locked,
                                    oninput: {
                                        let index = index;
                                        move |event: FormEvent| {
                                            let value = event.value();
                                            let mut all = chunks.read().clone();
                                            if let Some(item) = all.get_mut(index) {
                                                item.section = value;
                                            }
                                            chunks.set(all);
                                        }
                                    },
                                }
                            }
                            label { class: "leg-form-label",
                                "Passage {index + 1} text from the original"
                                textarea {
                                    class: "leg-input",
                                    rows: 4,
                                    value: "{draft.text}",
                                    disabled: locked,
                                    oninput: {
                                        let index = index;
                                        move |event: FormEvent| {
                                            let value = event.value();
                                            let mut all = chunks.read().clone();
                                            if let Some(item) = all.get_mut(index) {
                                                item.text = value;
                                            }
                                            chunks.set(all);
                                        }
                                    },
                                }
                            }
                            if chunks_now.len() > 1 {
                                button {
                                    class: "leg-btn leg-btn-ghost",
                                    type: "button",
                                    disabled: locked,
                                    onclick: {
                                        let index = index;
                                        move |_| {
                                            let mut all = chunks.read().clone();
                                            if index < all.len() {
                                                all.remove(index);
                                            }
                                            chunks.set(all);
                                        }
                                    },
                                    "Remove passage {index + 1}"
                                }
                            }
                        }
                    }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        disabled: locked || chunks_now.len() >= 300,
                        onclick: move |_| {
                            let mut all = chunks.read().clone();
                            if all.len() < 300 {
                                all.push(ChunkDraft {
                                    page: String::new(),
                                    section: String::new(),
                                    text: String::new(),
                                });
                            }
                            chunks.set(all);
                        },
                        "Add passage"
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
                    p { class: "leg-muted", "Each passage is 1 to 12000 characters, up to 300 passages and 200000 characters in total. The text stays pending independent review." }
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let drafts = chunks.read().clone();
                                let mut built: Vec<LawChunk> = Vec::new();
                                let mut pages_ok = true;
                                for draft in &drafts {
                                    match draft.page.trim().parse::<i64>() {
                                        Ok(page) => built.push(LawChunk {
                                            page,
                                            page_mapping: true,
                                            section: draft.section.clone(),
                                            text: draft.text.clone(),
                                        }),
                                        Err(_) => pages_ok = false,
                                    }
                                }
                                let inspection_raw = inspection.read().clone();
                                let candidate = KnowledgeImport {
                                    document_id: document_id.read().clone(),
                                    extraction_method: method.read().clone(),
                                    inspection_id: if inspection_raw.trim().is_empty() {
                                        None
                                    } else {
                                        Some(inspection_raw)
                                    },
                                    chunks: built,
                                    reason: reason.read().clone(),
                                };
                                let clean = if pages_ok {
                                    checked_knowledge_import(&candidate)
                                } else {
                                    None
                                };
                                let held_same = uncertain
                                    && matches!(&held_intent, Some(held) if clean.as_ref() == Some(&held.import));
                                match clean {
                                    None => validation.set(Some(
                                        "Check the original, extraction and every passage text, then try again.".to_owned(),
                                    )),
                                    Some(clean) => {
                                        if uncertain && !held_same {
                                            validation.set(Some(
                                                "Try again with the same details, or reload the record.".to_owned(),
                                            ));
                                        } else {
                                            match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_fresh = matches!(&held_intent, Some(held)
                                                        if held.expected_version == facts.version
                                                            && held.expected_state == facts.state
                                                            && facts.can_edit);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this record before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            knowledge_import_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &clean,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(KnowledgeImportRequest {
                                                                    kind: submit_kind.clone(),
                                                                    id: submit_id.clone(),
                                                                    import: clean,
                                                                    expected_version: facts.version,
                                                                    expected_state: facts.state.clone(),
                                                                    key,
                                                                }));
                                                                let mut s = submit;
                                                                s.restart();
                                                            }
                                                            None => validation.set(Some(
                                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                            )),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            if submitting { "Importing…" } else { "Import text" }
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
                    p { class: "leg-empty-title", "Document text imported" }
                    p { class: "leg-muted", "Text review {done.evidence_id} was imported for {record.title} (version {done.version}) and is pending independent review. Reload to approve it." }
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

#[component]
fn TextReviewApproveForm(
    port: FormPort,
    detail: LegalDetail,
    review: TextReview,
    on_saved: Callback<()>,
) -> Element {
    text_review_approve_form(port.0, detail, review, on_saved)
}

fn text_review_approve_form(
    port: Arc<dyn LegalPort>,
    detail: LegalDetail,
    review: TextReview,
    on_saved: Callback<()>,
) -> Element {
    let record = detail.record.clone();
    let mut open = use_signal(|| false);
    let mut text = use_signal(|| false);
    let mut reason = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let mut intent = use_signal(|| None::<TextReviewApproveRequest>);
    let mut want = use_signal(|| None::<(String, String)>);
    let facts_port = port.clone();
    let facts = use_resource(move || {
        let p = facts_port.clone();
        async move {
            match want.read().clone() {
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
                    .approve_text_review_exact(
                        &request.kind,
                        &request.id,
                        &request.text_review_id,
                        request.text_review_version,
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
    let got_facts = facts.read();
    let (facts_now, facts_error, facts_waiting) = match view((*got_facts).as_ref()) {
        View::Ready(Some(facts)) => (Some(facts.clone()), None, false),
        View::Ready(None) => (None, None, false),
        View::Fail(error) => (None, Some(error.clone()), true),
        View::Wait => (None, None, true),
    };
    let got_submit = submit.read();
    let intent_now = intent.read().clone();
    let (receipt, submit_error): (Option<LawReceipt>, Option<LegalError>) =
        match ((*got_submit).as_ref(), intent_now.as_ref()) {
            (Some(Ok(Some(done))), Some(request))
                if request.kind == record.kind
                    && request.id == record.id
                    && request.text_review_id == review.id
                    && done.id == record.id
                    && done.state == "approved"
                    && done.evidence_id == review.id
                    && request.expected_version.checked_add(1) == Some(done.version) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Err(error)), Some(request)) if request.id == record.id => {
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
    let locked = submitting || uncertain;
    let facts_current = match &facts_now {
        Some(facts) if facts.id == record.id && facts.state == record.state => {
            Some(facts.clone())
        }
        _ => None,
    };
    let retry_facts = Callback::new(move |_: ()| {
        let mut f = facts;
        f.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        want.set(None);
        open.set(false);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let check_kind = record.kind.clone();
    let check_id = record.id.clone();
    let check_record = Callback::new(move |_: ()| {
        want.set(Some((check_kind.clone(), check_id.clone())));
        let mut f = facts;
        f.restart();
    });
    let open_kind = record.kind.clone();
    let open_id = record.id.clone();
    let submit_kind = record.kind.clone();
    let submit_id = record.id.clone();
    let review_id = review.id.clone();
    let review_version = review.version;
    let held_intent = intent_now.clone();
    let held_facts = facts_current.clone();
    let text_now = text.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let open_now = open.read().clone();
    rsx! {
        div { class: "leg-transition", aria_label: "Approve document text review",
            h3 { class: "leg-h3", "Approve text review" }
            if receipt.is_none() && !open_now {
                p { class: "leg-muted", "Approving confirms every passage was checked against the original. Your role must include Legal approve permission, you must differ from the importer, and the server checks both again when the approval is saved." }
                button {
                    class: "leg-btn leg-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        want.set(Some((open_kind.clone(), open_id.clone())));
                        open.set(true);
                        let mut f = facts;
                        f.restart();
                    },
                    "Approve this text review…"
                }
            }
            if receipt.is_none() && open_now {
                if let Some(error) = &facts_error {
                    {fail_block(error, retry_facts)}
                }
                if facts_error.is_none() && facts_waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if facts_error.is_none() && facts_now.is_none() && !facts_waiting {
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
                        p { class: "leg-muted", role: "status", "Check the current state of this record before approving." }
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
                if facts_current.is_some() {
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
                                    "Reload record"
                                }
                            }
                        }
                    }
                    label { class: "leg-form-label",
                        input {
                            class: "leg-input",
                            r#type: "checkbox",
                            checked: text_now,
                            disabled: locked,
                            onchange: move |_| {
                                let now = text.read().clone();
                                text.set(!now);
                            },
                        }
                        " Every passage checked against the original"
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
                    if let Some(message) = &validation_now {
                        p { class: "leg-error", role: "alert", "{message}" }
                    }
                    div { class: "leg-form-actions",
                        button {
                            class: "leg-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let clean_reason = checked_reason(&reason.read().clone());
                                let held_same = uncertain
                                    && matches!(&held_intent, Some(held) if clean_reason.as_ref() == Some(&held.reason));
                                match clean_reason {
                                    None => validation.set(Some(
                                        "Record a reason of at least 3 characters (at most 4000).".to_owned(),
                                    )),
                                    Some(clean_reason) => {
                                        if !text.read().clone() {
                                            validation.set(Some(
                                                "Confirm the passage check before approving.".to_owned(),
                                            ));
                                        } else if uncertain && !held_same {
                                            validation.set(Some(
                                                "Try again with the same details, or reload the record.".to_owned(),
                                            ));
                                        } else {
                                            match &held_facts {
                                                None => validation.set(Some(
                                                    "Check this record before trying again.".to_owned(),
                                                )),
                                                Some(facts) => {
                                                    let held_fresh = matches!(&held_intent, Some(held)
                                                        if held.expected_version == facts.version
                                                            && held.expected_state == facts.state);
                                                    if held_same && held_fresh {
                                                        validation.set(None);
                                                        let mut s = submit;
                                                        s.restart();
                                                    } else if held_same {
                                                        validation.set(Some(
                                                            "Check this record before trying again.".to_owned(),
                                                        ));
                                                    } else {
                                                        match new_intent_nonce().and_then(|nonce| {
                                                            text_review_approve_key(
                                                                &submit_id,
                                                                facts.version,
                                                                &review_id,
                                                                review_version,
                                                                &clean_reason,
                                                                &nonce,
                                                            )
                                                        }) {
                                                            Some(key) => {
                                                                validation.set(None);
                                                                intent.set(Some(TextReviewApproveRequest {
                                                                    kind: submit_kind.clone(),
                                                                    id: submit_id.clone(),
                                                                    text_review_id: review_id.clone(),
                                                                    text_review_version: review_version,
                                                                    reason: clean_reason,
                                                                    expected_version: facts.version,
                                                                    expected_state: facts.state.clone(),
                                                                    key,
                                                                }));
                                                                let mut s = submit;
                                                                s.restart();
                                                            }
                                                            None => validation.set(Some(
                                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                            )),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            if submitting { "Approving…" } else { "Approve text review" }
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
                    p { class: "leg-empty-title", "Document text approved" }
                    p { class: "leg-muted", "Text review {done.evidence_id} was approved for {record.title} (version {done.version}). Reload to search the approved text." }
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

#[allow(non_snake_case)]
pub fn LawsList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let mut rule_input = use_signal(String::new);
    let mut rule_want = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let first = port.clone();
    let corpus = use_resource(move || {
        let p = first.clone();
        async move {
            let rule = rule_want.read().clone();
            p.list_laws(&rule).await
        }
    });
    let got = corpus.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = corpus;
        r.restart();
    });
    let rules_port = port.clone();
    let rules = use_resource(move || {
        let p = rules_port.clone();
        async move { p.list_kind("rule", 1).await }
    });
    let selected_port = port.clone();
    let selected = use_resource(move || {
        let p = selected_port.clone();
        async move {
            let rule = rule_want.read().clone();
            if rule.is_empty() {
                Ok(None)
            } else {
                p.get_kind("rule", &rule).await
            }
        }
    });
    let reload_all = Callback::new(move |_: ()| {
        let mut c = corpus;
        c.restart();
        let mut r = rules;
        r.restart();
        let mut s = selected;
        s.restart();
    });
    let rule_now = rule_input.read().clone();
    let validation_now = validation.read().clone();
    let rule_want_now = rule_want.read().clone();
    let got_rules = rules.read();
    let rule_choices: Vec<LegalRecord> = match view((*got_rules).as_ref()) {
        View::Ready(page) => page
            .items
            .iter()
            .filter(|record| record.kind == "rule")
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    let got_selected = selected.read();
    let selected_rule = match view((*got_selected).as_ref()) {
        View::Ready(Some(detail)) if detail.record.id == rule_want_now => {
            Some(detail.record.clone())
        }
        _ => None,
    };
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Laws", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal laws",
                h2 { class: "leg-h2", "Laws" }
                p { class: "leg-muted", "Official law sources, revisions and applicability for your jurisdiction rules, with the source checks that need review." }
                label { class: "leg-form-label",
                    "Jurisdiction rule ID (blank for all accessible law sources)"
                    input {
                        class: "leg-input",
                        type: "text",
                        value: "{rule_now}",
                        placeholder: "All accessible law sources",
                        oninput: move |event| rule_input.set(event.value()),
                    }
                }
                label { class: "leg-form-label",
                    "Jurisdiction rule"
                    select {
                        class: "leg-input",
                        value: "{rule_want_now}",
                        onchange: move |event| {
                            let chosen = event.value();
                            rule_input.set(chosen.clone());
                            rule_want.set(chosen);
                            validation.set(None);
                            let mut c = corpus;
                            c.restart();
                            let mut s = selected;
                            s.restart();
                        },
                        option { value: "", "All accessible law sources" }
                        for choice in rule_choices.clone() {
                            option { value: "{choice.id}", "{choice.title}" }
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
                        onclick: move |_| {
                            let raw = rule_input.read().clone();
                            if raw.trim().is_empty() {
                                validation.set(None);
                                rule_want.set(String::new());
                                let mut r = corpus;
                                r.restart();
                            } else {
                                match checked_rule_id(&raw) {
                                    None => validation.set(Some(
                                        "Choose a current Legal law rule.".to_owned(),
                                    )),
                                    Some(clean_rule) => {
                                        validation.set(None);
                                        rule_want.set(clean_rule);
                                        let mut r = corpus;
                                        r.restart();
                                    }
                                }
                            }
                        },
                        "Show laws"
                    }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            rule_input.set(String::new());
                            validation.set(None);
                            rule_want.set(String::new());
                            let mut r = corpus;
                            r.restart();
                        },
                        "All accessible law sources"
                    }
                }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(result) => rsx! {
                        p { class: "leg-muted", "{result.notice}" }
                        if result.text_review_count > 0 || result.chunk_count > 0 {
                            p { class: "leg-muted", "{result.text_review_count} text reviews · {result.chunk_count} source chunks pending review" }
                        }
                        if result.sources.is_empty()
                            && result.revisions.is_empty()
                            && result.applicability.is_empty()
                            && result.checks.is_empty()
                            && result.impacts.is_empty()
                        {
                            div { class: "leg-empty",
                                p { class: "leg-empty-title", "No official law sources yet" }
                                p { class: "leg-muted", "Create a jurisdiction rule in the register, attach its official original, then register a source here." }
                            }
                        }
                        if !result.sources.is_empty() {
                            h3 { class: "leg-h2", "Official sources" }
                            div { class: "leg-rows",
                                for source in result.sources.clone() {
                                    {law_source_block(&source)}
                                }
                            }
                        }
                        if !result.revisions.is_empty() {
                            h3 { class: "leg-h2", "Revisions" }
                            div { class: "leg-rows",
                                for revision in result.revisions.clone() {
                                    div {
                                        {law_revision_block(&revision)}
                                        if let Some(rule) = &selected_rule {
                                            if rule.id == revision.rule_id && revision.state == "pending" {
                                                LawRevisionApproveForm {
                                                    port: FormPort(port.clone()),
                                                    rule: rule.clone(),
                                                    revision: revision.clone(),
                                                    on_saved: reload_all,
                                                }
                                            }
                                            if rule.id == revision.rule_id && revision.state == "approved" {
                                                div {
                                                    LawProposeForm {
                                                        port: FormPort(port.clone()),
                                                        rule: rule.clone(),
                                                        revision: revision.clone(),
                                                        on_saved: reload_all,
                                                    }
                                                    LawRevisionRetireForm {
                                                        port: FormPort(port.clone()),
                                                        rule: rule.clone(),
                                                        revision: revision.clone(),
                                                        on_saved: reload_all,
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if !result.applicability.is_empty() {
                            h3 { class: "leg-h2", "Applicability" }
                            div { class: "leg-rows",
                                for entry in result.applicability.clone() {
                                    div {
                                        {law_applicability_block(&entry)}
                                        if let Some(rule) = &selected_rule {
                                            if rule.id == entry.rule_id && entry.state == "pending" {
                                                LawApplicabilityForm {
                                                    port: FormPort(port.clone()),
                                                    rule: rule.clone(),
                                                    entry: entry.clone(),
                                                    on_saved: reload_all,
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(rule) = &selected_rule {
                            LawImportForm {
                                port: FormPort(port.clone()),
                                rule: rule.clone(),
                                sources: result
                                    .sources
                                    .iter()
                                    .filter(|source| source.rule_id == rule.id)
                                    .cloned()
                                    .collect::<Vec<LawSource>>(),
                                on_saved: reload_all,
                            }
                        }
                        if !result.checks.is_empty() {
                            h3 { class: "leg-h2", "Source checks" }
                            div { class: "leg-rows",
                                for check in result.checks.clone() {
                                    {law_check_block(&check)}
                                }
                            }
                        }
                        if !result.impacts.is_empty() {
                            h3 { class: "leg-h2", "Records needing review" }
                            div { class: "leg-rows",
                                for impact in result.impacts.clone() {
                                    {law_impact_block(&impact)}
                                }
                            }
                        }
                    },
                }
                if let Some(rule) = &selected_rule {
                    LawSourceForm {
                        port: FormPort(port.clone()),
                        rule: rule.clone(),
                        on_saved: reload_all,
                    }
                }
            }
        }
    }
}

fn thailand_topic_card(topic: (&str, &str, &str, &str)) -> Element {
    let (title, source, applicability, procedure) = topic;
    let label = title.strip_prefix("ไทย · ").unwrap_or(title);
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Topic" } dd { "{label}" } }
                div { class: "leg-field", dt { "Applicability" } dd { "{applicability}" } }
            }
            p { class: "leg-muted", "{procedure}" }
            a { href: "{source}", target: "_blank", rel: "noreferrer", "Official source" }
        }
    }
}

fn thailand_template_card(template: (&str, &str, &str)) -> Element {
    let (title, variables, _body) = template;
    let variables_label = variables.replace('\n', ", ");
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Template" } dd { "{title}" } }
                div { class: "leg-field", dt { "Variables" } dd { "{variables_label}" } }
            }
        }
    }
}

#[derive(Clone)]
struct ThailandCommitIntent {
    owner: String,
    rows: Value,
    digest: String,
    key: String,
}

#[allow(non_snake_case)]
pub fn ThailandList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let mut owner_input = use_signal(String::new);
    let mut preview_want = use_signal(|| None::<String>);
    let mut commit_intent = use_signal(|| None::<ThailandCommitIntent>);
    let mut validation = use_signal(|| None::<String>);
    let preview_port = port.clone();
    let preview = use_resource(move || {
        let p = preview_port.clone();
        async move {
            match preview_want.read().clone() {
                Some(owner) => p.preview_thailand(&owner).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let commit_port = port.clone();
    let commit = use_resource(move || {
        let p = commit_port.clone();
        async move {
            match commit_intent.read().clone() {
                Some(intent) => {
                    p.commit_thailand_exact(&intent.owner, &intent.rows, &intent.digest, &intent.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got_preview = preview.read();
    let got_commit = commit.read();
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = preview;
        r.restart();
    });
    let retry_commit = Callback::new(move |_: ()| {
        let mut r = commit;
        r.restart();
    });
    let owner_now = owner_input.read().clone();
    let validation_now = validation.read().clone();
    let want_now = preview_want.read().clone();
    let intent_now = commit_intent.read().clone();
    let preview_ready = match (*got_preview).as_ref() {
        Some(Ok(Some(result))) if want_now.is_some() => Some(result.clone()),
        _ => None,
    };
    let (done, commit_error) = match ((*got_commit).as_ref(), intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(intent))
            if done.digest == intent.digest && !done.ids.is_empty() =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let committing = intent_now.is_some()
        && done.is_none()
        && commit_error.is_none()
        && (*got_commit).is_none();
    let uncertain_commit = intent_now.is_some()
        && commit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let commit_owner = want_now.clone();
    let commit_digest = preview_ready
        .as_ref()
        .map(|result| result.digest.clone());
    let commit_rows = preview_ready.as_ref().map(|result| result.rows.clone());
    let ready_count = preview_ready
        .as_ref()
        .and_then(|result| result.rows.as_array())
        .map(Vec::len)
        .unwrap_or(0);
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Thailand", &holding_slug)}
            section { class: "leg-card", aria_label: "Thailand legal resources",
                h2 { class: "leg-h2", "Thailand legal resources" }
                p { class: "leg-muted", "{THAILAND_REVIEW_PACK.len()} review topics · {THAILAND_TEMPLATES.len()} contract templates · {THAILAND_PACK_VERSION}" }
                p { class: "leg-muted", "Imports create drafts only. The reviewer must supply the effective date, applicability and acceptance evidence before any rule or template is activated." }
                h3 { class: "leg-h2", "Review topics" }
                div { class: "leg-rows",
                    for topic in THAILAND_REVIEW_PACK {
                        {thailand_topic_card(topic)}
                    }
                }
                h3 { class: "leg-h2", "Contract templates" }
                div { class: "leg-rows",
                    for template in THAILAND_TEMPLATES {
                        {thailand_template_card(template)}
                    }
                }
                label { class: "leg-form-label",
                    "Reviewer responsible for these Thailand drafts"
                    input {
                        class: "leg-input",
                        type: "text",
                        value: "{owner_now}",
                        placeholder: "Reviewer user ID",
                        oninput: move |event| {
                            owner_input.set(event.value());
                            preview_want.set(None);
                            commit_intent.set(None);
                        },
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "leg-error", role: "alert", "{message}" }
                }
                div { class: "leg-form-actions",
                    button {
                        class: "leg-btn",
                        type: "button",
                        onclick: move |_| {
                            match checked_owner(&owner_input.read().clone()) {
                                None => validation.set(Some(
                                    "Choose the reviewer who will verify these Thailand drafts."
                                        .to_owned(),
                                )),
                                Some(owner) => {
                                    validation.set(None);
                                    commit_intent.set(None);
                                    preview_want.set(Some(owner));
                                    let mut r = preview;
                                    r.restart();
                                }
                            }
                        },
                        "Preview Thailand drafts"
                    }
                }
                if want_now.is_some() {
                    match view((*got_preview).as_ref()) {
                        View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_preview),
                        View::Ready(Some(result)) => rsx! {
                            p { class: "leg-muted", "{ready_count} drafts ready · {result.errors.len()} errors · {result.count} rows checked" }
                            for error in result.errors.clone() {
                                p { class: "leg-error", role: "alert", "Row {error.row}: {error.message}" }
                            }
                        },
                        View::Ready(None) => rsx! {},
                    }
                }
                if let Some(result) = &preview_ready {
                    if result.errors.is_empty() && done.is_none() {
                        div { class: "leg-form-actions",
                            button {
                                class: "leg-btn",
                                type: "button",
                                disabled: committing,
                                onclick: move |_| {
                                    if let (Some(owner), Some(digest), Some(rows)) =
                                        (commit_owner.clone(), commit_digest.clone(), commit_rows.clone())
                                    {
                                        if uncertain_commit {
                                            let held = commit_intent.read().clone();
                                            let held_same = matches!(&held, Some(seen) if seen.owner == owner && seen.digest == digest && seen.rows == rows);
                                            if held_same {
                                                validation.set(None);
                                                let mut r = commit;
                                                r.restart();
                                                return;
                                            }
                                            if held.is_some() {
                                                validation.set(Some(
                                                    "Try again with the same preview, or preview the Thailand drafts again.".to_owned(),
                                                ));
                                                return;
                                            }
                                        }
                                        match new_intent_nonce().and_then(|nonce| {
                                            thailand_commit_key(&owner, &digest, &nonce)
                                        }) {
                                            Some(key) => {
                                                validation.set(None);
                                                commit_intent.set(Some(ThailandCommitIntent {
                                                    owner,
                                                    rows,
                                                    digest,
                                                    key,
                                                }));
                                                let mut r = commit;
                                                r.restart();
                                            }
                                            None => validation.set(Some(
                                                "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                            )),
                                        }
                                    }
                                },
                                "Import reviewed Thailand drafts"
                            }
                        }
                    }
                }
                if committing {
                    p { class: "leg-muted", "Importing…" }
                }
                if let Some(error) = &commit_error {
                    {fail_block(error, retry_commit)}
                }
                if let Some(done) = &done {
                    p { class: "leg-muted", "Imported {done.ids.len()} Thailand drafts: {done.ids.join(\", \")}" }
                }
            }
        }
    }
}

fn report_register_block(row: &ReportRegister) -> Element {
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Register" } dd { "{row.kind}" } }
                div { class: "leg-field", dt { "Status" } dd { "{row.state}" } }
                div { class: "leg-field", dt { "Items" } dd { "{row.count}" } }
                div { class: "leg-field", dt { "Overdue" } dd { "{row.overdue}" } }
                div { class: "leg-field", dt { "SLA breached" } dd { "{row.sla_breached}" } }
            }
        }
    }
}

fn report_upcoming_block(row: &ReportUpcoming) -> Element {
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Title" } dd { "{row.title}" } }
                div { class: "leg-field", dt { "Register" } dd { "{row.kind}" } }
                div { class: "leg-field", dt { "Due date" } dd { "{row.due_date}" } }
                div { class: "leg-field", dt { "Owner" } dd { "{row.owner_id}" } }
                div { class: "leg-field", dt { "Status" } dd { "{row.state}" } }
            }
            p { class: "leg-muted", "{row.id}" }
        }
    }
}

fn report_workflow_row(row: &ReportWorkflowRow) -> Element {
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Status" } dd { "{row.state}" } }
                div { class: "leg-field", dt { "Items" } dd { "{row.count}" } }
                div { class: "leg-field", dt { "Overdue" } dd { "{row.overdue}" } }
            }
        }
    }
}

fn report_cost_block(row: &ReportCost) -> Element {
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Currency" } dd { "{row.currency}" } }
                div { class: "leg-field", dt { "Budget (minor units)" } dd { "{row.budget_minor}" } }
                div { class: "leg-field", dt { "Recorded fees (minor units)" } dd { "{row.fees_minor}" } }
            }
        }
    }
}

fn report_access_block(row: &ReportAccess) -> Element {
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Title" } dd { "{row.title}" } }
                div { class: "leg-field", dt { "Classification" } dd { "{row.classification}" } }
                div { class: "leg-field", dt { "Members" } dd { "{row.members}" } }
                div { class: "leg-field", dt { "Live external shares" } dd { "{row.external_shares}" } }
            }
            p { class: "leg-muted", "{row.id}" }
        }
    }
}

fn report_job_block(row: &ReportJob) -> Element {
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Kind" } dd { "{row.kind}" } }
                div { class: "leg-field", dt { "Status" } dd { "{row.state}" } }
                div { class: "leg-field", dt { "Attempts" } dd { "{row.attempts}" } }
                div { class: "leg-field", dt { "Queued at" } dd { "{row.created_at}" } }
            }
            if let Some(message) = &row.error {
                p { class: "leg-error", role: "alert", "{message}" }
            }
            p { class: "leg-muted", "{row.id} · {row.item_id}" }
        }
    }
}

fn report_invitation_block(row: &ReportInvitation) -> Element {
    rsx! {
        article {
            dl { class: "leg-fields",
                div { class: "leg-field", dt { "Status" } dd { "{row.state}" } }
                div { class: "leg-field", dt { "Attempts" } dd { "{row.attempts}" } }
                div { class: "leg-field", dt { "Queued at" } dd { "{row.created_at}" } }
            }
            if let Some(message) = &row.error {
                p { class: "leg-error", role: "alert", "{message}" }
            }
            p { class: "leg-muted", "{row.id} · {row.item_id}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn ReportsList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let reports = use_resource(move || {
        let p = first.clone();
        async move { p.list_reports().await }
    });
    let got = reports.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = reports;
        r.restart();
    });
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Reports", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal reports",
                h2 { class: "leg-h2", "Reports" }
                p { class: "leg-muted", "Register status, upcoming deadlines, workflow status, counsel costs, access and processing activity. Results follow your current record permissions." }
                div { class: "leg-form-actions",
                    button {
                        class: "leg-btn",
                        type: "button",
                        onclick: move |_| {
                            let mut r = reports;
                            r.restart();
                        },
                        "Refresh reports"
                    }
                }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(result) => rsx! {
                        p { class: "leg-muted", "As of {result.as_of}. Results follow your current record permissions." }
                        if result.registers.is_empty()
                            && result.upcoming.is_empty()
                            && result.workflows.iter().all(|group| group.rows.is_empty())
                            && result.costs.is_empty()
                            && result.access.is_empty()
                            && result.jobs.is_empty()
                            && result.invitations.is_empty()
                        {
                            div { class: "leg-empty",
                                p { class: "leg-empty-title", "No matching records" }
                                p { class: "leg-muted", "Nothing in your permitted Legal records matches these reports yet." }
                            }
                        }
                        if !result.registers.is_empty() {
                            h3 { class: "leg-h2", "Register status and SLA" }
                            div { class: "leg-rows",
                                for row in result.registers.clone() {
                                    {report_register_block(&row)}
                                }
                            }
                        }
                        if !result.upcoming.is_empty() {
                            h3 { class: "leg-h2", "Due within 90 days" }
                            div { class: "leg-rows",
                                for row in result.upcoming.clone() {
                                    {report_upcoming_block(&row)}
                                }
                            }
                        }
                        if result.workflows.iter().any(|group| !group.rows.is_empty()) {
                            h3 { class: "leg-h2", "Workflow status" }
                            for group in result.workflows.clone() {
                                if !group.rows.is_empty() {
                                    h4 { class: "leg-h2", "{group.category.replace('_', \" \")}" }
                                    div { class: "leg-rows",
                                        for row in group.rows.clone() {
                                            {report_workflow_row(&row)}
                                        }
                                    }
                                }
                            }
                        }
                        if !result.costs.is_empty() {
                            h3 { class: "leg-h2", "Outside counsel budget and fees" }
                            div { class: "leg-rows",
                                for row in result.costs.clone() {
                                    {report_cost_block(&row)}
                                }
                            }
                        }
                        if !result.access.is_empty() {
                            h3 { class: "leg-h2", "Access review" }
                            div { class: "leg-rows",
                                for row in result.access.clone() {
                                    {report_access_block(&row)}
                                }
                            }
                        }
                        if !result.jobs.is_empty() {
                            h3 { class: "leg-h2", "Document processing" }
                            div { class: "leg-rows",
                                for row in result.jobs.clone() {
                                    {report_job_block(&row)}
                                }
                            }
                        }
                        if !result.invitations.is_empty() {
                            h3 { class: "leg-h2", "External invitations" }
                            div { class: "leg-rows",
                                for row in result.invitations.clone() {
                                    {report_invitation_block(&row)}
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[derive(Clone)]
struct SubmitIntent {
    scope_version: String,
    software_version: String,
    configuration_revision: i64,
    setup_version: i64,
    reason: String,
    evidence: Vec<ReleaseEvidence>,
    key: String,
}

#[derive(Clone)]
struct ReviewIntent {
    id: String,
    criterion_id: String,
    state: String,
    reason: String,
    expected_version: i64,
    key: String,
}

#[derive(Clone)]
struct RevokeIntent {
    id: String,
    reason: String,
    expected_version: i64,
    key: String,
}

fn set_at(values: &mut Vec<String>, at: usize, value: String) {
    if values.len() <= at {
        values.resize(at + 1, String::new());
    }
    values[at] = value;
}

fn at(values: &[String], index: usize) -> String {
    values.get(index).cloned().unwrap_or_default()
}

fn choice(values: &[String], index: usize) -> String {
    if at(values, index) == "passed" {
        "passed".to_owned()
    } else {
        "pending".to_owned()
    }
}

fn release_gate_block(gate: &ReleaseGate) -> Element {
    let mut bits = vec![gate.owner.clone(), gate.state.clone()];
    if let Some(reviewer) = &gate.reviewer_id {
        bits.push(format!("reviewed by {reviewer}"));
    }
    rsx! {
        div { class: "leg-row",
            span {
                span { class: "leg-row-title", "{gate.label}" }
                span { class: "leg-row-sub", "{bits.join(\" · \")}" }
            }
            span { class: "leg-row-amount", "{gate.permission}" }
        }
        if let Some(reason) = &gate.reason {
            p { class: "leg-muted", "Review reason: {reason}" }
        }
    }
}

fn runtime_block(health: &RuntimeHealth) -> Element {
    let ready_line = if health.company_ready {
        "Company operations eligible"
    } else {
        "Company operations are gated"
    };
    rsx! {
        h3 { class: "leg-h2", "Legal worker" }
        p { class: "leg-muted", "{ready_line}" }
        p { class: "leg-muted", "{health.notice}" }
        if health.tasks.is_empty() {
            p { class: "leg-muted", "No worker heartbeat recorded yet." }
        }
        div { class: "leg-rows",
            for task in health.tasks.clone() {
                div { class: "leg-row", key: "{task.task}",
                    span {
                        span { class: "leg-row-title", "{task.task.replace('_', \" \")}" }
                        if task.stale {
                            span { class: "leg-row-sub", "Heartbeat overdue · {task.failure_count} failures" }
                        }
                        if !task.stale {
                            span { class: "leg-row-sub", "Recent heartbeat · {task.failure_count} failures" }
                        }
                    }
                    if let Some(error) = &task.last_error {
                        span { class: "leg-row-amount", "{error}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ReleasesList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let status_port = port.clone();
    let status = use_resource(move || {
        let p = status_port.clone();
        async move { p.release_status().await }
    });
    let runtime_port = port.clone();
    let runtime = use_resource(move || {
        let p = runtime_port.clone();
        async move { p.runtime_health().await }
    });
    let mut summaries = use_signal(Vec::<String>::new);
    let mut references = use_signal(Vec::<String>::new);
    let mut digests = use_signal(Vec::<String>::new);
    let mut submit_reason = use_signal(String::new);
    let mut submit_validation = use_signal(|| None::<String>);
    let mut submit_intent = use_signal(|| None::<SubmitIntent>);
    let mut review_reasons = use_signal(Vec::<String>::new);
    let mut review_states = use_signal(Vec::<String>::new);
    let mut review_validation = use_signal(|| None::<String>);
    let mut review_intent = use_signal(|| None::<ReviewIntent>);
    let mut revoke_reason = use_signal(String::new);
    let mut revoke_validation = use_signal(|| None::<String>);
    let mut revoke_intent = use_signal(|| None::<RevokeIntent>);
    let submit_port = port.clone();
    let submitted = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match submit_intent.read().clone() {
                Some(intent) => {
                    p.submit_release_exact(
                        &intent.scope_version,
                        &intent.software_version,
                        intent.configuration_revision,
                        intent.setup_version,
                        &intent.reason,
                        &intent.evidence,
                        &intent.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let review_port = port.clone();
    let reviewed = use_resource(move || {
        let p = review_port.clone();
        async move {
            match review_intent.read().clone() {
                Some(intent) => {
                    p.review_release_exact(
                        &intent.id,
                        &intent.criterion_id,
                        &intent.state,
                        &intent.reason,
                        intent.expected_version,
                        &intent.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let revoke_port = port.clone();
    let revoked = use_resource(move || {
        let p = revoke_port.clone();
        async move {
            match revoke_intent.read().clone() {
                Some(intent) => {
                    p.revoke_release_exact(
                        &intent.id,
                        &intent.reason,
                        intent.expected_version,
                        &intent.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got_status = status.read();
    let got_runtime = runtime.read();
    let status_now: Option<ReleaseStatus> = match (*got_status).as_ref() {
        Some(Ok(result)) => Some(result.clone()),
        _ => None,
    };
    let retry_status = Callback::new(move |_: ()| {
        let mut r = status;
        r.restart();
    });
    let retry_runtime = Callback::new(move |_: ()| {
        let mut r = runtime;
        r.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut r = submitted;
        r.restart();
    });
    let retry_review = Callback::new(move |_: ()| {
        let mut r = reviewed;
        r.restart();
    });
    let retry_revoke = Callback::new(move |_: ()| {
        let mut r = revoked;
        r.restart();
    });
    let got_submitted = submitted.read();
    let submit_intent_now = submit_intent.read().clone();
    let (submit_done, submit_error) = match ((*got_submitted).as_ref(), submit_intent_now.as_ref())
    {
        (Some(Ok(Some(done))), Some(intent))
            if done.version == 1
                && done.state == "pending"
                && !done.id.is_empty()
                && intent.evidence.len() == 7 =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = submit_intent_now.is_some()
        && submit_done.is_none()
        && submit_error.is_none()
        && (*got_submitted).is_none();
    let got_reviewed = reviewed.read();
    let review_intent_now = review_intent.read().clone();
    let (review_done, review_error) = match ((*got_reviewed).as_ref(), review_intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(intent))
            if done.id == intent.id
                && done.criterion_id == intent.criterion_id
                && done.state == intent.state
                && intent.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let reviewing = review_intent_now.is_some()
        && review_done.is_none()
        && review_error.is_none()
        && (*got_reviewed).is_none();
    let got_revoked = revoked.read();
    let revoke_intent_now = revoke_intent.read().clone();
    let (revoke_done, revoke_error) = match ((*got_revoked).as_ref(), revoke_intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(intent))
            if done.id == intent.id
                && done.state == "pending"
                && intent.expected_version.checked_add(1) == Some(done.version) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let revoking = revoke_intent_now.is_some()
        && revoke_done.is_none()
        && revoke_error.is_none()
        && (*got_revoked).is_none();
    let uncertain_submit = submit_intent_now.is_some()
        && submit_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let uncertain_review = review_intent_now.is_some()
        && review_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let uncertain_revoke = revoke_intent_now.is_some()
        && revoke_error
            .as_ref()
            .is_some_and(|error| retryable(error));
    let release_now = status_now.as_ref().and_then(|ready| ready.release.clone());
    let review_open = release_now
        .as_ref()
        .is_some_and(|release| release.revoked_at.is_none());
    let release_id_now = release_now.as_ref().map(|release| release.id.clone());
    let release_version_now = release_now.as_ref().map(|release| release.version);
    let submit_eligible = status_now.as_ref().is_some_and(|ready| {
        ready.inputs.software_version != "unbuilt" && ready.inputs.setup_accepted
    });
    let submit_inputs_now = status_now.as_ref().map(|ready| {
        (
            ready.inputs.scope_version.clone(),
            ready.inputs.software_version.clone(),
            ready.inputs.configuration_revision,
            ready.inputs.setup_version,
        )
    });
    let gates_now: Vec<ReleaseGate> = status_now
        .as_ref()
        .map(|ready| ready.gates.clone())
        .unwrap_or_default();
    let summaries_now = summaries.read().clone();
    let references_now = references.read().clone();
    let digests_now = digests.read().clone();
    let submit_reason_now = submit_reason.read().clone();
    let submit_validation_now = submit_validation.read().clone();
    let review_reasons_now = review_reasons.read().clone();
    let review_states_now = review_states.read().clone();
    let review_validation_now = review_validation.read().clone();
    let revoke_reason_now = revoke_reason.read().clone();
    let revoke_validation_now = revoke_validation.read().clone();
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Releases", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal releases",
                h2 { class: "leg-h2", "Company release acceptance" }
                p { class: "leg-muted", "Legal opens separately for each Company after independent acceptance of the current build, configuration and evidence. A different person with each gate permission records every acceptance decision." }
                div { class: "leg-form-actions",
                    button {
                        class: "leg-btn",
                        type: "button",
                        onclick: move |_| {
                            let mut r = status;
                            r.restart();
                            let mut h = runtime;
                            h.restart();
                        },
                        "Refresh release status"
                    }
                }
                match view((*got_status).as_ref()) {
                    View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_status),
                    View::Ready(result) => rsx! {
                        if result.state == "passed" {
                            p { class: "leg-muted", "Company release accepted · {result.inputs.scope_version}" }
                        }
                        if result.state != "passed" {
                            p { class: "leg-muted", "Company release pending · {result.inputs.scope_version}" }
                        }
                        div { class: "leg-rows",
                            div { class: "leg-row",
                                span { class: "leg-row-title", "Build" }
                                span { class: "leg-row-amount", "{result.inputs.software_version}" }
                            }
                            div { class: "leg-row",
                                span { class: "leg-row-title", "Configuration revision" }
                                span { class: "leg-row-amount", "{result.inputs.configuration_revision}" }
                            }
                            div { class: "leg-row",
                                span { class: "leg-row-title", "Company setup" }
                                if result.inputs.setup_accepted {
                                    span { class: "leg-row-amount", "Independently accepted" }
                                }
                                if !result.inputs.setup_accepted {
                                    span { class: "leg-row-amount", "Acceptance pending" }
                                }
                            }
                        }
                        if !result.blockers.is_empty() {
                            div { class: "leg-rows",
                                for blocker in result.blockers.clone() {
                                    p { class: "leg-muted", "{blocker}" }
                                }
                            }
                        }
                        if let Some(release) = &result.release {
                            p { class: "leg-muted", "Submitted by {release.requested_by} · version {release.version} · {release.software_version}" }
                            if release.revoked_at.is_some() {
                                p { class: "leg-muted", "This release acceptance was revoked." }
                            }
                        }
                        h3 { class: "leg-h2", "Acceptance gates" }
                        div { class: "leg-rows",
                            for gate in result.gates.clone() {
                                {release_gate_block(&gate)}
                            }
                        }
                        if review_open {
                            if let Some(message) = &review_validation_now {
                                p { class: "leg-error", role: "alert", "{message}" }
                            }
                            for (index, gate) in result.gates.clone().into_iter().enumerate() {
                                { let release_id = release_id_now.clone(); let gate_id = gate.id.clone(); rsx! {
                                label { class: "leg-form-label", key: "review-{gate.id}",
                                    "Acceptance decision — {gate.label}"
                                    select {
                                        class: "leg-input",
                                        value: "{choice(&review_states_now, index)}",
                                        disabled: reviewing,
                                        onchange: move |event| {
                                            let mut values = review_states.read().clone();
                                            set_at(&mut values, index, event.value());
                                            review_states.set(values);
                                        },
                                        option { value: "pending", "Pending or needs corrections" }
                                        option { value: "passed", "Accept reviewed evidence" }
                                    }
                                }
                                label { class: "leg-form-label",
                                    "Independent review reason"
                                    textarea {
                                        class: "leg-input",
                                        value: "{at(&review_reasons_now, index)}",
                                        disabled: reviewing,
                                        oninput: move |event| {
                                            let mut values = review_reasons.read().clone();
                                            set_at(&mut values, index, event.value());
                                            review_reasons.set(values);
                                        },
                                    }
                                }
                                div { class: "leg-form-actions",
                                    button {
                                        class: "leg-btn",
                                        type: "button",
                                        disabled: reviewing,
                                        onclick: move |_| {
                                            let raw = at(&review_reasons.read().clone(), index);
                                            match checked_release_reason(&raw) {
                                                None => review_validation.set(Some(
                                                    "Record an independent review reason between 3 and 2000 characters.".to_owned(),
                                                )),
                                                Some(reason) => {
                                                    let state = choice(&review_states.read().clone(), index);
                                                    if uncertain_review {
                                                        let held = review_intent.read().clone();
                                                        let held_same = matches!(&held, Some(seen) if Some(&seen.id) == release_id.as_ref() && Some(seen.expected_version) == release_version_now && seen.criterion_id == gate_id && seen.state == state && seen.reason == reason);
                                                        if held_same {
                                                            review_validation.set(None);
                                                            let mut r = reviewed;
                                                            r.restart();
                                                            return;
                                                        }
                                                        if held.is_some() {
                                                            review_validation.set(Some(
                                                                "Try again with the same details, or refresh release status.".to_owned(),
                                                            ));
                                                            return;
                                                        }
                                                    }
                                                    let key = match (&release_id, release_version_now) {
                                                        (Some(id), Some(version)) => new_intent_nonce().and_then(|nonce| {
                                                            release_review_key(id, version, &gate_id, &state, &reason, &nonce)
                                                        }),
                                                        _ => None,
                                                    };
                                                    match (release_id.clone(), release_version_now, key) {
                                                        (Some(id), Some(version), Some(key)) => {
                                                            review_validation.set(None);
                                                            review_intent.set(Some(ReviewIntent {
                                                                id,
                                                                criterion_id: gate_id.clone(),
                                                                state,
                                                                reason,
                                                                expected_version: version,
                                                                key,
                                                            }));
                                                            let mut r = reviewed;
                                                            r.restart();
                                                        }
                                                        _ => review_validation.set(Some(
                                                            "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                        )),
                                                    }
                                                }
                                            }
                                        },
                                        "Record acceptance decision"
                                    }
                                }
                                } }
                            }
                            if reviewing {
                                p { class: "leg-muted", "Recording acceptance decision…" }
                            }
                            if let Some(error) = &review_error {
                                {fail_block(error, retry_review)}
                            }
                            if let Some(done) = &review_done {
                                p { class: "leg-done", "Recorded {done.state} for {done.criterion_id} — release version {done.version}. Refresh release status before recording the next gate." }
                            }
                        }
                        if submit_eligible {
                            h3 { class: "leg-h2", "Submit evidence for a new Company release" }
                            p { class: "leg-muted", "A Company administrator submits retained evidence; a different person with each review permission accepts it. Owner rehearsal does not certify legal content." }
                            for (index, gate) in result.gates.clone().into_iter().enumerate() {
                                div { class: "leg-transition", key: "evidence-{gate.id}",
                                    p { class: "leg-muted", "{gate.owner} — {gate.label}" }
                                    label { class: "leg-form-label",
                                        "Evidence summary"
                                        textarea {
                                            class: "leg-input",
                                            value: "{at(&summaries_now, index)}",
                                            disabled: submitting,
                                            oninput: move |event| {
                                                let mut values = summaries.read().clone();
                                                set_at(&mut values, index, event.value());
                                                summaries.set(values);
                                            },
                                        }
                                    }
                                    label { class: "leg-form-label",
                                        "Retained evidence reference"
                                        input {
                                            class: "leg-input",
                                            type: "text",
                                            value: "{at(&references_now, index)}",
                                            disabled: submitting,
                                            oninput: move |event| {
                                                let mut values = references.read().clone();
                                                set_at(&mut values, index, event.value());
                                                references.set(values);
                                            },
                                        }
                                    }
                                    label { class: "leg-form-label",
                                        "Evidence SHA-256"
                                        input {
                                            class: "leg-input",
                                            type: "text",
                                            value: "{at(&digests_now, index)}",
                                            disabled: submitting,
                                            oninput: move |event| {
                                                let mut values = digests.read().clone();
                                                set_at(&mut values, index, event.value());
                                                digests.set(values);
                                            },
                                        }
                                    }
                                }
                            }
                            label { class: "leg-form-label",
                                "Release submission reason"
                                textarea {
                                    class: "leg-input",
                                    value: "{submit_reason_now}",
                                    disabled: submitting,
                                    oninput: move |event| submit_reason.set(event.value()),
                                }
                            }
                            if let Some(message) = &submit_validation_now {
                                p { class: "leg-error", role: "alert", "{message}" }
                            }
                            div { class: "leg-form-actions",
                                button {
                                    class: "leg-btn",
                                    type: "button",
                                    disabled: submitting,
                                    onclick: move |_| {
                                        let entries: Vec<ReleaseEvidence> = gates_now
                                            .iter()
                                            .enumerate()
                                            .map(|(at_index, gate)| ReleaseEvidence {
                                                criterion_id: gate.id.clone(),
                                                summary: at(&summaries.read().clone(), at_index),
                                                reference: at(&references.read().clone(), at_index),
                                                sha256: at(&digests.read().clone(), at_index),
                                            })
                                            .collect();
                                        let checked = checked_release_reason(&submit_reason.read().clone())
                                            .and_then(|reason| {
                                                checked_release_evidence(&entries).map(|evidence| (reason, evidence))
                                            });
                                        match (checked, submit_inputs_now.clone()) {
                                            (Some((reason, evidence)), Some((scope_version, software_version, configuration_revision, setup_version))) => {
                                                if uncertain_submit {
                                                    let held = submit_intent.read().clone();
                                                    let held_same = matches!(&held, Some(seen) if seen.scope_version == scope_version && seen.software_version == software_version && seen.configuration_revision == configuration_revision && seen.setup_version == setup_version && seen.reason == reason && seen.evidence == evidence);
                                                    if held_same {
                                                        submit_validation.set(None);
                                                        let mut r = submitted;
                                                        r.restart();
                                                        return;
                                                    }
                                                    if held.is_some() {
                                                        submit_validation.set(Some(
                                                            "Try again with the same details, or refresh release status.".to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                }
                                                let key = new_intent_nonce().and_then(|nonce| {
                                                    release_submit_key(
                                                        &scope_version,
                                                        &software_version,
                                                        configuration_revision,
                                                        setup_version,
                                                        &reason,
                                                        &evidence,
                                                        &nonce,
                                                    )
                                                });
                                                match key {
                                                    Some(key) => {
                                                        submit_validation.set(None);
                                                        submit_intent.set(Some(SubmitIntent {
                                                            scope_version,
                                                            software_version,
                                                            configuration_revision,
                                                            setup_version,
                                                            reason,
                                                            evidence,
                                                            key,
                                                        }));
                                                        let mut r = submitted;
                                                        r.restart();
                                                    }
                                                    None => submit_validation.set(Some(
                                                        "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                    )),
                                                }
                                            }
                                            _ => submit_validation.set(Some(
                                                "Supply evidence for every acceptance criterion and a submission reason between 3 and 2000 characters.".to_owned(),
                                            )),
                                        }
                                    },
                                    if submitting { "Submitting…" } else { "Submit Company release for independent review" }
                                }
                            }
                            if let Some(error) = &submit_error {
                                {fail_block(error, retry_submit)}
                            }
                            if let Some(done) = &submit_done {
                                p { class: "leg-done", "Submitted release {done.id} for independent review — version {done.version}. Refresh release status to see its gates." }
                            }
                        }
                        if !submit_eligible {
                            p { class: "leg-muted", "Release submission opens once the build is an isolated production release and Company setup is accepted." }
                        }
                        if review_open {
                            h3 { class: "leg-h2", "Close the release gate" }
                            label { class: "leg-form-label",
                                "Reason to close the release gate"
                                textarea {
                                    class: "leg-input",
                                    value: "{revoke_reason_now}",
                                    disabled: revoking,
                                    oninput: move |event| revoke_reason.set(event.value()),
                                }
                            }
                            if let Some(message) = &revoke_validation_now {
                                p { class: "leg-error", role: "alert", "{message}" }
                            }
                            div { class: "leg-form-actions",
                                button {
                                    class: "leg-btn",
                                    type: "button",
                                    disabled: revoking,
                                    onclick: move |_| {
                                        match checked_release_reason(&revoke_reason.read().clone()) {
                                            None => revoke_validation.set(Some(
                                                "Record a reason between 3 and 2000 characters.".to_owned(),
                                            )),
                                            Some(reason) => {
                                                let release_id = release_id_now.clone();
                                                if uncertain_revoke {
                                                    let held = revoke_intent.read().clone();
                                                    let held_same = matches!(&held, Some(seen) if Some(&seen.id) == release_id.as_ref() && Some(seen.expected_version) == release_version_now && seen.reason == reason);
                                                    if held_same {
                                                        revoke_validation.set(None);
                                                        let mut r = revoked;
                                                        r.restart();
                                                        return;
                                                    }
                                                    if held.is_some() {
                                                        revoke_validation.set(Some(
                                                            "Try again with the same details, or refresh release status.".to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                }
                                                let key = match (&release_id, release_version_now) {
                                                    (Some(id), Some(version)) => new_intent_nonce().and_then(|nonce| {
                                                        release_revoke_key(id, version, &reason, &nonce)
                                                    }),
                                                    _ => None,
                                                };
                                                match (release_id, release_version_now, key) {
                                                    (Some(id), Some(version), Some(key)) => {
                                                        revoke_validation.set(None);
                                                        revoke_intent.set(Some(RevokeIntent {
                                                            id,
                                                            reason,
                                                            expected_version: version,
                                                            key,
                                                        }));
                                                        let mut r = revoked;
                                                        r.restart();
                                                    }
                                                    _ => revoke_validation.set(Some(
                                                        "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
                                                    )),
                                                }
                                            }
                                        }
                                    },
                                    if revoking { "Revoking…" } else { "Revoke Company release acceptance" }
                                }
                            }
                            if let Some(error) = &revoke_error {
                                {fail_block(error, retry_revoke)}
                            }
                            if let Some(done) = &revoke_done {
                                p { class: "leg-done", "Release acceptance revoked — version {done.version}. Refresh release status to confirm the gate is closed." }
                            }
                        }
                    },
                }
                match view((*got_runtime).as_ref()) {
                    View::Wait => rsx! { p { class: "leg-muted", "Loading worker health…" } },
                    View::Fail(error) => fail_block(error, retry_runtime),
                    View::Ready(result) => runtime_block(result),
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

#[allow(non_snake_case)]
pub fn KindCreate(port: Arc<dyn LegalPort>, holding_slug: String, kind: &'static str) -> Element {
    let name = kind_name(kind);
    let title = kind_title(kind);
    let mut created = use_signal(|| None::<String>);
    let created_now = created.read().clone();
    let on_created = Callback::new(move |id: String| created.set(Some(id)));
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "leg-card", aria_label: "Create {name}",
                CreateForm {
                    port: FormPort(port.clone()),
                    kind,
                    on_saved: on_created,
                }
                if let Some(id) = &created_now {
                    p { class: "leg-muted", role: "status", "{name} {id} created. Open it from the {title} list." }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{
        DestructionRequest, Fut, LawCorpus, LawSource, RecordComment, RecordDocument,
        RecordEvent, RecordHold, RecordLink, RecordMember, RecordShare, RetentionPolicy,
        RetentionState,
    };
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};

    fn sample_record() -> LegalRecord {
        LegalRecord {
            id: "r1".to_owned(),
            kind: "request".to_owned(),
            title: "Review NDA".to_owned(),
            description: "Review NDA description".to_owned(),
            classification: "confidential".to_owned(),
            jurisdiction: "Thailand".to_owned(),
            priority: "high".to_owned(),
            due_date: "2026-01-31".to_owned(),
            owner_id: "u1".to_owned(),
            state: "active".to_owned(),
        }
    }

    fn sample_activity() -> RecordActivity {
        RecordActivity {
            id: "r1".to_owned(),
            version: 4,
            state: "active".to_owned(),
            can_edit: true,
            can_hold: true,
            can_release_hold: true,
            can_share: true,
            documents: vec![RecordDocument {
                id: "d1".to_owned(),
                name: "nda.txt".to_owned(),
                version: 1,
                checksum: "abc123".to_owned(),
                locked: false,
                created_by: "u1".to_owned(),
                created_at: 1,
            }],
            comments: vec![RecordComment {
                id: "c1".to_owned(),
                body: "Review note".to_owned(),
                visibility: "internal".to_owned(),
                created_by: "u1".to_owned(),
                created_at: 1,
            }],
            links: vec![RecordLink {
                target_id: "m1".to_owned(),
                relation: "related".to_owned(),
                title: "Linked matter".to_owned(),
            }],
            holds: vec![RecordHold {
                id: "h1".to_owned(),
                reason: "Preserve filing".to_owned(),
                state: "active".to_owned(),
                direct: true,
                acknowledged_at: None,
            }],
            members: vec![RecordMember {
                user_id: "u2".to_owned(),
                access: "read".to_owned(),
            }],
            shares: vec![RecordShare {
                id: "s1".to_owned(),
                email: "outside@example.test".to_owned(),
                document_id: "d1".to_owned(),
                user_id: None,
                expires_at: 9_999_999_999,
                revoked_at: None,
            }],
            events: vec![RecordEvent {
                id: "e1".to_owned(),
                action: "created".to_owned(),
                actor_id: "u1".to_owned(),
                note: "opened".to_owned(),
                version: 1,
                created_at: 1,
            }],
        }
    }

    #[derive(Clone)]
    struct Fake {
        activity: Result<Option<RecordActivity>, LegalError>,
    }

    impl LegalPort for Fake {
        fn list_kind<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
            let items = if kind == "request" {
                vec![sample_record()]
            } else {
                Vec::new()
            };
            Box::pin(async move {
                Ok(RecordPage {
                    total: items.len() as i64,
                    items,
                    page,
                    has_more: false,
                })
            })
        }

        fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
            let found = if kind == "request" && id == "r1" {
                Some(LegalDetail {
                    record: sample_record(),
                    doc_count: 1,
                    event_count: 1,
                    comment_count: 1,
                })
            } else {
                None
            };
            Box::pin(async move { Ok(found) })
        }

        fn activity_kind<'a>(
            &'a self,
            _kind: &'a str,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordActivity>> {
            let activity = self.activity.clone();
            Box::pin(async move { activity })
        }
    }

    #[derive(Clone)]
    struct Port(Arc<dyn LegalPort>);

    impl PartialEq for Port {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq)]
    struct Props {
        port: Port,
    }

    fn root(props: Props) -> Element {
        KindRecord(props.port.0, "acme".to_owned(), "request", "r1".to_owned())
    }

    fn collect(out: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => out.push(value.clone()),
                _ => {}
            }
        }
    }

    fn render(fake: Fake) -> Vec<String> {
        let props = Props {
            port: Port(Arc::new(fake)),
        };
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(root, props);
        let mut out = Vec::new();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    fn assert_has(texts: &[String], needle: &str) {
        assert!(
            texts.iter().any(|text| text.contains(needle)),
            "missing {needle:?} in {texts:?}"
        );
    }

    fn assert_lacks(texts: &[String], needle: &str) {
        assert!(
            !texts.iter().any(|text| text.contains(needle)),
            "unexpected {needle:?} in {texts:?}"
        );
    }

    #[test]
    fn activity_for_matches_only_picked_id() {
        let ready = Ok(Some(sample_activity()));
        assert_eq!(activity_for(Some(&ready), "r1"), Some(sample_activity()));
        assert_eq!(activity_for(Some(&ready), "r2"), None);
        assert_eq!(activity_for(None, "r1"), None);
        let missing = Ok(None);
        assert_eq!(activity_for(Some(&missing), "r1"), None);
        let failed = Err(LegalError::Forbidden);
        assert_eq!(activity_for(Some(&failed), "r1"), None);
    }

    #[test]
    fn record_detail_renders_activity_and_all_action_forms() {
        let texts = render(Fake {
            activity: Ok(Some(sample_activity())),
        });
        assert_has(&texts, "Review NDA");
        assert_has(&texts, "Record activity");
        assert_has(&texts, "nda.txt");
        assert_has(&texts, "Review note");
        assert_has(&texts, "Linked matter");
        assert_has(&texts, "Preserve filing");
        assert_has(&texts, "u2");
        assert_has(&texts, "outside@example.test");
        assert_has(&texts, "created");
        assert_has(&texts, "Change state");
        assert_has(&texts, "Owner");
        assert_has(&texts, "Comments");
        assert_has(&texts, "Links");
        assert_has(&texts, "Documents");
        assert_has(&texts, "Preservation hold");
        assert_has(&texts, "Hold release");
        assert_has(&texts, "Record access");
        assert_has(&texts, "External sharing");
        assert_has(&texts, "Hold acknowledgement");
    }

    fn sample_contract_record() -> LegalRecord {
        LegalRecord {
            id: "c1".to_owned(),
            kind: "contract".to_owned(),
            title: "MSA Acme".to_owned(),
            description: "MSA Acme description".to_owned(),
            classification: "confidential".to_owned(),
            jurisdiction: "Thailand".to_owned(),
            priority: "normal".to_owned(),
            due_date: "2026-01-15".to_owned(),
            owner_id: "u1".to_owned(),
            state: "active".to_owned(),
        }
    }

    struct ContractFake;

    impl LegalPort for ContractFake {
        fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
            Box::pin(async move {
                Ok(RecordPage {
                    total: 0,
                    items: Vec::new(),
                    page,
                    has_more: false,
                })
            })
        }

        fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
            let found = if kind == "contract" && id == "c1" {
                Some(LegalDetail {
                    record: sample_contract_record(),
                    doc_count: 0,
                    event_count: 0,
                    comment_count: 0,
                })
            } else {
                None
            };
            Box::pin(async move { Ok(found) })
        }

        fn activity_kind<'a>(
            &'a self,
            _kind: &'a str,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordActivity>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn contract_root(props: Props) -> Element {
        KindRecord(props.port.0, "acme".to_owned(), "contract", "c1".to_owned())
    }

    fn render_contract() -> Vec<String> {
        let props = Props {
            port: Port(Arc::new(ContractFake)),
        };
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(contract_root, props);
        let mut out = Vec::new();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    #[test]
    fn contract_record_renders_revision_draft_form() {
        let texts = render_contract();
        assert_has(&texts, "MSA Acme");
        assert_has(&texts, "Revision draft");
        assert_has(&texts, "Create revision draft…");
    }

    fn sample_record_with(id: &str, kind: &str, state: &str) -> LegalRecord {
        LegalRecord {
            id: id.to_owned(),
            kind: kind.to_owned(),
            title: format!("Title {id}"),
            description: "d".to_owned(),
            classification: "confidential".to_owned(),
            jurisdiction: "Thailand".to_owned(),
            priority: "normal".to_owned(),
            due_date: String::new(),
            owner_id: "u1".to_owned(),
            state: state.to_owned(),
        }
    }

    struct DraftContractFake;

    impl LegalPort for DraftContractFake {
        fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
            Box::pin(async move {
                Ok(RecordPage {
                    total: 0,
                    items: Vec::new(),
                    page,
                    has_more: false,
                })
            })
        }

        fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
            let found = if kind == "contract" && id == "c1" {
                let mut record = sample_contract_record();
                record.state = "draft".to_owned();
                Some(LegalDetail {
                    record,
                    doc_count: 0,
                    event_count: 0,
                    comment_count: 0,
                })
            } else {
                None
            };
            Box::pin(async move { Ok(found) })
        }

        fn activity_kind<'a>(
            &'a self,
            _kind: &'a str,
            _id: &'a str,
        ) -> Fut<'a, Option<RecordActivity>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn render_draft_contract() -> Vec<String> {
        let props = Props {
            port: Port(Arc::new(DraftContractFake)),
        };
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(contract_root, props);
        let mut out = Vec::new();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    #[test]
    fn draft_contract_record_renders_template_form() {
        let texts = render_draft_contract();
        assert_has(&texts, "MSA Acme");
        assert_has(&texts, "Prepare from approved template");
        assert_has(&texts, "Prepare from approved template…");
    }

    #[test]
    fn active_contract_record_lacks_template_form() {
        let texts = render_contract();
        assert_has(&texts, "MSA Acme");
        assert_lacks(&texts, "Prepare from approved template");
    }

    #[test]
    fn request_record_lacks_template_form() {
        let texts = render(Fake {
            activity: Err(LegalError::Unavailable("activity unavailable".to_owned())),
        });
        assert_has(&texts, "Review NDA");
        assert_lacks(&texts, "Prepare from approved template");
    }

    #[test]
    fn template_choices_dedupes_and_keeps_approved_states() {
        let page = |items: Vec<LegalRecord>| RecordPage {
            total: items.len() as i64,
            items,
            page: 1,
            has_more: false,
        };
        let pages = vec![
            page(vec![
                sample_record_with("t1", "template", "approved"),
                sample_record_with("t2", "template", "draft"),
                sample_record_with("c9", "contract", "approved"),
            ]),
            page(vec![
                sample_record_with("t1", "template", "active"),
                sample_record_with("t3", "template", "active"),
            ]),
        ];
        let choices = template_choices(&pages);
        let ids: Vec<&str> = choices.iter().map(|record| record.id.as_str()).collect();
        assert_eq!(ids, vec!["t1", "t3"]);
        assert!(template_choices(&[]).is_empty());
    }

    #[test]
    fn request_record_lacks_revision_draft_form() {
        let texts = render(Fake {
            activity: Err(LegalError::Unavailable("activity unavailable".to_owned())),
        });
        assert_has(&texts, "Review NDA");
        assert_lacks(&texts, "Revision draft");
    }

    #[test]
    fn request_record_renders_convert_form() {
        let texts = render(Fake {
            activity: Err(LegalError::Unavailable("activity unavailable".to_owned())),
        });
        assert_has(&texts, "Review NDA");
        assert_has(&texts, "Convert request");
        assert_has(&texts, "Convert to contract or matter…");
    }

    #[test]
    fn contract_record_lacks_convert_form() {
        let texts = render_contract();
        assert_has(&texts, "MSA Acme");
        assert_lacks(&texts, "Convert request");
    }

    #[test]
    fn record_detail_without_activity_still_renders_action_forms() {
        let texts = render(Fake {
            activity: Err(LegalError::Unavailable("activity unavailable".to_owned())),
        });
        assert_has(&texts, "Review NDA");
        assert_lacks(&texts, "Record activity");
        assert_has(&texts, "Change state");
        assert_has(&texts, "Preservation hold");
        assert_has(&texts, "Hold release");
        assert_has(&texts, "Record access");
        assert_has(&texts, "External sharing");
        assert_has(&texts, "Hold acknowledgement");
    }

    #[test]
    fn record_detail_renders_retention_form() {
        let texts = render(Fake {
            activity: Err(LegalError::Unavailable("activity unavailable".to_owned())),
        });
        assert_has(&texts, "Retention & destruction");
        assert_has(&texts, "Manage retention");
    }

    fn retention_policy(id: &str, state: &str) -> RetentionPolicy {
        RetentionPolicy {
            id: id.to_owned(),
            name: format!("Policy {id}"),
            days: 365,
            state: state.to_owned(),
            version: 1,
        }
    }

    fn destruction_request(id: &str, state: &str) -> DestructionRequest {
        DestructionRequest {
            id: id.to_owned(),
            policy_id: "pol1".to_owned(),
            policy_version: 1,
            requested_by: "u1".to_owned(),
            approved_by: None,
            state: state.to_owned(),
            reason: "Retention elapsed".to_owned(),
            created_at: 1,
            error: None,
        }
    }

    #[test]
    fn retention_choices_keep_only_actionable_rows() {
        let state = RetentionState {
            policies: vec![
                retention_policy("pol1", "approved"),
                retention_policy("pol2", "draft"),
                retention_policy("pol3", "approved"),
                retention_policy("pol4", "retired"),
            ],
            assignment: None,
            requests: vec![
                destruction_request("des1", "requested"),
                destruction_request("des2", "completed"),
                destruction_request("des3", "blocked"),
                destruction_request("des4", "executing"),
            ],
        };
        let approved: Vec<String> = approved_policies(&state)
            .iter()
            .map(|policy| policy.id.clone())
            .collect();
        assert_eq!(approved, vec!["pol1".to_owned(), "pol3".to_owned()]);
        assert_eq!(
            decide_requests(&state),
            vec!["des1".to_owned(), "des3".to_owned(), "des4".to_owned()]
        );
        assert_eq!(decide_actions("requested"), vec!["approve", "cancel"]);
        assert_eq!(decide_actions("approved"), vec!["cancel"]);
        assert_eq!(decide_actions("blocked"), vec!["cancel", "retry"]);
        assert_eq!(decide_actions("failed"), vec!["cancel", "retry"]);
        assert_eq!(decide_actions("executing"), vec!["retry"]);
        assert!(decide_actions("completed").is_empty());
        assert!(decide_actions("cancelled").is_empty());
        let empty = RetentionState {
            policies: vec![],
            assignment: None,
            requests: vec![],
        };
        assert!(approved_policies(&empty).is_empty());
        assert!(decide_requests(&empty).is_empty());
    }

    fn sample_rule() -> LegalRecord {
        let mut record = sample_record_with("rule1", "rule", "active");
        record.title = "Labour protection rule".to_owned();
        record
    }

    fn sample_corpus() -> LawCorpus {
        LawCorpus {
            notice: "Official law corpus".to_owned(),
            sources: vec![LawSource {
                id: "src1".to_owned(),
                rule_id: "rule1".to_owned(),
                title: "Labour Act official text".to_owned(),
                source_url: "https://www.moi.go.th/law".to_owned(),
                state: "pending".to_owned(),
                version: 1,
                record_title: "Labour protection rule".to_owned(),
            }],
            revisions: Vec::new(),
            applicability: Vec::new(),
            checks: Vec::new(),
            impacts: Vec::new(),
            text_review_count: 0,
            chunk_count: 0,
        }
    }

    struct LawsFake {
        corpus: Result<LawCorpus, LegalError>,
        rules: Vec<LegalRecord>,
    }

    impl LegalPort for LawsFake {
        fn list_kind<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
            let items = if kind == "rule" {
                self.rules.clone()
            } else {
                Vec::new()
            };
            Box::pin(async move {
                Ok(RecordPage {
                    total: items.len() as i64,
                    items,
                    page,
                    has_more: false,
                })
            })
        }

        fn get_kind<'a>(&'a self, _kind: &'a str, _id: &'a str) -> Fut<'a, Option<LegalDetail>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_laws<'a>(&'a self, _rule_id: &'a str) -> Fut<'a, LawCorpus> {
            let corpus = self.corpus.clone();
            Box::pin(async move { corpus })
        }
    }

    fn laws_root(props: Props) -> Element {
        LawsList(props.port.0, "acme".to_owned())
    }

    fn render_laws(fake: LawsFake) -> Vec<String> {
        let props = Props {
            port: Port(Arc::new(fake)),
        };
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(laws_root, props);
        let mut out = Vec::new();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    #[test]
    fn laws_list_renders_rule_choices_and_source_rows() {
        let texts = render_laws(LawsFake {
            corpus: Ok(sample_corpus()),
            rules: vec![
                sample_rule(),
                sample_record_with("r9", "request", "active"),
            ],
        });
        assert_has(&texts, "Official law corpus");
        assert_has(&texts, "Labour Act official text");
        assert_has(&texts, "Labour protection rule");
        assert_has(&texts, "Jurisdiction rule");
        assert_lacks(&texts, "Title r9");
        assert_lacks(&texts, "Register an official source");
    }

    #[test]
    fn laws_list_empty_corpus_shows_empty_state_and_no_form() {
        let mut corpus = sample_corpus();
        corpus.sources.clear();
        let texts = render_laws(LawsFake {
            corpus: Ok(corpus),
            rules: Vec::new(),
        });
        assert_has(&texts, "No official law sources yet");
        assert_lacks(&texts, "Labour Act official text");
        assert_lacks(&texts, "Register an official source");
    }

    #[test]
    fn request_record_renders_workflow_items_section() {
        let texts = render(Fake {
            activity: Ok(Some(sample_activity())),
        });
        assert_has(&texts, "Workflow items");
        assert_has(&texts, "Workflow items…");
    }

    #[test]
    fn feature_value_map_round_trip_covers_spec_fields() {
        let spec = feature_spec("intake").expect("intake spec");
        let row = FeatureRow {
            id: "f1".to_owned(),
            title: "Invoice copy".to_owned(),
            owner_id: "u1".to_owned(),
            due_date: String::new(),
            state: "requested".to_owned(),
            version: 1,
            data: BTreeMap::from([
                ("question".to_owned(), "Send the invoice?".to_owned()),
                ("response".to_owned(), "Sent".to_owned()),
            ]),
            created_by: "u1".to_owned(),
            updated_by: "u1".to_owned(),
        };
        let values = feature_values(spec, &row);
        assert_eq!(values, vec!["Send the invoice?", "Sent", ""]);
        let map = feature_map(spec, &values);
        assert_eq!(map["question"], "Send the invoice?");
        assert_eq!(map["evidence"], "");
        assert_eq!(map.len(), spec.fields.len());
    }
}
