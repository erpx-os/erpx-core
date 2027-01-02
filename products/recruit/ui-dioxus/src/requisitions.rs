use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{RecruitError, RecruitPort, Requisition, RequisitionAction, RequisitionDetail, RequisitionEvent, RequisitionPage, RequisitionReceipt};
use crate::proposals::{review_ok};
use crate::shared::{CSS, RecPort, Row, View, conflict_blocked, date_ok, error_line, fail_block, flight_stamp, head, held_locked, held_uncertain, held_without_error, hide_pending, join_bits, mint_proposal_key, not_found, scope_key, stamp_guard, view};

pub fn requisition_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<Requisition>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<Requisition>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|req| want != Some(req.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn requisition_detail_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<RequisitionDetail>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<RequisitionDetail>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|detail| want != Some(detail.requisition.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn requisition_row(req: &Requisition) -> Row {
    Row {
        id: req.id.clone(),
        title: req.title.clone(),
        sub: join_bits(&[&req.state, &format!("{} openings", req.openings)]),
        amount: req.starts.clone(),
    }
}

pub fn requisition_rows(page: &RequisitionPage) -> Vec<Row> {
    page.items.iter().map(requisition_row).collect()
}

pub fn requisition_create_key() -> Option<String> {
    mint_proposal_key("rec-requisition-")
}

pub fn requisition_change_key() -> Option<String> {
    mint_proposal_key("rec-requisition-change-")
}

pub fn requisition_action_label(action: RequisitionAction) -> &'static str {
    match action {
        RequisitionAction::Approve => "Approve requisition",
        RequisitionAction::Reject => "Reject requisition",
        RequisitionAction::Open => "Open requisition",
        RequisitionAction::Close => "Close requisition",
        RequisitionAction::Cancel => "Cancel requisition",
    }
}

pub fn legal_requisition_actions(req: &Requisition) -> Vec<RequisitionAction> {
    let mut actions = Vec::new();
    if req.state == "draft" && req.can_approve == Some(true) {
        actions.push(RequisitionAction::Approve);
    }
    if req.state == "draft" && req.can_reject == Some(true) {
        actions.push(RequisitionAction::Reject);
    }
    if req.state == "approved" && req.can_open == Some(true) {
        actions.push(RequisitionAction::Open);
    }
    if req.state == "open" && req.can_close == Some(true) {
        actions.push(RequisitionAction::Close);
    }
    if req.state == "draft" && req.can_cancel == Some(true) {
        actions.push(RequisitionAction::Cancel);
    }
    actions
}

pub fn openings_of(text: &str) -> Option<i64> {
    let value = text.trim().parse::<i64>().ok()?;
    (1..=1000).contains(&value).then_some(value)
}

pub fn requisition_draft_ok(title: &str, openings: &str, starts: &str, description: &str) -> bool {
    let title = title.trim();
    let description = description.trim();
    (2..=160).contains(&title.chars().count())
        && !title.chars().any(char::is_control)
        && openings_of(openings).is_some()
        && date_ok(starts)
        && (3..=3000).contains(&description.chars().count())
        && !description.chars().any(char::is_control)
}

pub fn requisition_status_label(status: &str) -> String {
    match status {
        "draft" => "Draft".to_owned(),
        "approved" => "Approved".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "open" => "Open".to_owned(),
        "closed" => "Closed".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        other => other.to_owned(),
    }
}

pub fn requisition_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn requisition_event_line(event: &RequisitionEvent) -> String {
    format!(
        "Version {} · {} · {}",
        event.version, event.action, event.reason
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionCreateDraft {
    pub title: String,
    pub openings: i64,
    pub starts: String,
    pub description: String,
    pub key: String,
}

pub struct RequisitionCreateHandlers {
    pub title: Callback<String>,
    pub openings: Callback<String>,
    pub starts: Callback<String>,
    pub description: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionChangeDraft {
    pub id: String,
    pub action: RequisitionAction,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub struct RequisitionChangeHandlers {
    pub pick: Callback<RequisitionAction>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

fn requisition_detail(req: &Requisition) -> Element {
    rsx! {
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Job title" } dd { "{req.title}" } }
            div { class: "rec-field", dt { "Openings" } dd { "{req.openings}" } }
            div { class: "rec-field", dt { "Target start" } dd { "{req.starts}" } }
            div { class: "rec-field", dt { "State" } dd { "{requisition_status_label(&req.state)}" } }
            div { class: "rec-field", dt { "Version" } dd { "{req.version}" } }
            if let Some(created_by) = &req.created_by {
                div { class: "rec-field", dt { "Created by" } dd { "{created_by}" } }
            }
        }
    }
}

fn requisition_history_view(detail: &RequisitionDetail) -> Element {
    rsx! {
        section { class: "rec-actions", aria_label: "Requisition history",
            h3 { class: "rec-h3", "Requisition history" }
            if detail.events.is_empty() {
                p { class: "rec-muted", "No requisition history has been recorded." }
            } else {
                for event in detail.events.clone() {
                    p { class: "rec-muted", "{requisition_event_line(&event)}" }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn requisition_change_view(
    req: &Requisition,
    action: Option<RequisitionAction>,
    reason: &str,
    saving: bool,
    saved: Option<&RequisitionReceipt>,
    error: Option<&RecruitError>,
    h: RequisitionChangeHandlers,
) -> Element {
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Requisition change saved" }
                p { class: "rec-muted", "{requisition_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh requisition"
                }
            }
        };
    }
    let actions = legal_requisition_actions(req);
    if actions.is_empty() {
        let note = match (req.state.as_str(), req.can_approve, req.can_cancel) {
            ("draft", Some(false), Some(true)) => {
                "An independent reviewer must approve or reject this requisition."
            }
            ("draft", None, None) => "Refresh the requisition before continuing.",
            _ => "",
        };
        if note.is_empty() {
            return rsx! {};
        }
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = action.is_some() && review_ok(reason);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Change requisition" }
            div { class: "rec-stages", role: "group", aria_label: "Requisition change",
                for act in actions.clone() {
                    button {
                        key: "{act.wire()}",
                        class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                        aria_pressed: if Some(act) == action { "true" } else { "false" },
                        disabled: saving,
                        onclick: move |_| h.pick.call(act),
                        span { class: "rec-stage-label", "{requisition_action_label(act)}" }
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-requisition-change-reason", "Reason" }
                input {
                    id: "rec-requisition-change-reason",
                    class: "rec-input",
                    r#type: "text",
                    placeholder: "Why is this requisition changing?",
                    value: "{reason}",
                    disabled: saving,
                    oninput: move |event| h.reason.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else if let Some(act) = action {
                        "{requisition_action_label(act)}"
                    } else {
                        "Change requisition"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh requisition"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn requisition_create_view(
    title: &str,
    openings: &str,
    starts: &str,
    description: &str,
    saving: bool,
    saved: Option<&RequisitionReceipt>,
    error: Option<&RecruitError>,
    h: RequisitionCreateHandlers,
) -> Element {
    if let Some(receipt) = saved {
        return rsx! {
            section { class: "rec-card", aria_label: "New requisition",
                div { class: "rec-done", role: "status",
                    p { class: "rec-done-title", "Requisition drafted" }
                    p { class: "rec-muted", "{requisition_status_label(&receipt.status)} · Version {receipt.version}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh requisitions"
                    }
                }
            }
        };
    }
    let ready_ok = requisition_draft_ok(title, openings, starts, description);
    rsx! {
        section { class: "rec-card", aria_label: "New requisition",
            h2 { class: "rec-h2", "New requisition" }
            p { class: "rec-muted", "Draft a hiring need. An independent reviewer approves it before applications open." }
            div { class: "rec-filters",
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-requisition-title", "Job title" }
                    input {
                        id: "rec-requisition-title",
                        class: "rec-input",
                        r#type: "text",
                        placeholder: "Service specialist",
                        value: "{title}",
                        disabled: saving,
                        oninput: move |event| h.title.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-requisition-openings", "Openings" }
                    input {
                        id: "rec-requisition-openings",
                        class: "rec-input",
                        r#type: "number",
                        min: "1",
                        max: "1000",
                        step: "1",
                        placeholder: "1",
                        value: "{openings}",
                        disabled: saving,
                        oninput: move |event| h.openings.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-requisition-starts", "Target start" }
                    input {
                        id: "rec-requisition-starts",
                        class: "rec-input",
                        r#type: "date",
                        value: "{starts}",
                        disabled: saving,
                        oninput: move |event| h.starts.call(event.value()),
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-requisition-description", "Description" }
                textarea {
                    id: "rec-requisition-description",
                    class: "rec-input rec-area",
                    rows: "3",
                    placeholder: "What will this role do?",
                    value: "{description}",
                    disabled: saving,
                    oninput: move |event| h.description.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else {
                        "Draft requisition"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh requisitions"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionList(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        RequisitionListBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn RequisitionListBodyView(port: RecPort, holding_slug: String) -> Element {
    requisition_list_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn requisition_list_body(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.list_requisitions().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = picked.read().clone();
            let outcome = match want {
                Some(id) => p.get_requisition(&id).await,
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (requisition_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let mut req_change_action = use_signal(|| None::<RequisitionAction>);
    let mut req_change_reason = use_signal(String::new);
    let mut req_change_draft = use_signal(|| None::<RequisitionChangeDraft>);
    let req_change_port = port.clone();
    let req_change = use_resource(move || {
        let p = req_change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = req_change_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_requisition(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut req_title = use_signal(String::new);
    let mut req_openings = use_signal(String::new);
    let mut req_starts = use_signal(String::new);
    let mut req_description = use_signal(String::new);
    let mut req_draft = use_signal(|| None::<RequisitionCreateDraft>);
    let create_port = port.clone();
    let create = use_resource(move || {
        let p = create_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = req_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .create_requisition(
                        &want.title,
                        want.openings,
                        &want.starts,
                        &want.description,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let req_title_now = req_title.read().clone();
    let req_openings_now = req_openings.read().clone();
    let req_starts_now = req_starts.read().clone();
    let req_description_now = req_description.read().clone();
    let req_draft_now = req_draft.read().clone();
    let create_pending = *create.state().read() == UseResourceState::Pending;
    let got_create = create.read();
    let create_saved = hide_pending(
        create_pending,
        match view((*got_create).as_ref()) {
            View::Ready(Some(receipt)) => req_draft_now
                .as_ref()
                .filter(|draft| receipt.id == format!("talent-req-{}", draft.key))
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let create_error = hide_pending(
        create_pending,
        match view((*got_create).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let create_saving = held_locked(
        req_draft_now.is_some(),
        create_pending,
        create_error.as_ref(),
    );
    let retry_create = Callback::new(move |_: ()| {
        let mut r = create;
        r.restart();
    });
    let saved_id_now = create_saved.as_ref().map(|receipt| receipt.id.clone());
    let refresh_create = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        let mut c = create;
        c.restart();
        req_draft.set(None);
        req_title.set(String::new());
        req_openings.set(String::new());
        req_starts.set(String::new());
        req_description.set(String::new());
        if let Some(id) = &saved_id_now {
            picked.set(Some(id.clone()));
        }
    });
    let create_error_for_submit = create_error.clone();
    let submit_create = Callback::new(move |_: ()| {
        if held_uncertain(req_draft.read().is_some(), create_error_for_submit.as_ref()) {
            return;
        }
        if conflict_blocked(create_error_for_submit.as_ref()) {
            return;
        }
        if held_without_error(req_draft.read().is_some(), create_error_for_submit.as_ref()) {
            return;
        }
        let title = req_title.read().trim().to_owned();
        let openings_text = req_openings.read().clone();
        let Some(openings) = openings_of(&openings_text) else {
            return;
        };
        let starts = req_starts.read().trim().to_owned();
        let description = req_description.read().trim().to_owned();
        if !requisition_draft_ok(&title, &openings_text, &starts, &description) {
            return;
        }
        let key = match req_draft.read().clone() {
            Some(current)
                if current.title == title
                    && current.openings == openings
                    && current.starts == starts
                    && current.description == description =>
            {
                current.key.clone()
            }
            _ => match requisition_create_key() {
                Some(key) => key,
                None => return,
            },
        };
        req_draft.set(Some(RequisitionCreateDraft {
            title,
            openings,
            starts,
            description,
            key,
        }));
    });
    let create_handlers = RequisitionCreateHandlers {
        title: Callback::new(move |value: String| req_title.set(value)),
        openings: Callback::new(move |value: String| req_openings.set(value)),
        starts: Callback::new(move |value: String| req_starts.set(value)),
        description: Callback::new(move |value: String| req_description.set(value)),
        submit: submit_create,
        retry: retry_create,
        refresh: refresh_create,
    };
    let req_now =
        match requisition_view(record_pending, (*got_record).as_ref(), want.as_deref()) {
            View::Ready(Some(req)) => Some(req.clone()),
            _ => None,
        };
    let req_change_draft_now = req_change_draft.read().clone();
    let req_change_pending = *req_change.state().read() == UseResourceState::Pending;
    let got_req_change = req_change.read();
    let req_change_saved = hide_pending(
        req_change_pending,
        match view((*got_req_change).as_ref()) {
            View::Ready(Some(receipt)) => req_change_draft_now
                .as_ref()
                .filter(|draft| receipt.id == draft.id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let req_change_error = hide_pending(
        req_change_pending,
        match view((*got_req_change).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let req_change_saving = held_locked(
        req_change_draft_now.is_some(),
        req_change_pending,
        req_change_error.as_ref(),
    );
    let req_legal_now = req_now
        .as_ref()
        .map(legal_requisition_actions)
        .unwrap_or_default();
    let req_action_now = req_change_action
        .read()
        .clone()
        .filter(|act| req_legal_now.contains(act))
        .or_else(|| req_legal_now.first().copied());
    let req_reason_now = req_change_reason.read().clone();
    let retry_req_change = Callback::new(move |_: ()| {
        let mut r = req_change;
        r.restart();
    });
    let refresh_req_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        let mut c = req_change;
        c.restart();
        req_change_draft.set(None);
        req_change_action.set(None);
        req_change_reason.set(String::new());
    });
    let submit_req_change = {
        let req_for_submit = req_now.clone();
        let action_for_submit = req_action_now;
        let error_for_submit = req_change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(
                req_change_draft.read().is_some(),
                error_for_submit.as_ref(),
            ) {
                return;
            }
            if conflict_blocked(error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(req_change_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            let (Some(req), Some(act)) = (&req_for_submit, action_for_submit) else {
                return;
            };
            if !legal_requisition_actions(req).contains(&act) {
                return;
            }
            let reason = req_change_reason.read().trim().to_owned();
            if !review_ok(&reason) {
                return;
            }
            let key = match req_change_draft.read().clone() {
                Some(current)
                    if current.id == req.id
                        && current.action == act
                        && current.expected_version == req.version
                        && current.reason == reason =>
                {
                    current.key.clone()
                }
                _ => match requisition_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            req_change_draft.set(Some(RequisitionChangeDraft {
                id: req.id.clone(),
                action: act,
                expected_version: req.version,
                reason,
                key,
            }));
        })
    };
    let req_change_handlers = RequisitionChangeHandlers {
        pick: Callback::new(move |act: RequisitionAction| req_change_action.set(Some(act))),
        reason: Callback::new(move |value: String| req_change_reason.set(value)),
        submit: submit_req_change,
        retry: retry_req_change,
        refresh: refresh_req_change,
    };
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Requisitions", &holding_slug)}
            {requisition_create_view(&req_title_now, &req_openings_now, &req_starts_now, &req_description_now, create_saving, create_saved.as_ref(), create_error.as_ref(), create_handlers)}
            section { class: "rec-card", aria_label: "Requisitions",
                h2 { class: "rec-h2", "Requisitions" }
                if waiting {
                    p { class: "rec-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No requisitions yet" }
                        p { class: "rec-muted", "New requisitions will appear here as soon as they arrive." }
                    }
                }
                div { class: "rec-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "rec-row rec-row-active" } else { "rec-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "rec-row-title", "{row.title}" }
                                span { class: "rec-row-sub", "{row.sub}" }
                            }
                            span { class: "rec-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "rec-card", aria_label: "Requisition record",
                    h2 { class: "rec-h2", "Requisition {id}" }
                    match requisition_view(record_pending, (*got_record).as_ref(), want.as_deref()) {
                        View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(req)) => rsx! {
                            { requisition_detail(req) }
                            { requisition_change_view(req, req_action_now, &req_reason_now, req_change_saving, req_change_saved.as_ref(), req_change_error.as_ref(), req_change_handlers) }
                        },
                        View::Ready(None) => not_found("Requisition not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionRecord(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        RequisitionRecordBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn RequisitionRecordBodyView(port: RecPort, holding_slug: String, id: String) -> Element {
    requisition_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn requisition_record_body(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let mut want_pick = use_signal(|| id.clone());
    if want_pick.read().as_str() != id.as_str() {
        want_pick.set(id.clone());
    }
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_requisition_detail(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let want_now = want_pick.read().clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let mut change_action = use_signal(|| None::<RequisitionAction>);
    let mut change_reason = use_signal(String::new);
    let mut change_draft = use_signal(|| None::<RequisitionChangeDraft>);
    let change_port = port.clone();
    let change = use_resource(move || {
        let p = change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = change_draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_requisition(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let req_now = match requisition_detail_view(
        record_pending,
        (*got).as_ref(),
        Some(want_now.as_str()),
    ) {
        View::Ready(Some(detail)) => Some(detail.requisition.clone()),
        _ => None,
    };
    let change_draft_now = change_draft.read().clone();
    let change_pending = *change.state().read() == UseResourceState::Pending;
    let got_change = change.read();
    let change_saved = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Ready(Some(receipt)) => change_draft_now
                .as_ref()
                .filter(|draft| receipt.id == draft.id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let change_error = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let change_saving = held_locked(
        change_draft_now.is_some(),
        change_pending,
        change_error.as_ref(),
    );
    let legal_now = req_now
        .as_ref()
        .map(legal_requisition_actions)
        .unwrap_or_default();
    let action_now = change_action
        .read()
        .clone()
        .filter(|act| legal_now.contains(act))
        .or_else(|| legal_now.first().copied());
    let reason_now = change_reason.read().clone();
    let retry_change = Callback::new(move |_: ()| {
        let mut r = change;
        r.restart();
    });
    let refresh_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut c = change;
        c.restart();
        change_draft.set(None);
        change_action.set(None);
        change_reason.set(String::new());
    });
    let submit_change = {
        let req_for_submit = req_now.clone();
        let action_for_submit = action_now;
        let error_for_submit = change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(change_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(change_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            let (Some(req), Some(act)) = (&req_for_submit, action_for_submit) else {
                return;
            };
            if !legal_requisition_actions(req).contains(&act) {
                return;
            }
            let reason = change_reason.read().trim().to_owned();
            if !review_ok(&reason) {
                return;
            }
            let key = match change_draft.read().clone() {
                Some(current)
                    if current.id == req.id
                        && current.action == act
                        && current.expected_version == req.version
                        && current.reason == reason =>
                {
                    current.key.clone()
                }
                _ => match requisition_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            change_draft.set(Some(RequisitionChangeDraft {
                id: req.id.clone(),
                action: act,
                expected_version: req.version,
                reason,
                key,
            }));
        })
    };
    let change_handlers = RequisitionChangeHandlers {
        pick: Callback::new(move |act: RequisitionAction| change_action.set(Some(act))),
        reason: Callback::new(move |value: String| change_reason.set(value)),
        submit: submit_change,
        retry: retry_change,
        refresh: refresh_change,
    };
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Requisition", &holding_slug)}
            section { class: "rec-card", aria_label: "Requisition record",
                match requisition_detail_view(
                    record_pending,
                    (*got).as_ref(),
                    Some(want_now.as_str()),
                ) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        { requisition_detail(&detail.requisition) }
                        { requisition_history_view(detail) }
                        { requisition_change_view(&detail.requisition, action_now, &reason_now, change_saving, change_saved.as_ref(), change_error.as_ref(), change_handlers) }
                    },
                    View::Ready(None) => not_found("Requisition not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionRecordSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if requisition_record_section_ok(&section) {
        rsx! {
            { RequisitionRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Requisition", &holding_slug)}
                section { class: "rec-card", aria_label: "Requisition record",
                    {not_found("Requisition not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionRecordPane(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    rsx! {
        { RequisitionRecord(port, holding_slug, id) }
    }
}

#[allow(non_snake_case)]
pub fn RequisitionRecordPaneSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if requisition_record_section_ok(&section) {
        rsx! {
            { RequisitionRecordPane(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Requisition", &holding_slug)}
                section { class: "rec-card", aria_label: "Requisition record",
                    {not_found("Requisition not found")}
                }
            }
        }
    }
}
