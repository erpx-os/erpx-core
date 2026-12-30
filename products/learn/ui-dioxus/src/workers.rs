use std::sync::{Arc};
use dioxus::prelude::*;
use crate::port::{LearnError, LearnPort, WorkerAccount, WorkerOutcome, WorkerPersonOption, WorkerPlacementRequest, WorkerPrepare, WorkerPreview, WorkerProfile, WorkerSelection, WorkerView};
use crate::assignments::{due_ok, mint_nonce_key};
use crate::courses::{record_section};
use crate::shared::{CSS, LearnGuard, View, fail_block, fail_plain, head, learn_scope, learn_sync_guard, not_found, replay_held, scoped_view, settle_scope, text_ok};

pub fn learn_learner_dirty(
    form: &WorkerForm,
    baseline: &WorkerForm,
    in_mode: bool,
    held: bool,
    selection_changed: bool,
) -> bool {
    held || selection_changed || (in_mode && form != baseline)
}

pub fn readiness_text(readiness: &str) -> String {
    match readiness {
        "selection-required" => {
            "Choose and review an actual Company account.".to_owned()
        }
        "account-required" => {
            "The selected Company account is unavailable. Ask its authorized administrator to prepare it normally."
                .to_owned()
        }
        "schema-required" => {
            "Learner preparation is not ready. Contact your administrator to finish setup."
                .to_owned()
        }
        "person-required" => "This account needs its reviewed employee profile.".to_owned(),
        "link-required" => {
            "Explicitly review and link the original employee profile before placement."
                .to_owned()
        }
        "placement-required" => {
            "Prepare and preview the employee placement with original HR authority.".to_owned()
        }
        "placement-pending" => {
            "The placement is scheduled. Refresh to check its actual effective state.".to_owned()
        }
        "ready" => "The worker is ready for Learning.".to_owned(),
        "ambiguous" => {
            "The owner must review ambiguous records. No duplicate profile or automatic replacement is created."
                .to_owned()
        }
        "unsupported-person" => "The original worker profile needs HR review.".to_owned(),
        "authority-required" => {
            "Ask a current Company HR and organization administrator to prepare the worker. An ordinary Learning role cannot edit personnel records."
                .to_owned()
        }
        "purchase-required" => {
            "Current Learning and included worker-reference purchases are required.".to_owned()
        }
        other => other.to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerMode {
    Create,
    Link,
    Placement,
    Cancel,
}

impl WorkerMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Create => "Prepare employee profile",
            Self::Link => "Link original employee profile",
            Self::Placement => "Prepare placement",
            Self::Cancel => "Cancel future placement",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerSource {
    pub company_id: String,
    pub account_id: Option<String>,
    pub person_id: Option<String>,
    pub context_key: Option<String>,
    pub person_version: Option<i64>,
    pub engagement_version: Option<i64>,
    pub placement_id: Option<String>,
    pub placement_version: Option<i64>,
}

pub fn worker_source_of(view: &WorkerView) -> WorkerSource {
    WorkerSource {
        company_id: view.company_id.clone(),
        account_id: view.account.as_ref().map(|account| account.id.clone()),
        person_id: view.person.as_ref().map(|person| person.id.clone()),
        context_key: view.context_key.clone(),
        person_version: view.person.as_ref().map(|person| person.version),
        engagement_version: view.engagement.as_ref().map(|item| item.version),
        placement_id: view.placement.as_ref().map(|item| item.id.clone()),
        placement_version: view.placement.as_ref().map(|item| item.version),
    }
}

pub fn can_prepare(view: &WorkerView) -> bool {
    view.available
        && view.can_prepare
        && view.account.is_some()
        && view.context_key.is_some()
}

pub fn can_link(view: &WorkerView) -> bool {
    view.available
        && view.can_link
        && view.account.is_some()
        && view.person.is_some()
        && view.engagement.is_some()
        && view.context_key.is_some()
}

pub fn can_preview_worker(view: &WorkerView) -> bool {
    view.available
        && view.can_preview_placement
        && view.person.is_some()
        && view.context_key.is_some()
}

pub fn can_submit_worker(view: &WorkerView) -> bool {
    view.available
        && view.can_submit_placement
        && view.person.is_some()
        && view.context_key.is_some()
}

pub fn can_cancel_worker(view: &WorkerView) -> bool {
    view.available && view.can_cancel_placement && view.placement.is_some()
}

pub fn worker_modes_for(view: &WorkerView) -> Vec<WorkerMode> {
    let mut out = Vec::new();
    if can_prepare(view) {
        out.push(WorkerMode::Create);
    }
    if can_link(view) {
        out.push(WorkerMode::Link);
    }
    if can_preview_worker(view) {
        out.push(WorkerMode::Placement);
    }
    if can_cancel_worker(view) {
        out.push(WorkerMode::Cancel);
    }
    out
}

pub fn same_company(view: &WorkerView, company_id: &str) -> bool {
    !view.company_id.is_empty() && view.company_id == company_id.trim()
}

pub fn worker_selection_changed(view: &WorkerView, account_pick: &str, person_pick: &str) -> bool {
    let account = account_pick.trim();
    let person = person_pick.trim();
    let picked_account = if account.is_empty() {
        view.account.as_ref().map(|item| item.id.as_str()).unwrap_or("")
    } else {
        account
    };
    let picked_person = if !person.is_empty() {
        person
    } else if account.is_empty() {
        view.person.as_ref().map(|item| item.id.as_str()).unwrap_or("")
    } else {
        ""
    };
    let view_account = view.account.as_ref().map(|item| item.id.as_str()).unwrap_or("");
    let view_person = view.person.as_ref().map(|item| item.id.as_str()).unwrap_or("");
    picked_account != view_account || picked_person != view_person
}

pub fn review_selection(
    view: Option<&WorkerView>,
    accounts: &[WorkerAccount],
    people: &[WorkerPersonOption],
    account_id: &str,
    person_id: &str,
) -> Option<WorkerSelection> {
    let account = account_id.trim();
    let person = person_id.trim();
    if account.is_empty() {
        return None;
    }
    let in_view_pair = matches!(view, Some(value)
        if value.account.as_ref().is_some_and(|item| item.id == account)
            && (person.is_empty()
                || value.person.as_ref().is_some_and(|item| item.id == person)));
    if !in_view_pair && !accounts.iter().any(|item| item.id == account) {
        return None;
    }
    if !person.is_empty()
        && !in_view_pair
        && !people.iter().any(|item| item.id == person)
    {
        return None;
    }
    Some(WorkerSelection {
        account_id: Some(account.to_owned()),
        person_id: if person.is_empty() {
            None
        } else {
            Some(person.to_owned())
        },
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WorkerForm {
    pub legal_name: String,
    pub preferred_name: String,
    pub phone: String,
    pub country_code: String,
    pub branch_id: String,
    pub department_id: String,
    pub job_title: String,
    pub employment_type: String,
    pub start_date: String,
    pub currency: String,
    pub level_id: String,
    pub manager_person_id: String,
    pub position_id: String,
    pub effective_at: String,
    pub timezone: String,
    pub reason: String,
}

pub fn worker_reason_ok(reason: &str) -> bool {
    (3..=1000).contains(&reason.trim().chars().count())
}

pub fn effective_at_ms(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.parse::<i64>().ok()?;
    if (1..=9_007_199_254_740_991).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn worker_pick_ok(pick: &str, ids: &[String]) -> bool {
    let pick = pick.trim();
    pick.is_empty() || ids.iter().any(|seen| seen == pick)
}

pub fn worker_create_ok(view: &WorkerView, form: &WorkerForm) -> bool {
    if !can_prepare(view) {
        return false;
    }
    let Some(account) = &view.account else {
        return false;
    };
    if account.email.trim().is_empty() {
        return false;
    }
    let branch_ids: Vec<String> = view.branches.iter().map(|item| item.id.clone()).collect();
    let level_ids: Vec<String> = view.levels.iter().map(|item| item.id.clone()).collect();
    let manager_ids: Vec<String> = view.managers.iter().map(|item| item.id.clone()).collect();
    let branch = form.branch_id.trim();
    if branch.is_empty() || !branch_ids.iter().any(|seen| seen == branch) {
        return false;
    }
    let department = form.department_id.trim();
    if !department.is_empty()
        && !view
            .departments
            .iter()
            .any(|item| item.id == department && item.branch_id.as_deref() == Some(branch))
    {
        return false;
    }
    text_ok(&form.legal_name, 2, 200)
        && form.preferred_name.trim().chars().count() <= 160
        && !form.preferred_name.contains('\0')
        && form.phone.trim().chars().count() <= 60
        && !form.phone.contains('\0')
        && form.country_code.trim().len() == 2
        && form
            .country_code
            .trim()
            .bytes()
            .all(|byte| byte.is_ascii_uppercase())
        && text_ok(&form.job_title, 2, 160)
        && ["salaried", "daily", "hourly", "shift", "contractor"]
            .contains(&form.employment_type.trim())
        && due_ok(&form.start_date)
        && ["USD", "EUR", "GBP", "THB", "SGD", "CAD"].contains(&form.currency.trim())
        && worker_pick_ok(&form.level_id, &level_ids)
        && worker_pick_ok(&form.manager_person_id, &manager_ids)
        && worker_reason_ok(&form.reason)
}

pub fn worker_link_ok(view: &WorkerView, form: &WorkerForm) -> bool {
    can_link(view) && worker_reason_ok(&form.reason)
}

pub fn worker_placement_request(
    view: &WorkerView,
    form: &WorkerForm,
    for_submit: bool,
) -> Option<WorkerPlacementRequest> {
    let allowed = if for_submit {
        can_submit_worker(view)
    } else {
        can_preview_worker(view)
    };
    if !allowed {
        return None;
    }
    let context_key = view.context_key.clone()?;
    let position = form.position_id.trim();
    if position.is_empty()
        || !view.positions.iter().any(|item| item.id == position)
    {
        return None;
    }
    let manager_ids: Vec<String> = view.managers.iter().map(|item| item.id.clone()).collect();
    if !worker_pick_ok(&form.manager_person_id, &manager_ids) {
        return None;
    }
    let timezone = form.timezone.trim();
    if timezone.is_empty() || timezone.chars().count() > 80 || timezone.contains('\0') {
        return None;
    }
    if !worker_reason_ok(&form.reason) {
        return None;
    }
    Some(WorkerPlacementRequest {
        position_id: position.to_owned(),
        manager_person_id: {
            let manager = form.manager_person_id.trim();
            if manager.is_empty() {
                None
            } else {
                Some(manager.to_owned())
            }
        },
        effective_at: effective_at_ms(&form.effective_at)?,
        timezone: timezone.to_owned(),
        reason: form.reason.trim().to_owned(),
        context_key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPrepareDraft {
    pub source: WorkerSource,
    pub request: WorkerPrepare,
    pub key: String,
}

pub fn plan_prepare(
    current: &Option<WorkerPrepareDraft>,
    view: &WorkerView,
    form: &WorkerForm,
    mode: WorkerMode,
) -> Option<WorkerPrepareDraft> {
    let source = worker_source_of(view);
    let account = view.account.clone()?;
    let context_key = view.context_key.clone()?;
    let request = match mode {
        WorkerMode::Create => {
            if !worker_create_ok(view, form) {
                return None;
            }
            let none_if_empty = |value: &str| {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            };
            WorkerPrepare::Create {
                account_id: account.id.clone(),
                context_key,
                profile: WorkerProfile {
                    legal_name: form.legal_name.trim().to_owned(),
                    preferred_name: form.preferred_name.trim().to_owned(),
                    email: account.email.clone(),
                    phone: form.phone.trim().to_owned(),
                    country_code: form.country_code.trim().to_owned(),
                    branch_id: form.branch_id.trim().to_owned(),
                    department_id: none_if_empty(&form.department_id),
                    job_title: form.job_title.trim().to_owned(),
                    employment_type: form.employment_type.trim().to_owned(),
                    start_date: form.start_date.trim().to_owned(),
                    currency: form.currency.trim().to_owned(),
                    manager_person_id: none_if_empty(&form.manager_person_id),
                    level_id: none_if_empty(&form.level_id),
                    reason: form.reason.trim().to_owned(),
                },
            }
        }
        WorkerMode::Link => {
            if !worker_link_ok(view, form) {
                return None;
            }
            let person = view.person.clone()?;
            let engagement = view.engagement.clone()?;
            WorkerPrepare::Link {
                account_id: account.id.clone(),
                person_id: person.id.clone(),
                expected_version: person.version,
                expected_engagement_version: engagement.version,
                context_key,
                reason: form.reason.trim().to_owned(),
            }
        }
        WorkerMode::Placement | WorkerMode::Cancel => return None,
    };
    if let Some(held) = current {
        if held.source == source && held.request == request && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let seed = source.account_id.clone().unwrap_or_default();
    let key = mint_nonce_key(&seed, 1, "worker-prepare")?;
    Some(WorkerPrepareDraft {
        source,
        request,
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPreviewState {
    pub source: WorkerSource,
    pub request: WorkerPlacementRequest,
    pub preview: WorkerPreview,
}

pub fn worker_preview_state(
    view: &WorkerView,
    form: &WorkerForm,
    preview: &WorkerPreview,
) -> Option<WorkerPreviewState> {
    let request = worker_placement_request(view, form, false)?;
    Some(WorkerPreviewState {
        source: worker_source_of(view),
        request,
        preview: preview.clone(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerSubmitDraft {
    pub source: WorkerSource,
    pub person_id: String,
    pub request: WorkerPlacementRequest,
    pub token: String,
    pub key: String,
}

pub fn plan_submit(
    current: &Option<WorkerSubmitDraft>,
    view: &WorkerView,
    form: &WorkerForm,
    preview: Option<&WorkerPreviewState>,
) -> Option<WorkerSubmitDraft> {
    let request = worker_placement_request(view, form, true)?;
    let preview = preview?;
    if !preview.preview.ready
        || preview.source != worker_source_of(view)
        || preview.request != request
    {
        return None;
    }
    let person_id = view.person.as_ref()?.id.clone();
    if let Some(held) = current {
        if held.source == preview.source
            && held.person_id == person_id
            && held.request == request
            && held.token == preview.preview.token
            && !held.key.is_empty()
        {
            return Some(held.clone());
        }
    }
    let key = mint_nonce_key(&person_id, 1, "worker-placement")?;
    Some(WorkerSubmitDraft {
        source: preview.source.clone(),
        person_id,
        request,
        token: preview.preview.token.clone(),
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerCancelDraft {
    pub source: WorkerSource,
    pub person_id: String,
    pub case_id: String,
    pub expected_version: i64,
    pub key: String,
}

pub fn plan_cancel(
    current: &Option<WorkerCancelDraft>,
    view: &WorkerView,
) -> Option<WorkerCancelDraft> {
    if !can_cancel_worker(view) {
        return None;
    }
    let person = view.person.clone()?;
    let placement = view.placement.clone()?;
    let source = worker_source_of(view);
    if let Some(held) = current {
        if held.source == source
            && held.person_id == person.id
            && held.case_id == placement.id
            && held.expected_version == placement.version
            && !held.key.is_empty()
        {
            return Some(held.clone());
        }
    }
    let key = mint_nonce_key(&placement.id, placement.version, "worker-cancel")?;
    Some(WorkerCancelDraft {
        source,
        person_id: person.id.clone(),
        case_id: placement.id.clone(),
        expected_version: placement.version,
        key,
    })
}

pub fn worker_prepare_resumable(
    held: &Option<WorkerPrepareDraft>,
    error: Option<&LearnError>,
    current: Option<&WorkerView>,
    mode: WorkerMode,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && current.is_some_and(|view| {
                    let source = worker_source_of(view);
                    let created = format!("person-{}", draft.key);
                    let created_person = mode == WorkerMode::Create
                        && draft.source.person_id.is_none()
                        && source.person_id.as_deref() == Some(created.as_str())
                        && source.company_id == draft.source.company_id
                        && source.account_id == draft.source.account_id
                        && source.context_key == draft.source.context_key
                        && source.placement_id == draft.source.placement_id
                        && source.placement_version == draft.source.placement_version;
                    let mode_ok = match (mode, &draft.request) {
                        (
                            WorkerMode::Create,
                            WorkerPrepare::Create {
                                account_id,
                                context_key,
                                ..
                            },
                        ) => {
                            can_prepare(view)
                                && source.account_id.as_deref() == Some(account_id.as_str())
                                && source.context_key.as_deref() == Some(context_key.as_str())
                        }
                        (
                            WorkerMode::Link,
                            WorkerPrepare::Link {
                                account_id,
                                person_id,
                                expected_version,
                                expected_engagement_version,
                                context_key,
                                ..
                            },
                        ) => {
                            can_link(view)
                                && source.account_id.as_deref() == Some(account_id.as_str())
                                && source.person_id.as_deref() == Some(person_id.as_str())
                                && source.person_version == Some(*expected_version)
                                && source.engagement_version
                                    == Some(*expected_engagement_version)
                                && source.context_key.as_deref() == Some(context_key.as_str())
                        }
                        _ => false,
                    };
                    mode_ok && (source == draft.source || created_person)
                })
        })
}

pub fn worker_submit_resumable(
    held: &Option<WorkerSubmitDraft>,
    error: Option<&LearnError>,
    current: Option<&WorkerView>,
    preview: Option<&WorkerPreviewState>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && !draft.token.is_empty()
                && current.is_some_and(|view| {
                    can_submit_worker(view)
                        && worker_source_of(view) == draft.source
                        && view
                            .person
                            .as_ref()
                            .is_some_and(|person| person.id == draft.person_id)
                        && preview.is_some_and(|preview| {
                            preview.preview.ready
                                && preview.source == draft.source
                                && preview.request == draft.request
                                && preview.preview.token == draft.token
                        })
                })
        })
}

pub fn worker_cancel_resumable(
    held: &Option<WorkerCancelDraft>,
    error: Option<&LearnError>,
    current: Option<&WorkerView>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && current.is_some_and(|view| {
                    can_cancel_worker(view)
                        && worker_source_of(view) == draft.source
                        && view
                            .person
                            .as_ref()
                            .is_some_and(|person| person.id == draft.person_id)
                        && view.placement.as_ref().is_some_and(|placement| {
                            placement.id == draft.case_id
                                && placement.version == draft.expected_version
                        })
                })
        })
}

fn worker_view_block(view: &WorkerView) -> Element {
    let readiness = readiness_text(&view.readiness);
    rsx! {
        div {
            p { class: "lrn-muted", role: "status", "{readiness}" }
            if let Some(account) = &view.account {
                p { class: "lrn-muted", "{account.name} · {account.email}" }
            }
            if let Some(person) = &view.person {
                h3 { class: "lrn-h3", "{person.legal_name}" }
            }
            if let Some(engagement) = &view.engagement {
                p {
                    class: "lrn-muted",
                    "{engagement.job_title} · {engagement.status}"
                }
            }
            if let Some(placement) = &view.placement {
                p { class: "lrn-muted", "Placement: {placement.status}" }
            }
            if view.available && view.person.is_none() && view.account.is_some() {
                p { class: "lrn-muted", "This account needs its reviewed employee profile." }
            }
        }
    }
}

pub struct WorkerSearchHandlers {
    pub account_query: Callback<String>,
    pub people_query: Callback<String>,
    pub account_pick: Callback<String>,
    pub person_pick: Callback<String>,
    pub search_accounts: Callback<()>,
    pub search_people: Callback<()>,
    pub review: Callback<()>,
}

fn worker_search_block(
    view: &WorkerView,
    accounts: &[WorkerAccount],
    people: &[WorkerPersonOption],
    account_query: &str,
    people_query: &str,
    account_pick: &str,
    person_pick: &str,
    busy: bool,
    h: WorkerSearchHandlers,
) -> Element {
    let account_value = if account_pick.trim().is_empty() {
        view.account.as_ref().map(|item| item.id.as_str()).unwrap_or("")
    } else {
        account_pick.trim()
    };
    let person_value = if !person_pick.trim().is_empty() {
        person_pick.trim()
    } else if account_pick.trim().is_empty() {
        view.person.as_ref().map(|item| item.id.as_str()).unwrap_or("")
    } else {
        ""
    };
    let can_review = !account_value.is_empty() && !busy && view.available;
    rsx! {
        div {
            div { class: "lrn-form",
                div { class: "lrn-filter",
                    label { class: "lrn-label", r#for: "lrn-worker-account-query", "Search Company accounts" }
                    input {
                        id: "lrn-worker-account-query",
                        class: "lrn-input",
                        r#type: "text",
                        maxlength: "120",
                        value: "{account_query}",
                        disabled: busy,
                        oninput: move |event| h.account_query.call(event.value()),
                    }
                }
                div { class: "lrn-filter",
                    label { class: "lrn-label", r#for: "lrn-worker-people-query", "Search unlinked employee profiles" }
                    input {
                        id: "lrn-worker-people-query",
                        class: "lrn-input",
                        r#type: "text",
                        maxlength: "120",
                        value: "{people_query}",
                        disabled: busy,
                        oninput: move |event| h.people_query.call(event.value()),
                    }
                }
            }
            div { class: "lrn-actions",
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    disabled: busy,
                    onclick: move |_| h.search_accounts.call(()),
                    "Search eligible accounts"
                }
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    disabled: busy,
                    onclick: move |_| h.search_people.call(()),
                    "Search eligible employee profiles"
                }
            }
            div { class: "lrn-form",
                div { class: "lrn-filter",
                    label { class: "lrn-label", r#for: "lrn-worker-account", "Eligible account" }
                    select {
                        id: "lrn-worker-account",
                        class: "lrn-input",
                        value: "{account_value}",
                        disabled: busy,
                        onchange: move |event| h.account_pick.call(event.value()),
                        option { value: "", "Choose an actual account" }
                        for account in accounts.to_vec() {
                            option { key: "{account.id}", value: "{account.id}", "{account.name} · {account.email}" }
                        }
                    }
                }
                div { class: "lrn-filter",
                    label { class: "lrn-label", r#for: "lrn-worker-person", "Existing employee profile" }
                    select {
                        id: "lrn-worker-person",
                        class: "lrn-input",
                        value: "{person_value}",
                        disabled: busy,
                        onchange: move |event| h.person_pick.call(event.value()),
                        option { value: "", "Choose an existing profile if needed, or review the Account alone" }
                        for person in people.to_vec() {
                            option { key: "{person.id}", value: "{person.id}", "{person.legal_name}" }
                        }
                    }
                }
            }
            div { class: "lrn-actions",
                button {
                    class: "lrn-btn",
                    disabled: !can_review,
                    onclick: move |_| h.review.call(()),
                    "Review selected Account and Person"
                }
                if busy {
                    span { class: "lrn-muted", role: "status", "Loading…" }
                }
            }
        }
    }
}

pub struct WorkerModeHandlers {
    pub submit: Callback<()>,
    pub preview: Callback<()>,
    pub discard: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_preview: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn worker_mode_block(
    mode: WorkerMode,
    view: &WorkerView,
    mut form: Signal<WorkerForm>,
    source_changed: bool,
    saving: bool,
    locked: bool,
    saved: Option<&WorkerOutcome>,
    error: Option<&LearnError>,
    preview_loading: bool,
    preview_state: Option<&WorkerPreviewState>,
    preview_error: Option<&LearnError>,
    h: WorkerModeHandlers,
) -> Element {
    let now = form.read().clone();
    let account_email = view
        .account
        .as_ref()
        .map(|account| account.email.clone())
        .unwrap_or_default();
    let person_name = view
        .person
        .as_ref()
        .map(|person| person.legal_name.clone())
        .unwrap_or_default();
    let placement_id = view
        .placement
        .as_ref()
        .map(|item| item.id.clone())
        .unwrap_or_default();
    let departments: Vec<_> = view
        .departments
        .iter()
        .filter(|item| item.branch_id.as_deref() == Some(now.branch_id.trim()))
        .cloned()
        .collect();
    let placement_ready = match preview_state {
        Some(state) => {
            state.preview.ready
                && !source_changed
                && worker_placement_request(view, &now, true)
                    .is_some_and(|request| request == state.request)
                && state.source == worker_source_of(view)
        }
        None => false,
    };
    let ready = match mode {
        WorkerMode::Create => worker_create_ok(view, &now),
        WorkerMode::Link => worker_link_ok(view, &now),
        WorkerMode::Placement => placement_ready,
        WorkerMode::Cancel => can_cancel_worker(view),
    } && !source_changed;
    let title = match mode {
        WorkerMode::Create => "Prepare employee profile",
        WorkerMode::Link => "Link original employee profile",
        WorkerMode::Placement => "Preview and submit placement",
        WorkerMode::Cancel => "Cancel future placement",
    };
    let submit_label = if mode == WorkerMode::Cancel {
        "Confirm cancellation"
    } else {
        "Save reviewed request"
    };
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "{title}" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Saved" }
                    p { class: "lrn-muted", "Saved and current worker status reloaded." }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh worker status" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.discard.call(()), "Dismiss" }
                    }
                    p { class: "lrn-muted", "Saved worker {done.receipt.id}" }
                }
            }
            if saved.is_none() {
                if source_changed {
                    p {
                        class: "lrn-muted",
                        role: "status",
                        "This draft retains its original Company, account and version. Return to that context to confirm its request."
                    }
                }
                if mode == WorkerMode::Create {
                    div { class: "lrn-form",
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-legal", "Legal name" }
                            input {
                                id: "lrn-worker-legal",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "200",
                                value: "{now.legal_name}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().legal_name = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-preferred", "Preferred name" }
                            input {
                                id: "lrn-worker-preferred",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "160",
                                value: "{now.preferred_name}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().preferred_name = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", "Selected account email" }
                            p { class: "lrn-muted", "{account_email}" }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-phone", "Phone" }
                            input {
                                id: "lrn-worker-phone",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "60",
                                value: "{now.phone}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().phone = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-country", "Two-letter country code" }
                            input {
                                id: "lrn-worker-country",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "2",
                                value: "{now.country_code}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().country_code = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-branch", "Actual Branch" }
                            select {
                                id: "lrn-worker-branch",
                                class: "lrn-input",
                                value: "{now.branch_id}",
                                disabled: saving || locked,
                                onchange: move |event| {
                                    let value = event.value();
                                    let mut guard = form.write();
                                    guard.branch_id = value;
                                    guard.department_id = String::new();
                                },
                                option { value: "", "Choose actual reference" }
                                for branch in view.branches.clone() {
                                    option { key: "{branch.id}", value: "{branch.id}", "{branch.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-department", "Department" }
                            select {
                                id: "lrn-worker-department",
                                class: "lrn-input",
                                value: "{now.department_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().department_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for department in departments.clone() {
                                    option { key: "{department.id}", value: "{department.id}", "{department.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-job", "Job title" }
                            input {
                                id: "lrn-worker-job",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "160",
                                value: "{now.job_title}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().job_title = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-terms", "Employment terms" }
                            select {
                                id: "lrn-worker-terms",
                                class: "lrn-input",
                                value: "{now.employment_type}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().employment_type = event.value(),
                                option { value: "", "Choose actual terms" }
                                option { value: "salaried", "Salaried" }
                                option { value: "daily", "Daily" }
                                option { value: "hourly", "Hourly" }
                                option { value: "shift", "Shift" }
                                option { value: "contractor", "Contractor" }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-start", "Start date" }
                            input {
                                id: "lrn-worker-start",
                                class: "lrn-input",
                                r#type: "date",
                                value: "{now.start_date}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().start_date = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-currency", "Currency" }
                            select {
                                id: "lrn-worker-currency",
                                class: "lrn-input",
                                value: "{now.currency}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().currency = event.value(),
                                option { value: "", "Choose actual currency" }
                                for code in ["USD", "EUR", "GBP", "THB", "SGD", "CAD"] {
                                    option { key: "{code}", value: "{code}", "{code}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-level", "Staff level" }
                            select {
                                id: "lrn-worker-level",
                                class: "lrn-input",
                                value: "{now.level_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().level_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for level in view.levels.clone() {
                                    option { key: "{level.id}", value: "{level.id}", "{level.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-manager", "Manager" }
                            select {
                                id: "lrn-worker-manager",
                                class: "lrn-input",
                                value: "{now.manager_person_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().manager_person_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for manager in view.managers.clone() {
                                    option { key: "{manager.id}", value: "{manager.id}", "{manager.name}" }
                                }
                            }
                        }
                    }
                    if view.branches.is_empty() {
                        p { class: "lrn-muted", "Ask an organization administrator to prepare an actual Branch first." }
                    }
                }
                if mode == WorkerMode::Link {
                    p {
                        class: "lrn-muted",
                        "Link only this displayed original profile to the selected account. Its existing profile and engagement are preserved. · {person_name} · {account_email}"
                    }
                }
                if mode == WorkerMode::Placement {
                    div { class: "lrn-form",
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-position", "Eligible position" }
                            select {
                                id: "lrn-worker-position",
                                class: "lrn-input",
                                value: "{now.position_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().position_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for position in view.positions.clone() {
                                    option { key: "{position.id}", value: "{position.id}", "{position.title}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-pmanager", "Manager" }
                            select {
                                id: "lrn-worker-pmanager",
                                class: "lrn-input",
                                value: "{now.manager_person_id}",
                                disabled: saving || locked,
                                onchange: move |event| form.write().manager_person_id = event.value(),
                                option { value: "", "Choose actual reference" }
                                for manager in view.managers.clone() {
                                    option { key: "{manager.id}", value: "{manager.id}", "{manager.name}" }
                                }
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-effective", "Effective time (epoch milliseconds)" }
                            input {
                                id: "lrn-worker-effective",
                                class: "lrn-input",
                                r#type: "text",
                                placeholder: "1735689600000",
                                value: "{now.effective_at}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().effective_at = event.value(),
                            }
                        }
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "lrn-worker-timezone", "IANA timezone" }
                            input {
                                id: "lrn-worker-timezone",
                                class: "lrn-input",
                                r#type: "text",
                                maxlength: "80",
                                value: "{now.timezone}",
                                disabled: saving || locked,
                                oninput: move |event| form.write().timezone = event.value(),
                            }
                        }
                    }
                    p {
                        class: "lrn-muted",
                        "This placement does not approve access or change compensation and leave."
                    }
                    div { class: "lrn-actions",
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            disabled: saving || locked || preview_loading || source_changed || !can_preview_worker(view),
                            onclick: move |_| h.preview.call(()),
                            if preview_loading { "Previewing…" } else { "Preview placement and effective time" }
                        }
                    }
                    if let Some(state) = preview_state {
                        if state.preview.ready {
                            p { class: "lrn-muted", role: "status", "The reviewed placement is ready to submit." }
                        }
                        if !state.preview.ready {
                            for blocker in state.preview.blockers.clone() {
                                p { class: "lrn-muted", role: "status", "{blocker}" }
                            }
                            if state.preview.blockers.is_empty() {
                                p { class: "lrn-muted", role: "status", "The reviewed placement is not ready yet." }
                            }
                        }
                    }
                    if let Some(error) = preview_error {
                        {fail_block(error, h.retry_preview)}
                    }
                }
                if mode == WorkerMode::Cancel {
                    p {
                        class: "lrn-muted",
                        "Cancel only this displayed placement before it becomes effective. · {placement_id}"
                    }
                }
                if mode != WorkerMode::Cancel {
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-worker-reason", "Reviewed reason" }
                        textarea {
                            id: "lrn-worker-reason",
                            class: "lrn-input",
                            minlength: "3",
                            maxlength: "1000",
                            value: "{now.reason}",
                            disabled: saving || locked,
                            oninput: move |event| form.write().reason = event.value(),
                        }
                    }
                }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: saving || locked || !ready,
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else { "{submit_label}" }
                    }
                    button {
                        class: "lrn-btn lrn-btn-ghost",
                        disabled: saving || locked,
                        onclick: move |_| h.discard.call(()),
                        "Discard draft"
                    }
                }
            }
            if let Some(error) = error {
                if locked {
                    {fail_block(error, h.retry)}
                }
                if !locked {
                    {fail_plain(error)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LearnerSettings(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    person_id: Option<String>,
) -> Element {
    let mut scope_sig =
        use_signal(|| learn_scope(&port, &holding_slug, person_id.as_deref().unwrap_or_default()));
    let scope_now = learn_scope(&port, &holding_slug, person_id.as_deref().unwrap_or_default());
    let initial_person = person_id.clone();
    let seed_person = initial_person.clone();
    let mut selection = use_signal(move || WorkerSelection {
        account_id: None,
        person_id: seed_person.clone(),
    });
    let first = port.clone();
    let view_read = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = selection.read().clone();
            p.get_worker_startup(&current).await
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut account_query = use_signal(String::new);
    let mut account_plan = use_signal(|| None::<String>);
    let second = port.clone();
    let accounts_read = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = account_plan.read().clone();
            match current {
                Some(query) => p.list_worker_accounts(&query).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut people_query = use_signal(String::new);
    let mut people_plan = use_signal(|| None::<String>);
    let third = port.clone();
    let people_read = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = people_plan.read().clone();
            match current {
                Some(query) => p.list_worker_people(&query).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut account_pick = use_signal(String::new);
    let mut person_pick = use_signal(String::new);
    let mut mode = use_signal(|| None::<WorkerMode>);
    let mut seed_view = use_signal(|| None::<WorkerView>);
    let mut form = use_signal(WorkerForm::default);
    let mut review_hint = use_signal(|| None::<String>);
    let mut prepare_draft = use_signal(|| None::<WorkerPrepareDraft>);
    let mut submit_draft = use_signal(|| None::<WorkerSubmitDraft>);
    let mut cancel_draft = use_signal(|| None::<WorkerCancelDraft>);
    let mut preview_plan = use_signal(|| None::<(String, WorkerSource, WorkerPlacementRequest)>);
    let mut form_baseline = use_signal(WorkerForm::default);
    let guard_ctx = try_consume_context::<LearnGuard>();
    let fourth = port.clone();
    let prepare_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = prepare_draft.read().clone();
            match current {
                Some(want) => p.prepare_worker(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let preview_read = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = preview_plan.read().clone();
            match current {
                Some((person, _, request)) => {
                    p.preview_worker_placement(&person, &request).await.map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let sixth = port.clone();
    let submit_write = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = submit_draft.read().clone();
            match current {
                Some(want) => {
                    p.submit_worker_placement(
                        &want.person_id,
                        &want.request,
                        &want.token,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let seventh = port.clone();
    let cancel_write = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = cancel_draft.read().clone();
            match current {
                Some(want) => {
                    p.cancel_worker_placement(
                        &want.person_id,
                        &want.case_id,
                        want.expected_version,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        selection.set(WorkerSelection {
            account_id: None,
            person_id: initial_person.clone(),
        });
        account_plan.set(None);
        people_plan.set(None);
        account_pick.set(String::new());
        person_pick.set(String::new());
        mode.set(None);
        seed_view.set(None);
        prepare_draft.set(None);
        submit_draft.set(None);
        cancel_draft.set(None);
        preview_plan.set(None);
    }
    let got_view = view_read.read();
    let resource_view = match scoped_view((*got_view).as_ref(), &scope_now) {
        View::Ready(value) => Some(value.clone()),
        _ => None,
    };
    let view_error = match scoped_view((*got_view).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got_view).is_none();
    let outcome_view =
        |read: Option<&(String, Result<Option<WorkerOutcome>, LearnError>)>| {
            match scoped_view(read, &scope_now) {
                View::Ready(Some(outcome)) => Some(outcome.view.clone()),
                _ => None,
            }
        };
    let got_prepare = prepare_write.read();
    let got_submit = submit_write.read();
    let got_cancel = cancel_write.read();
    let shown_view = outcome_view((*got_cancel).as_ref())
        .or_else(|| outcome_view((*got_submit).as_ref()))
        .or_else(|| outcome_view((*got_prepare).as_ref()))
        .or(resource_view.clone());
    let prepare_saved = match scoped_view((*got_prepare).as_ref(), &scope_now) {
        View::Ready(Some(outcome)) => Some(outcome.clone()),
        _ => None,
    };
    let submit_saved = match scoped_view((*got_submit).as_ref(), &scope_now) {
        View::Ready(Some(outcome)) => Some(outcome.clone()),
        _ => None,
    };
    let cancel_saved = match scoped_view((*got_cancel).as_ref(), &scope_now) {
        View::Ready(Some(outcome)) => Some(outcome.clone()),
        _ => None,
    };
    let prepare_error = match scoped_view((*got_prepare).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let submit_error = match scoped_view((*got_submit).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cancel_error = match scoped_view((*got_cancel).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let prepare_saving = prepare_draft.read().is_some() && prepare_write.pending();
    let submit_saving = submit_draft.read().is_some() && submit_write.pending();
    let cancel_saving = cancel_draft.read().is_some() && cancel_write.pending();
    let got_accounts = accounts_read.read();
    let accounts_page = match scoped_view((*got_accounts).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let accounts_error = match scoped_view((*got_accounts).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let accounts_loading = account_plan.read().is_some() && accounts_read.pending();
    let got_people = people_read.read();
    let people_page = match scoped_view((*got_people).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let people_error = match scoped_view((*got_people).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let people_loading = people_plan.read().is_some() && people_read.pending();
    let shown_accounts: Vec<WorkerAccount> = match (&shown_view, &accounts_page) {
        (Some(value), Some(page)) if same_company(value, &page.company_id) => {
            page.accounts.clone()
        }
        _ => Vec::new(),
    };
    let shown_people: Vec<WorkerPersonOption> = match (&shown_view, &people_page) {
        (Some(value), Some(page)) if same_company(value, &page.company_id) => {
            page.people.clone()
        }
        _ => Vec::new(),
    };
    let seed_now = seed_view.read().clone();
    let source_changed = seed_now.as_ref().is_some_and(|seed| {
        !shown_view
            .as_ref()
            .is_some_and(|current| worker_source_of(seed) == worker_source_of(current))
    });
    let plan_view = seed_now.clone().or_else(|| shown_view.clone());
    let current_mode = mode.read().clone();
    let form_now = form.read().clone();
    let got_preview = preview_read.read();
    let preview_value = match scoped_view((*got_preview).as_ref(), &scope_now) {
        View::Ready(Some(value)) => Some(value.clone()),
        _ => None,
    };
    let preview_error = match scoped_view((*got_preview).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let preview_loading = preview_plan.read().is_some() && preview_read.pending();
    let preview_plan_now = preview_plan.read().clone();
    let shown_preview = match (&seed_now, &preview_plan_now, &preview_value) {
        (Some(seed), Some((_, source, request)), Some(preview)) => {
            worker_preview_state(seed, &form_now, preview)
                .filter(|state| &state.source == source && &state.request == request)
        }
        _ => None,
    };
    let busy = waiting
        || accounts_loading
        || people_loading
        || prepare_saving
        || submit_saving
        || cancel_saving
        || preview_loading
        || current_mode.is_some();
    let retry_view = Callback::new(move |_: ()| {
        let mut r = view_read;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_read;
        r.restart();
    });
    let retry_people = Callback::new(move |_: ()| {
        let mut r = people_read;
        r.restart();
    });
    let search_handlers = WorkerSearchHandlers {
        account_query: Callback::new(move |value: String| account_query.set(value)),
        people_query: Callback::new(move |value: String| people_query.set(value)),
        account_pick: Callback::new(move |value: String| {
            account_pick.set(value);
            person_pick.set(String::new());
        }),
        person_pick: Callback::new(move |value: String| person_pick.set(value)),
        search_accounts: {
            let query_now = account_query.read().clone();
            Callback::new(move |_: ()| {
                account_plan.set(Some(query_now.clone()));
                let mut r = accounts_read;
                r.restart();
            })
        },
        search_people: {
            let query_now = people_query.read().clone();
            Callback::new(move |_: ()| {
                people_plan.set(Some(query_now.clone()));
                let mut r = people_read;
                r.restart();
            })
        },
        review: {
            let view_for_review = shown_view.clone();
            let accounts_for_review = shown_accounts.clone();
            let people_for_review = shown_people.clone();
            let account_for_review = account_pick.read().clone();
            let person_for_review = person_pick.read().clone();
            Callback::new(move |_: ()| {
                let Some(value) = view_for_review.clone() else {
                    return;
                };
                let eff_account = if account_for_review.trim().is_empty() {
                    value
                        .account
                        .as_ref()
                        .map(|item| item.id.clone())
                        .unwrap_or_default()
                } else {
                    account_for_review.trim().to_owned()
                };
                let eff_person = if !person_for_review.trim().is_empty() {
                    person_for_review.trim().to_owned()
                } else if account_for_review.trim().is_empty() {
                    value
                        .person
                        .as_ref()
                        .map(|item| item.id.clone())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let Some(next) = review_selection(
                    Some(&value),
                    &accounts_for_review,
                    &people_for_review,
                    &eff_account,
                    &eff_person,
                ) else {
                    review_hint.set(Some(
                        "Choose an eligible account from the authorized results.".to_owned(),
                    ));
                    return;
                };
                review_hint.set(None);
                selection.set(next);
                account_pick.set(String::new());
                person_pick.set(String::new());
                seed_view.set(None);
                mode.set(None);
                prepare_draft.set(None);
                submit_draft.set(None);
                cancel_draft.set(None);
                preview_plan.set(None);
                let mut v = view_read;
                v.restart();
                let mut pw = prepare_write;
                pw.restart();
                let mut sw = submit_write;
                sw.restart();
                let mut cw = cancel_write;
                cw.restart();
                let mut pr = preview_read;
                pr.restart();
            })
        },
    };
    let refresh_status = {
        let view_for_refresh = shown_view.clone();
        Callback::new(move |_: ()| {
            if let Some(value) = view_for_refresh.clone() {
                selection.set(WorkerSelection {
                    account_id: value.account.as_ref().map(|item| item.id.clone()),
                    person_id: value.person.as_ref().map(|item| item.id.clone()),
                });
            }
            seed_view.set(None);
            mode.set(None);
            form.set(WorkerForm::default());
            prepare_draft.set(None);
            submit_draft.set(None);
            cancel_draft.set(None);
            preview_plan.set(None);
            let mut v = view_read;
            v.restart();
            let mut pw = prepare_write;
            pw.restart();
            let mut sw = submit_write;
            sw.restart();
            let mut cw = cancel_write;
            cw.restart();
            let mut pr = preview_read;
            pr.restart();
        })
    };
    let start_mode = {
        let view_for_start = shown_view.clone();
        let account_for_start = account_pick.read().clone();
        let person_for_start = person_pick.read().clone();
        Callback::new(move |next: WorkerMode| {
            let Some(value) = view_for_start.clone() else {
                return;
            };
            if worker_selection_changed(&value, &account_for_start, &person_for_start) {
                review_hint.set(Some(
                    "Review the selected Account and Person before starting this request."
                        .to_owned(),
                ));
                return;
            }
            review_hint.set(None);
            seed_view.set(Some(value));
            mode.set(Some(next));
            let seeded_form = WorkerForm {
                timezone: if next == WorkerMode::Placement {
                    "Asia/Bangkok".to_owned()
                } else {
                    String::new()
                },
                ..WorkerForm::default()
            };
            form_baseline.set(seeded_form.clone());
            form.set(seeded_form);
            prepare_draft.set(None);
            submit_draft.set(None);
            cancel_draft.set(None);
            preview_plan.set(None);
            let mut pw = prepare_write;
            pw.restart();
            let mut sw = submit_write;
            sw.restart();
            let mut cw = cancel_write;
            cw.restart();
            let mut pr = preview_read;
            pr.restart();
        })
    };
    let discard_mode = Callback::new(move |_: ()| {
        mode.set(None);
        seed_view.set(None);
        form.set(WorkerForm::default());
        prepare_draft.set(None);
        submit_draft.set(None);
        cancel_draft.set(None);
        preview_plan.set(None);
        let mut pw = prepare_write;
        pw.restart();
        let mut sw = submit_write;
        sw.restart();
        let mut cw = cancel_write;
        cw.restart();
        let mut pr = preview_read;
        pr.restart();
    });
    let retry_ok = match current_mode {
        Some(WorkerMode::Create) | Some(WorkerMode::Link) => worker_prepare_resumable(
            &prepare_draft.read().clone(),
            prepare_error.as_ref(),
            shown_view.as_ref(),
            current_mode.unwrap(),
        ),
        Some(WorkerMode::Placement) => worker_submit_resumable(
            &submit_draft.read().clone(),
            submit_error.as_ref(),
            shown_view.as_ref(),
            shown_preview.as_ref(),
        ),
        Some(WorkerMode::Cancel) => worker_cancel_resumable(
            &cancel_draft.read().clone(),
            cancel_error.as_ref(),
            shown_view.as_ref(),
        ),
        None => false,
    };
    let mode_handlers = WorkerModeHandlers {
        submit: {
            let view_for_submit = shown_view.clone();
            let form_for_submit = form_now.clone();
            let preview_for_submit = shown_preview.clone();
            let mode_for_submit = current_mode;
            let changed_for_submit = source_changed;
            let prepare_error = prepare_error.clone();
            let submit_error = submit_error.clone();
            let cancel_error = cancel_error.clone();
            Callback::new(move |_: ()| {
                if changed_for_submit {
                    return;
                }
                let Some(value) = view_for_submit.clone() else {
                    return;
                };
                let Some(active) = mode_for_submit else {
                    return;
                };
                match active {
                    WorkerMode::Create | WorkerMode::Link => {
                        let error_now = prepare_error.clone();
                        if worker_prepare_resumable(&prepare_draft.read().clone(), error_now.as_ref(), view_for_submit.as_ref(), active) {
                            let mut r = prepare_write;
                            r.restart();
                            return;
                        }
                        if replay_held(&prepare_draft.read().clone(), error_now.as_ref()) {
                            return;
                        }
                        let Some(planned) = plan_prepare(
                            &prepare_draft.read().clone(),
                            &value,
                            &form_for_submit,
                            active,
                        ) else {
                            return;
                        };
                        prepare_draft.set(Some(planned));
                        let mut r = prepare_write;
                        r.restart();
                    }
                    WorkerMode::Placement => {
                        let error_now = submit_error.clone();
                        if worker_submit_resumable(&submit_draft.read().clone(), error_now.as_ref(), view_for_submit.as_ref(), preview_for_submit.as_ref()) {
                            let mut r = submit_write;
                            r.restart();
                            return;
                        }
                        if replay_held(&submit_draft.read().clone(), error_now.as_ref()) {
                            return;
                        }
                        let Some(planned) = plan_submit(
                            &submit_draft.read().clone(),
                            &value,
                            &form_for_submit,
                            preview_for_submit.as_ref(),
                        ) else {
                            return;
                        };
                        submit_draft.set(Some(planned));
                        let mut r = submit_write;
                        r.restart();
                    }
                    WorkerMode::Cancel => {
                        let error_now = cancel_error.clone();
                        if worker_cancel_resumable(&cancel_draft.read().clone(), error_now.as_ref(), view_for_submit.as_ref()) {
                            let mut r = cancel_write;
                            r.restart();
                            return;
                        }
                        if replay_held(&cancel_draft.read().clone(), error_now.as_ref()) {
                            return;
                        }
                        let Some(planned) =
                            plan_cancel(&cancel_draft.read().clone(), &value)
                        else {
                            return;
                        };
                        cancel_draft.set(Some(planned));
                        let mut r = cancel_write;
                        r.restart();
                    }
                }
            })
        },
        preview: {
            let view_for_preview = plan_view.clone();
            let form_for_preview = form_now.clone();
            Callback::new(move |_: ()| {
                let Some(value) = view_for_preview.clone() else {
                    return;
                };
                let Some(person) = value.person.clone() else {
                    return;
                };
                let Some(request) =
                    worker_placement_request(&value, &form_for_preview, false)
                else {
                    return;
                };
                preview_plan.set(Some((
                    person.id.clone(),
                    worker_source_of(&value),
                    request,
                )));
                let mut r = preview_read;
                r.restart();
            })
        },
        discard: discard_mode,
        refresh: refresh_status,
        retry_preview: Callback::new(move |_: ()| {
            let mut r = preview_read;
            r.restart();
        }),
        retry: {
            let active_for_retry = current_mode;
            Callback::new(move |_: ()| {
                if active_for_retry.is_some() && !retry_ok {
                    review_hint.set(Some(
                        "Return to the original Company, Account and worker role to retry."
                            .to_owned(),
                    ));
                    return;
                }
                match active_for_retry {
                    Some(WorkerMode::Create) | Some(WorkerMode::Link) => {
                        let mut r = prepare_write;
                        r.restart();
                    }
                    Some(WorkerMode::Placement) => {
                        let mut r = submit_write;
                        r.restart();
                    }
                    Some(WorkerMode::Cancel) => {
                        let mut r = cancel_write;
                        r.restart();
                    }
                    None => {
                        let mut r = preview_read;
                        r.restart();
                    }
                }
            })
        },
    };
    let hint_now = review_hint.read().clone();
    let account_pick_now = account_pick.read().clone();
    let person_pick_now = person_pick.read().clone();
    let account_query_now = account_query.read().clone();
    let people_query_now = people_query.read().clone();
    let selection_dirty = shown_view.as_ref().is_some_and(|value| {
        worker_selection_changed(value, &account_pick_now, &person_pick_now)
    });
    let (mode_saving, mode_locked, mode_saved, mode_error) = match current_mode {
        Some(WorkerMode::Create) | Some(WorkerMode::Link) => (
            prepare_saving,
            worker_prepare_resumable(&prepare_draft.read().clone(), prepare_error.as_ref(), shown_view.as_ref(), current_mode.unwrap()),
            prepare_saved.as_ref(),
            prepare_error.as_ref(),
        ),
        Some(WorkerMode::Placement) => (
            submit_saving,
            worker_submit_resumable(&submit_draft.read().clone(), submit_error.as_ref(), shown_view.as_ref(), shown_preview.as_ref()),
            submit_saved.as_ref(),
            submit_error.as_ref(),
        ),
        Some(WorkerMode::Cancel) => (
            cancel_saving,
            worker_cancel_resumable(&cancel_draft.read().clone(), cancel_error.as_ref(), shown_view.as_ref()),
            cancel_saved.as_ref(),
            cancel_error.as_ref(),
        ),
        None => (false, false, None, None),
    };
    if mode_saved.is_some() && *form_baseline.peek() != form_now {
        form_baseline.set(form_now.clone());
    }
    let learner_dirty = learn_learner_dirty(
        &form_now,
        &*form_baseline.peek(),
        current_mode.is_some(),
        mode_locked,
        selection_dirty,
    );
    learn_sync_guard(&guard_ctx, learner_dirty);
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Prepare a Learning learner", &holding_slug)}
            section { class: "lrn-card", aria_label: "Learner preparation",
                h2 { class: "lrn-h2", "Learner preparation" }
                p {
                    class: "lrn-muted",
                    "Use an existing Company account and a real employee profile. Placement is HR-only; it grants no system access, compensation, pay group or leave entitlement."
                }
                if waiting {
                    p { class: "lrn-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    {fail_block(error, retry_view)}
                }
                if let Some(value) = &shown_view {
                    {worker_view_block(value)}
                    if value.available {
                        {worker_search_block(
                            value,
                            &shown_accounts,
                            &shown_people,
                            &account_query_now,
                            &people_query_now,
                            &account_pick_now,
                            &person_pick_now,
                            busy,
                            search_handlers,
                        )}
                        if let Some(error) = &accounts_error {
                            {fail_block(error, retry_accounts)}
                        }
                        if let Some(error) = &people_error {
                            {fail_block(error, retry_people)}
                        }
                        if let Some(hint) = &hint_now {
                            p { class: "lrn-muted", role: "status", "{hint}" }
                        }
                        div { class: "lrn-actions",
                            for entry in worker_modes_for(value) {
                                button {
                                    key: "{entry.label()}",
                                    class: "lrn-btn",
                                    disabled: busy || selection_dirty,
                                    onclick: {
                                        let start = start_mode.clone();
                                        move |_| start.call(entry)
                                    },
                                    "{entry.label()}"
                                }
                            }
                            button {
                                class: "lrn-btn lrn-btn-ghost",
                                disabled: busy || current_mode.is_some(),
                                onclick: move |_| refresh_status.call(()),
                                "Refresh worker status"
                            }
                        }
                    }
                    if let (Some(active), Some(seed)) = (current_mode, &plan_view) {
                        {worker_mode_block(
                            active,
                            seed,
                            form,
                            source_changed,
                            mode_saving,
                            mode_locked,
                            mode_saved,
                            mode_error,
                            preview_loading,
                            shown_preview.as_ref(),
                            preview_error.as_ref(),
                            mode_handlers,
                        )}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LearnerRecord(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    person_id: String,
) -> Element {
    LearnerSettings(port, holding_slug, Some(person_id))
}

#[allow(non_snake_case)]
pub fn LearnerRecordPane(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    person_id: String,
) -> Element {
    LearnerRecord(port, holding_slug, person_id)
}

#[allow(non_snake_case)]
pub fn LearnerRecordPaneSection(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    person_id: String,
    section: Option<String>,
) -> Element {
    let mut identity = use_signal(|| person_id.clone());
    let identity_now = identity.read().clone();
    if identity_now != person_id {
        identity.set(person_id.clone());
    }
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                {head("Learner", &holding_slug)}
                section { class: "lrn-card", aria_label: "Learner record",
                    {not_found("Learner not found")}
                }
            }
        }
    } else if identity_now == person_id {
        rsx! {
            div {
                {LearnerRecordPane(port, holding_slug, person_id)}
            }
        }
    } else {
        rsx! {
            section {
                {LearnerRecordPane(port, holding_slug, person_id)}
            }
        }
    }
}
