use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{Card, CardAct, CollabReceipt, DispatchRoster, Exception, ExceptionAction, ExceptionDetail, ExceptionPage, OpenContext, Person, Relation, ServiceError, ServicePort, Support, SupportDetail};
use crate::shared::{CSS, Row, SvcPort, View, collab_error, collab_saved, collab_view_only, epoch_at, error_line, fail_block, fresh_or_none, head, job_reload, join_bits, not_found, retryable, scope_key, section, selection_current, source_line, stamp, view};
use crate::jobs::{job_record_section_supported};
use crate::issue::{intent_key};

pub fn exception_title(exc: &Exception) -> String {
    exc.title.trim().to_owned()
}

pub fn exception_row(exc: &Exception) -> Row {
    Row {
        id: exc.id.clone(),
        title: exception_title(exc),
        sub: join_bits(&[&exc.issue, &exc.area, &exc.status]),
        tag: exc.priority.clone(),
    }
}

pub fn exception_rows(page: &ExceptionPage) -> Vec<Row> {
    page.items.iter().map(exception_row).collect()
}

pub fn exception_summary(page: &ExceptionPage) -> (usize, usize) {
    let mut active = 0;
    let mut awaiting_review = 0;
    for exc in &page.items {
        if matches!(exc.status.as_str(), "closed" | "cancelled") {
            continue;
        }
        active += 1;
        if exc.status == "awaiting_review" {
            awaiting_review += 1;
        }
    }
    (active, awaiting_review)
}

pub fn exception_summary_line(page: &ExceptionPage) -> String {
    let (active, awaiting_review) = exception_summary(page);
    format!("{active} active · {awaiting_review} awaiting independent review")
}

pub fn support_title(support: &Support) -> String {
    support.title.trim().to_owned()
}

pub fn support_managed_text(managed: bool) -> &'static str {
    if managed {
        "This case is managed in Field Service. Continue its service order to change its state."
    } else {
        "Support case readback. Continue in the Support workspace to manage this case."
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionDraft {
    pub id: String,
    pub action: ExceptionAction,
    pub expected_version: i64,
    pub owner_id: Option<String>,
    pub resolution: Option<String>,
    pub priority: Option<String>,
    pub reason: String,
    pub key: String,
}

pub fn exception_replay_held(
    held: Option<&ExceptionDraft>,
    exception_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == exception_id) && error.is_some_and(retryable)
}

pub fn exception_actions(status: &str, can_review: bool) -> Vec<ExceptionAction> {
    exception_actions_for(status, can_review, None, None, None)
}

pub fn exception_actions_for(
    status: &str,
    can_review: bool,
    actor_id: Option<&str>,
    owner_id: Option<&str>,
    resolved_by: Option<&str>,
) -> Vec<ExceptionAction> {
    let actor = actor_id.filter(|value| !value.is_empty());
    let owner = owner_id.filter(|value| !value.is_empty());
    let resolver = resolved_by.filter(|value| !value.is_empty());
    if owner.is_some() && actor.is_none() {
        return Vec::new();
    }
    ExceptionAction::ALL
        .iter()
        .copied()
        .filter(|action| {
            if !action.allows(status) {
                return false;
            }
            if action.manages() {
                if !can_review {
                    return false;
                }
                if matches!(action, ExceptionAction::Approve | ExceptionAction::Reject)
                    && !(actor.is_some()
                        && owner.is_some_and(|known| actor != Some(known))
                        && resolver.is_some_and(|known| actor != Some(known)))
                {
                    return false;
                }
                true
            } else if actor.is_some() && owner.is_some() {
                actor == owner
            } else {
                true
            }
        })
        .collect()
}

pub fn exception_draft_ok(
    action: ExceptionAction,
    owner: &str,
    resolution: &str,
    priority: &str,
    reason: &str,
) -> bool {
    if !(3..=4000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action.needs_owner() {
        let trimmed = owner.trim();
        if trimmed.is_empty() || trimmed.encode_utf16().count() > 180 {
            return false;
        }
    }
    if action.needs_resolution() && !(3..=4000).contains(&resolution.trim().chars().count()) {
        return false;
    }
    if action.needs_priority() && !matches!(priority.trim(), "normal" | "high" | "critical") {
        return false;
    }
    true
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDraft {
    pub job_id: String,
    pub source_version: i64,
    pub policy_id: String,
    pub policy_version: i64,
    pub title: String,
    pub issue: String,
    pub priority: String,
    pub owner_id: String,
    pub key: String,
}

pub fn open_draft_ok(
    policy_id: &str,
    owner: &str,
    title: &str,
    issue: &str,
    priority: &str,
) -> bool {
    if policy_id.trim().is_empty() {
        return false;
    }
    let owner = owner.trim();
    if owner.is_empty() || owner.encode_utf16().count() > 180 {
        return false;
    }
    (3..=160).contains(&title.trim().chars().count())
        && (3..=4000).contains(&issue.trim().chars().count())
        && matches!(priority.trim(), "normal" | "high" | "critical")
}

pub fn open_replay_held(
    held: Option<&OpenDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.job_id == job_id) && error.is_some_and(retryable)
}

pub fn link_replay_held(held: Option<&LinkDraft>, error: Option<&ServiceError>) -> bool {
    held.is_some() && error.is_some_and(retryable)
}

pub fn new_card_replay_held(held: Option<&NewCardDraft>, error: Option<&ServiceError>) -> bool {
    held.is_some() && error.is_some_and(retryable)
}

pub fn open_receipt_matches(draft: &OpenDraft, exc: &Exception) -> bool {
    exc.id == format!("operations-exception-{}", draft.key.trim())
        && exc.source_id == draft.job_id
        && exc.title == draft.title
        && exc.issue == draft.issue
        && exc.priority == draft.priority
        && exc.status == "open"
        && exc.version == 1
}

pub fn relation_row(rel: &Relation) -> Row {
    Row {
        id: rel.id.clone(),
        title: join_bits(&[
            &rel.source_type,
            &rel.source_id,
            &rel.relation,
            &rel.target_type,
            &rel.target_id,
        ]),
        sub: join_bits(&[&rel.status, &rel.version.to_string()]),
        tag: rel.relation.clone(),
    }
}

pub fn card_owner_label(card: &Card) -> String {
    match &card.owner_name {
        Some(name) if !name.trim().is_empty() => name.trim().to_owned(),
        _ => card.owner_id.clone(),
    }
}

pub fn card_row(card: &Card) -> Row {
    Row {
        id: card.id.clone(),
        title: card.title.trim().to_owned(),
        sub: join_bits(&[&card.source_title, &card_owner_label(card), &card.status]),
        tag: card.status.clone(),
    }
}

pub fn card_source_href(card: &Card) -> Option<&str> {
    let href = card.source_href.trim();
    let rest = href.strip_prefix("/field-service/")?;
    let mut parts = rest.split('/');
    let id = parts.next()?;
    let valid_id = !id.is_empty() && !id.contains('\\');
    let valid_tail = match parts.next() {
        None => true,
        Some(section) => parts.next().is_none() && job_record_section_supported(section),
    };
    if valid_id && valid_tail {
        Some(href)
    } else {
        None
    }
}

pub fn card_actions(card: &Card, can_write: bool, can_review: bool) -> Vec<CardAct> {
    if !can_write || card.status != "open" {
        return Vec::new();
    }
    let mut out = Vec::new();
    if card.owner_eligible {
        out.push(CardAct::Complete);
    }
    if can_review {
        out.push(CardAct::Reassign);
        out.push(CardAct::Cancel);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkDraft {
    pub source_type: String,
    pub source_id: String,
    pub target_type: String,
    pub target_id: String,
    pub relation: String,
    pub reason: String,
    pub key: String,
}

pub fn link_draft_ok(
    source_type: &str,
    source_id: &str,
    target_type: &str,
    target_id: &str,
    relation: &str,
    reason: &str,
) -> bool {
    let source_type = source_type.trim();
    let target_type = target_type.trim();
    if !matches!(source_type, "field_service_order" | "support_ticket")
        || !matches!(target_type, "field_service_order" | "support_ticket")
        || !(source_type == "field_service_order" || target_type == "field_service_order")
    {
        return false;
    }
    let source_id = source_id.trim();
    let target_id = target_id.trim();
    if source_id.is_empty()
        || target_id.is_empty()
        || (source_type == target_type && source_id == target_id)
    {
        return false;
    }
    matches!(relation.trim(), "related" | "blocks" | "depends_on" | "duplicates")
        && (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnlinkDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn unlink_replay_held(
    held: Option<&UnlinkDraft>,
    relation_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == relation_id) && error.is_some_and(retryable)
}

pub fn unlink_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCardDraft {
    pub source_id: String,
    pub title: String,
    pub owner_id: String,
    pub due_at: i64,
    pub reason: String,
    pub key: String,
}

pub fn new_card_draft_ok(
    source_id: &str,
    title: &str,
    owner: &str,
    due_text: &str,
    reason: &str,
) -> bool {
    !source_id.trim().is_empty()
        && (3..=160).contains(&title.trim().chars().count())
        && !owner.trim().is_empty()
        && epoch_at(due_text).is_some_and(|at| at >= 1)
        && (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardDraft {
    pub id: String,
    pub action: CardAct,
    pub expected_version: i64,
    pub owner_id: Option<String>,
    pub due_at: Option<i64>,
    pub evidence: Option<String>,
    pub reason: String,
    pub key: String,
}

pub fn card_replay_held(
    held: Option<&CardDraft>,
    card_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == card_id) && error.is_some_and(retryable)
}

pub fn card_draft_ok(
    action: CardAct,
    owner: &str,
    due_text: &str,
    evidence: &str,
    reason: &str,
) -> bool {
    if !(3..=3000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action.needs_evidence()
        && !(3..=4000).contains(&evidence.trim().chars().count())
    {
        return false;
    }
    if action.needs_owner()
        && (owner.trim().is_empty() || !epoch_at(due_text).is_some_and(|at| at >= 1))
    {
        return false;
    }
    true
}

pub struct OpenHandlers {
    pub policy: Callback<String>,
    pub owner: Callback<String>,
    pub priority: Callback<String>,
    pub title: Callback<String>,
    pub issue: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_context: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn open_view(
    context: View<OpenContext>,
    policy_pick: &str,
    owner_pick: &str,
    priority_pick: &str,
    title: &str,
    issue: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Exception>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: OpenHandlers,
) -> Element {
    let ready_ok = open_draft_ok(policy_pick, owner_pick, title, issue, priority_pick);
    rsx! {
        section { class: "svc-card", aria_label: "Open exception",
            h2 { class: "svc-h2", "Open exception" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{exception_title(done)} · {done.status} · version {done.version}. Refresh to reload the job, or open the exception from the exceptions list." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match context {
                View::Wait => rsx! { p { class: "svc-muted", "Loading queue policies…" } },
                View::Fail(context_error) => fail_block(context_error, h.retry_context),
                View::Ready(ctx) => {
                    if !ctx.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so an exception cannot be opened here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This exception has been opened. Refresh to reload the job, or open it from the exceptions list." } }
                    } else if ctx.policies.is_empty() {
                        rsx! { p { class: "svc-muted", "No published queue policy is available for field service orders in this workspace, so an exception cannot be opened here." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-policy", "Queue policy" }
                                    select {
                                        id: "svc-open-policy",
                                        class: "svc-input",
                                        value: "{policy_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.policy.call(event.value()),
                                        for policy in ctx.policies.clone() {
                                            option { key: "{policy.id}", value: "{policy.id}", "{join_bits(&[&policy.name, &policy.area])}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-owner", "Owner" }
                                    select {
                                        id: "svc-open-owner",
                                        class: "svc-input",
                                        value: "{owner_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.owner.call(event.value()),
                                        option { value: "", "Choose person" }
                                        for person in ctx.people.clone() {
                                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                        }
                                    }
                                }
                                if ctx.people.is_empty() {
                                    p { class: "svc-muted", "No eligible people are listed for this workspace." }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-priority", "Priority" }
                                    select {
                                        id: "svc-open-priority",
                                        class: "svc-input",
                                        value: "{priority_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.priority.call(event.value()),
                                        for (value, label) in [("normal", "Normal"), ("high", "High"), ("critical", "Critical")] {
                                            option { key: "{value}", value: "{value}", "{label}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-title", "Title" }
                                    input {
                                        id: "svc-open-title",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "What needs attention?",
                                        value: "{title}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.title.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-issue", "Issue" }
                                    input {
                                        id: "svc-open-issue",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Describe the issue for the owner",
                                        value: "{issue}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.issue.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Open exception" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

fn support_detail(detail: &SupportDetail) -> Element {
    let case = &detail.support;
    rsx! {
        div {
            dl { class: "svc-fields",
                div { class: "svc-field", dt { "Title" } dd { "{support_title(case)}" } }
                div { class: "svc-field", dt { "Status" } dd { "{case.status}" } }
                div { class: "svc-field", dt { "Version" } dd { "{case.version}" } }
                div { class: "svc-field", dt { "Source" } dd { "{case.source_kind}" } }
            }
            p {
                class: "svc-muted",
                style: "white-space:pre-wrap;overflow-wrap:anywhere",
                "{case.issue}"
            }
            p { class: "svc-notice", "{support_managed_text(detail.managed_in_field_service)}" }
            {section("History", &detail.history, "No history recorded yet.")}
        }
    }
}

fn exception_detail(detail: &ExceptionDetail) -> Element {
    let exc = &detail.exception;
    let src_kind = source_line(&detail.source, "kind");
    let src_title = source_line(&detail.source, "title");
    let src_status = source_line(&detail.source, "status");
    let src_version = source_line(&detail.source, "version");
    let src_id = source_line(&detail.source, "id");
    let owner = detail
        .owner_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("\u{2014}");
    rsx! {
        div {
            dl { class: "svc-fields",
                div { class: "svc-field", dt { "Title" } dd { "{exception_title(exc)}" } }
                div { class: "svc-field", dt { "Issue" } dd { "{exc.issue}" } }
                div { class: "svc-field", dt { "Area" } dd { "{exc.area}" } }
                div { class: "svc-field", dt { "Status" } dd { "{exc.status}" } }
                div { class: "svc-field", dt { "Priority" } dd { "{exc.priority}" } }
                div { class: "svc-field", dt { "Source" } dd { "{exc.source_id}" } }
                div { class: "svc-field", dt { "Owner" } dd { "{owner}" } }
                div { class: "svc-field", dt { "Version" } dd { "{exc.version}" } }
                div { class: "svc-field", dt { "Write access" } dd { if detail.can_write { "Allowed" } else { "View only" } } }
                div { class: "svc-field", dt { "Review access" } dd { if detail.can_review { "Allowed" } else { "Not allowed" } } }
            }
            div { class: "svc-section",
                h3 { class: "svc-h3", "Source record" }
                dl { class: "svc-fields",
                    div { class: "svc-field", dt { "Type" } dd { "{src_kind}" } }
                    div { class: "svc-field", dt { "Title" } dd { "{src_title}" } }
                    div { class: "svc-field", dt { "Status" } dd { "{src_status}" } }
                    div { class: "svc-field", dt { "Version" } dd { "{src_version}" } }
                    div { class: "svc-field", dt { "Id" } dd { "{src_id}" } }
                }
            }
            {section("History", &detail.history, "No history recorded yet.")}
        }
    }
}

pub struct ExceptionHandlers {
    pub pick: Callback<ExceptionAction>,
    pub owner: Callback<String>,
    pub resolution: Callback<String>,
    pub priority: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn exception_action_view(
    shown: &Exception,
    can_write: bool,
    can_review: bool,
    actor_id: Option<&str>,
    owner_id: Option<&str>,
    roster: View<DispatchRoster>,
    owner: &str,
    resolution: &str,
    priority: &str,
    reason: &str,
    action: ExceptionAction,
    saving: bool,
    locked: bool,
    saved: Option<&Exception>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: ExceptionHandlers,
) -> Element {
    let actions = exception_actions_for(
        &shown.status,
        can_review,
        actor_id,
        owner_id,
        shown.resolved_by.as_deref(),
    );
    let state_count = ExceptionAction::ALL
        .iter()
        .filter(|act| act.allows(&shown.status))
        .count();
    let ready_ok = exception_draft_ok(action, owner, resolution, priority, reason);
    let people: Vec<Person> = match &roster {
        View::Ready(ready) => ready.people.clone(),
        _ => Vec::new(),
    };
    let roster_wait = matches!(&roster, View::Wait);
    let roster_error = match &roster {
        View::Fail(roster_err) => Some((*roster_err).clone()),
        _ => None,
    };
    let current_owner = owner_id.filter(|value| !value.is_empty());
    let owner_missing =
        current_owner.is_some_and(|cur| !people.iter().any(|person| person.id == cur));
    let owner_label = if action == ExceptionAction::Assign {
        "Owner"
    } else {
        "Escalation owner"
    };
    rsx! {
        section { class: "svc-card", aria_label: "Exception actions",
            h2 { class: "svc-h2", "Exception actions" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload history and the source record." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh exception" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "You do not have write access in this workspace, so this exception cannot be updated here. You can still view it." }
                }
            } else if actions.is_empty() {
                if state_count > 0 {
                    p { class: "svc-muted", "Your selected role cannot perform the actions available for this exception. The assigned owner or an independent reviewer can." }
                } else {
                    p { class: "svc-muted", "No actions are available while this exception is {shown.status}." }
                }
            } else {
                div { class: "svc-chips", role: "group", aria_label: "Exception action",
                    for act in actions.clone() {
                        button {
                            key: "{act.wire()}",
                            class: if act == action { "svc-chip svc-chip-on" } else { "svc-chip" },
                            aria_pressed: if act == action { "true" } else { "false" },
                            disabled: saving || locked,
                            onclick: move |_| h.pick.call(act),
                            "{act.label()}"
                        }
                    }
                }
                if action.needs_owner() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-owner", "{owner_label}" }
                            select {
                                id: "svc-exc-owner",
                                class: "svc-input",
                                value: "{owner}",
                                disabled: saving || locked,
                                onchange: move |event| h.owner.call(event.value()),
                                option { value: "", "Choose person" }
                                if owner_missing {
                                    option { value: "{current_owner.unwrap_or_default()}", "{current_owner.unwrap_or_default()} (current owner)" }
                                }
                                for person in people.clone() {
                                    option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                }
                            }
                        }
                    }
                    if roster_wait {
                        p { class: "svc-muted", "Loading people…" }
                    }
                    if let Some(roster_err) = &roster_error {
                        {fail_block(roster_err, h.retry_roster)}
                    }
                    if !roster_wait && roster_error.is_none() && people.is_empty() && !owner_missing {
                        p { class: "svc-muted", "No eligible people are listed for this workspace." }
                    }
                }
                if action.needs_resolution() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-resolution", "Resolution" }
                            input {
                                id: "svc-exc-resolution",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "How was this resolved?",
                                value: "{resolution}",
                                disabled: saving || locked,
                                oninput: move |event| h.resolution.call(event.value()),
                            }
                        }
                    }
                }
                if action.needs_priority() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-priority", "Priority" }
                            select {
                                id: "svc-exc-priority",
                                class: "svc-input",
                                value: "{priority}",
                                disabled: saving || locked,
                                onchange: move |event| h.priority.call(event.value()),
                                for (value, label) in [("normal", "Normal"), ("high", "High"), ("critical", "Critical")] {
                                    option { key: "{value}", value: "{value}", "{label}" }
                                }
                            }
                        }
                    }
                }
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-exc-reason", "Reason" }
                        input {
                            id: "svc-exc-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this change being made?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "{action.label()}" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh exception" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn relation_detail(rel: &Relation) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Source" } dd { "{rel.source_type} {rel.source_id}" } }
            div { class: "svc-field", dt { "Relation" } dd { "{rel.relation}" } }
            div { class: "svc-field", dt { "Target" } dd { "{rel.target_type} {rel.target_id}" } }
            div { class: "svc-field", dt { "Status" } dd { "{rel.status}" } }
            div { class: "svc-field", dt { "Version" } dd { "{rel.version}" } }
        }
    }
}

fn card_detail(card: &Card) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Title" } dd { "{card.title}" } }
            div { class: "svc-field", dt { "Source" }
                dd {
                    if let Some(href) = card_source_href(card) {
                        a { href: "{href}", "{card.source_title}" }
                        " · {card.source_id}"
                    } else {
                        "{card.source_title} · {card.source_id}"
                    }
                }
            }
            div { class: "svc-field", dt { "Status" } dd { "{card.status}" } }
            div { class: "svc-field", dt { "Owner" } dd { "{card_owner_label(card)}" } }
            div { class: "svc-field", dt { "Due" } dd { "{stamp(&Some(card.due_at))}" } }
            div { class: "svc-field", dt { "Version" } dd { "{card.version}" } }
            if let Some(evidence) = &card.completion_evidence {
                div { class: "svc-field", dt { "Completion evidence" } dd { "{evidence}" } }
            }
        }
    }
}

pub struct LinkHandlers {
    pub source_type: Callback<String>,
    pub source_id: Callback<String>,
    pub target_type: Callback<String>,
    pub target_id: Callback<String>,
    pub relation: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn link_view(
    can_write: bool,
    source_type: &str,
    source_id: &str,
    target_type: &str,
    target_id: &str,
    relation: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: LinkHandlers,
) -> Element {
    let ready_ok = link_draft_ok(source_type, source_id, target_type, target_id, relation, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Link records",
            h2 { class: "svc-h2", "Link records" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so records cannot be linked here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "These records have been linked. Refresh to reload the collaboration list." }
            } else {
                p { class: "svc-muted", "Relations must include a Field Service order. Support sources keep their own access rules." }
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-source-type", "Source type" }
                        select {
                            id: "svc-link-source-type",
                            class: "svc-input",
                            value: "{source_type}",
                            disabled: saving || locked,
                            onchange: move |event| h.source_type.call(event.value()),
                            option { value: "field_service_order", "Field Service order" }
                            option { value: "support_ticket", "Support ticket" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-source-id", "Source id" }
                        input {
                            id: "svc-link-source-id",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order or ticket id",
                            value: "{source_id}",
                            disabled: saving || locked,
                            oninput: move |event| h.source_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-target-type", "Target type" }
                        select {
                            id: "svc-link-target-type",
                            class: "svc-input",
                            value: "{target_type}",
                            disabled: saving || locked,
                            onchange: move |event| h.target_type.call(event.value()),
                            option { value: "field_service_order", "Field Service order" }
                            option { value: "support_ticket", "Support ticket" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-target-id", "Target id" }
                        input {
                            id: "svc-link-target-id",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order or ticket id",
                            value: "{target_id}",
                            disabled: saving || locked,
                            oninput: move |event| h.target_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-relation", "Relation" }
                        select {
                            id: "svc-link-relation",
                            class: "svc-input",
                            value: "{relation}",
                            disabled: saving || locked,
                            onchange: move |event| h.relation.call(event.value()),
                            option { value: "related", "Related" }
                            option { value: "blocks", "Blocks" }
                            option { value: "depends_on", "Depends on" }
                            option { value: "duplicates", "Duplicates" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-reason", "Reason" }
                        input {
                            id: "svc-link-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why are these records linked?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "Create link" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct UnlinkHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn unlink_view(
    can_write: bool,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: UnlinkHandlers,
) -> Element {
    let ready_ok = unlink_draft_ok(reason);
    rsx! {
        section { class: "svc-card", aria_label: "Remove link",
            h2 { class: "svc-h2", "Remove link" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so this link cannot be removed here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This link has been removed. Refresh to reload the collaboration list." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-unlink-reason", "Removal reason" }
                        input {
                            id: "svc-unlink-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this link being removed?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "Remove link" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct NewCardHandlers {
    pub source_id: Callback<String>,
    pub title: Callback<String>,
    pub owner: Callback<String>,
    pub due: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn new_card_view(
    can_write: bool,
    people: &[Person],
    source_id: &str,
    title: &str,
    owner: &str,
    due: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: NewCardHandlers,
) -> Element {
    let ready_ok = new_card_draft_ok(source_id, title, owner, due, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Create action card",
            h2 { class: "svc-h2", "Create action card" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so action cards cannot be created here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This action card has been created. Refresh to reload the collaboration list." }
            } else if people.is_empty() {
                p { class: "svc-muted", "No eligible owners are listed for this workspace, so an action card cannot be created here." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-source", "Service order id" }
                        input {
                            id: "svc-card-source",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order id",
                            value: "{source_id}",
                            disabled: saving || locked,
                            oninput: move |event| h.source_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-title", "Title" }
                        input {
                            id: "svc-card-title",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "What must be done?",
                            value: "{title}",
                            disabled: saving || locked,
                            oninput: move |event| h.title.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-owner", "Owner" }
                        select {
                            id: "svc-card-owner",
                            class: "svc-input",
                            value: "{owner}",
                            disabled: saving || locked,
                            onchange: move |event| h.owner.call(event.value()),
                            option { value: "", "Choose owner" }
                            for person in people.iter().cloned() {
                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-due", "Due (UTC)" }
                        input {
                            id: "svc-card-due",
                            class: "svc-input",
                            r#type: "datetime-local",
                            value: "{due}",
                            disabled: saving || locked,
                            oninput: move |event| h.due.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-reason", "Reason" }
                        input {
                            id: "svc-card-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this action needed?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "Create action card" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct CardHandlers {
    pub pick: Callback<CardAct>,
    pub owner: Callback<String>,
    pub due: Callback<String>,
    pub evidence: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn card_action_view(
    card: &Card,
    people: &[Person],
    can_write: bool,
    can_review: bool,
    action: CardAct,
    owner: &str,
    due: &str,
    evidence: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: CardHandlers,
) -> Element {
    let actions = card_actions(card, can_write, can_review);
    let ready_ok = card_draft_ok(action, owner, due, evidence, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Action card",
            h2 { class: "svc-h2", "Action card" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so this action card cannot be changed here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This action card has been updated. Refresh to reload the collaboration list." }
            } else if actions.is_empty() {
                p { class: "svc-muted", "No actions are available for this card. Completion needs an eligible owner, and reassignment or cancellation needs a reviewer." }
            } else {
                div { class: "svc-chips", role: "group", aria_label: "Card action",
                    for act in actions.clone() {
                        button {
                            key: "{act.wire()}",
                            class: if act == action { "svc-chip svc-chip-on" } else { "svc-chip" },
                            aria_pressed: if act == action { "true" } else { "false" },
                            disabled: saving || locked,
                            onclick: move |_| h.pick.call(act),
                            "{act.label()}"
                        }
                    }
                }
                if action.needs_owner() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-owner", "New owner" }
                            select {
                                id: "svc-act-owner",
                                class: "svc-input",
                                value: "{owner}",
                                disabled: saving || locked,
                                onchange: move |event| h.owner.call(event.value()),
                                option { value: "", "Choose owner" }
                                for person in people.iter().cloned() {
                                    option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-due", "New due (UTC)" }
                            input {
                                id: "svc-act-due",
                                class: "svc-input",
                                r#type: "datetime-local",
                                value: "{due}",
                                disabled: saving || locked,
                                oninput: move |event| h.due.call(event.value()),
                            }
                        }
                    }
                }
                if action.needs_evidence() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-evidence", "Completion evidence" }
                            input {
                                id: "svc-act-evidence",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "What evidence shows this is done?",
                                value: "{evidence}",
                                disabled: saving || locked,
                                oninput: move |event| h.evidence.call(event.value()),
                            }
                        }
                    }
                }
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-act-reason", "Reason" }
                        input {
                            id: "svc-act-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this change being made?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "{action.label()} card" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

#[allow(non_snake_case)]
pub fn ExceptionList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}exceptions", scope_key(&holding_slug, &port));
    rsx! {
        ExceptionListBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ExceptionListBodyView(port: SvcPort, holding_slug: String) -> Element {
    exception_list_body(port.0, holding_slug)
}

fn exception_list_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_exceptions().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let result = match want.as_deref() {
                Some(id) => p.get_exception_detail(id).await,
                None => Ok(None),
            };
            fresh_or_none(selection_current(&want, &*picked.read()), result)
        }
    });
    let third = port.clone();
    let roster = use_resource(move || {
        let p = third.clone();
        async move { p.dispatch_roster().await }
    });
    let mut owner_pick = use_signal(String::new);
    let mut resolution = use_signal(String::new);
    let mut priority_pick = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| ExceptionAction::Acknowledge);
    let mut draft = use_signal(|| None::<ExceptionDraft>);
    let mut exc_key_error = use_signal(|| None::<String>);
    let fourth = port.clone();
    let excact = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .exception_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.resolution.as_deref(),
                        want.priority.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error, summary_line) = match view((*got).as_ref()) {
        View::Ready(page) => (
            exception_rows(page),
            None,
            Some(exception_summary_line(page)),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_roster = roster.read();
    let got_act = excact.read();
    let detail_exc = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.exception.clone()),
        _ => None,
    };
    let detail_review = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.can_review,
        _ => false,
    };
    let detail_actor = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.actor_id.clone(),
        _ => None,
    };
    let detail_owner = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.owner_id.clone(),
        _ => None,
    };
    let saved_exc = match view((*got_act).as_ref()) {
        View::Ready(Some(exc)) => Some(exc.clone()),
        _ => None,
    };
    let action_error = match view((*got_act).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_exc = saved_exc.clone().or_else(|| detail_exc.clone());
    let saving = draft.read().is_some() && *excact.state().read() == UseResourceState::Pending;
    let owner_now = owner_pick.read().clone();
    let priority_now = {
        let held = priority_pick.read().clone();
        if held.trim().is_empty() {
            shown_exc
                .as_ref()
                .map(|exc| {
                    if matches!(exc.priority.as_str(), "normal" | "high" | "critical") {
                        exc.priority.clone()
                    } else {
                        "normal".to_owned()
                    }
                })
                .unwrap_or_else(|| "normal".to_owned())
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_exc
            .as_ref()
            .map(|exc| {
                exception_actions_for(
                    &exc.status,
                    detail_review,
                    detail_actor.as_deref(),
                    detail_owner.as_deref(),
                    exc.resolved_by.as_deref(),
                )
            });
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_act = Callback::new(move |_: ()| {
        let mut r = excact;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        draft.set(None);
        exc_key_error.set(None);
        owner_pick.set(String::new());
        resolution.set(String::new());
        priority_pick.set(String::new());
        reason.set(String::new());
    });
    let exc_key_error_now = exc_key_error.read().clone();
    let handlers = ExceptionHandlers {
        pick: Callback::new(move |act: ExceptionAction| action_pick.set(act)),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        resolution: Callback::new(move |value: String| resolution.set(value)),
        priority: Callback::new(move |value: String| priority_pick.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let exc_for_submit = shown_exc.clone();
            let owner_for_submit = owner_now.clone();
            let priority_for_submit = priority_now.clone();
            let review_for_submit = detail_review;
            let actor_for_submit = detail_actor.clone();
            let owner_id_for_submit = detail_owner.clone();
            let write_for_submit = match view((*got_record).as_ref()) {
                View::Ready(Some(detail)) => detail.can_write,
                _ => false,
            };
            let replay_for_submit = {
                let held = draft.read().clone();
                let shown_id = exc_for_submit
                    .as_ref()
                    .map(|exc| exc.id.clone())
                    .unwrap_or_default();
                exception_replay_held(held.as_ref(), &shown_id, action_error.as_ref())
            };
            let saved_for_submit = excact;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    exc_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(exc) = exc_for_submit.clone() else {
                    return;
                };
                if !write_for_submit
                    || !exception_actions_for(
                        &exc.status,
                        review_for_submit,
                        actor_for_submit.as_deref(),
                        owner_id_for_submit.as_deref(),
                        exc.resolved_by.as_deref(),
                    )
                    .contains(&action_now)
                {
                    return;
                }
                let text = reason.read().clone();
                let res_text = resolution.read().clone();
                if !exception_draft_ok(
                    action_now,
                    &owner_for_submit,
                    &res_text,
                    &priority_for_submit,
                    &text,
                ) {
                    return;
                }
                let Some(key) = intent_key() else {
                    exc_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                exc_key_error.set(None);
                draft.set(Some(ExceptionDraft {
                    id: exc.id.clone(),
                    action: action_now,
                    expected_version: exc.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    resolution: if action_now.needs_resolution() {
                        Some(res_text.trim().to_owned())
                    } else {
                        None
                    },
                    priority: if action_now.needs_priority() {
                        Some(priority_for_submit.clone())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_act,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            exc_key_error.set(None);
        }),
    };
    let exc_locked_now = {
        let held = draft.read().clone();
        let shown_id = shown_exc
            .as_ref()
            .map(|exc| exc.id.clone())
            .unwrap_or_default();
        exception_replay_held(held.as_ref(), &shown_id, action_error.as_ref())
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Exceptions", &holding_slug)}
            section { class: "svc-card", aria_label: "Exceptions",
                h2 { class: "svc-h2", "Exceptions" }
                if let Some(line) = &summary_line {
                    p { class: "svc-muted", "{line}" }
                }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No exceptions yet" }
                        p { class: "svc-muted", "New exceptions will appear here as soon as they arrive." }
                    }
                }
                div { class: "svc-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                exc_key_error.set(None);
                                owner_pick.set(String::new());
                                resolution.set(String::new());
                                priority_pick.set(String::new());
                                reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "svc-card", aria_label: "Exception record",
                    h2 { class: "svc-h2", "Exception {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            div {
                                {exception_detail(detail)}
                                if let Some(shown) = &shown_exc {
                                    {exception_action_view(shown, detail.can_write, detail.can_review, detail.actor_id.as_deref(), detail.owner_id.as_deref(), view((*got_roster).as_ref()), &owner_now, &resolution.read().clone(), &priority_now, &reason.read().clone(), action_now, saving, exc_locked_now, saved_exc.as_ref(), action_error.as_ref(), exc_key_error_now.as_deref(), handlers)}
                                }
                            }
                        },
                        View::Ready(None) => not_found("Exception not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExceptionRecord(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}exception\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        ExceptionRecordBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn ExceptionRecordBodyView(port: SvcPort, holding_slug: String, id: String) -> Element {
    exception_record_body(port.0, holding_slug, id)
}

fn exception_record_body(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_exception_detail(&want).await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut owner_pick = use_signal(String::new);
    let mut resolution = use_signal(String::new);
    let mut priority_pick = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| ExceptionAction::Acknowledge);
    let mut draft = use_signal(|| None::<ExceptionDraft>);
    let mut exc_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let excact = use_resource(move || {
        let p = third.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .exception_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.resolution.as_deref(),
                        want.priority.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_roster = roster.read();
    let got_act = excact.read();
    let detail_exc = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.exception.clone()),
        _ => None,
    };
    let detail_review = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.can_review,
        _ => false,
    };
    let detail_actor = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.actor_id.clone(),
        _ => None,
    };
    let detail_owner = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.owner_id.clone(),
        _ => None,
    };
    let saved_exc = match view((*got_act).as_ref()) {
        View::Ready(Some(exc)) => Some(exc.clone()),
        _ => None,
    };
    let action_error = match view((*got_act).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_exc = saved_exc.clone().or_else(|| detail_exc.clone());
    let saving = draft.read().is_some() && *excact.state().read() == UseResourceState::Pending;
    let owner_now = owner_pick.read().clone();
    let priority_now = {
        let held = priority_pick.read().clone();
        if held.trim().is_empty() {
            shown_exc
                .as_ref()
                .map(|exc| {
                    if matches!(exc.priority.as_str(), "normal" | "high" | "critical") {
                        exc.priority.clone()
                    } else {
                        "normal".to_owned()
                    }
                })
                .unwrap_or_else(|| "normal".to_owned())
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_exc
            .as_ref()
            .map(|exc| {
                exception_actions_for(
                    &exc.status,
                    detail_review,
                    detail_actor.as_deref(),
                    detail_owner.as_deref(),
                    exc.resolved_by.as_deref(),
                )
            });
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_act = Callback::new(move |_: ()| {
        let mut r = excact;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        draft.set(None);
        exc_key_error.set(None);
        owner_pick.set(String::new());
        resolution.set(String::new());
        priority_pick.set(String::new());
        reason.set(String::new());
    });
    let exc_key_error_now = exc_key_error.read().clone();
    let handlers = ExceptionHandlers {
        pick: Callback::new(move |act: ExceptionAction| action_pick.set(act)),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        resolution: Callback::new(move |value: String| resolution.set(value)),
        priority: Callback::new(move |value: String| priority_pick.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let exc_for_submit = shown_exc.clone();
            let owner_for_submit = owner_now.clone();
            let priority_for_submit = priority_now.clone();
            let review_for_submit = detail_review;
            let actor_for_submit = detail_actor.clone();
            let owner_id_for_submit = detail_owner.clone();
            let write_for_submit = match view((*got).as_ref()) {
                View::Ready(Some(detail)) => detail.can_write,
                _ => false,
            };
            let replay_for_submit = {
                let held = draft.read().clone();
                let shown_id = exc_for_submit
                    .as_ref()
                    .map(|exc| exc.id.clone())
                    .unwrap_or_default();
                exception_replay_held(held.as_ref(), &shown_id, action_error.as_ref())
            };
            let saved_for_submit = excact;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    exc_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(exc) = exc_for_submit.clone() else {
                    return;
                };
                if !write_for_submit
                    || !exception_actions_for(
                        &exc.status,
                        review_for_submit,
                        actor_for_submit.as_deref(),
                        owner_id_for_submit.as_deref(),
                        exc.resolved_by.as_deref(),
                    )
                    .contains(&action_now)
                {
                    return;
                }
                let text = reason.read().clone();
                let res_text = resolution.read().clone();
                if !exception_draft_ok(
                    action_now,
                    &owner_for_submit,
                    &res_text,
                    &priority_for_submit,
                    &text,
                ) {
                    return;
                }
                let Some(key) = intent_key() else {
                    exc_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                exc_key_error.set(None);
                draft.set(Some(ExceptionDraft {
                    id: exc.id.clone(),
                    action: action_now,
                    expected_version: exc.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    resolution: if action_now.needs_resolution() {
                        Some(res_text.trim().to_owned())
                    } else {
                        None
                    },
                    priority: if action_now.needs_priority() {
                        Some(priority_for_submit.clone())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_act,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            exc_key_error.set(None);
        }),
    };
    let exc_locked_now = {
        let held = draft.read().clone();
        let shown_id = shown_exc
            .as_ref()
            .map(|exc| exc.id.clone())
            .unwrap_or_default();
        exception_replay_held(held.as_ref(), &shown_id, action_error.as_ref())
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Exception", &holding_slug)}
            section { class: "svc-card", aria_label: "Exception record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div {
                            {exception_detail(detail)}
                            if let Some(shown) = &shown_exc {
                                {exception_action_view(shown, detail.can_write, detail.can_review, detail.actor_id.as_deref(), detail.owner_id.as_deref(), view((*got_roster).as_ref()), &owner_now, &resolution.read().clone(), &priority_now, &reason.read().clone(), action_now, saving, exc_locked_now, saved_exc.as_ref(), action_error.as_ref(), exc_key_error_now.as_deref(), handlers)}
                            }
                        }
                    },
                    View::Ready(None) => not_found("Exception not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupportRecord(port: Arc<dyn ServicePort>, holding_slug: String, ticket_id: String) -> Element {
    let scope = format!("{}\u{1f}support\u{1f}{ticket_id}", scope_key(&holding_slug, &port));
    rsx! {
        SupportRecordBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug, ticket_id: ticket_id }
    }
}

#[component]
fn SupportRecordBodyView(port: SvcPort, holding_slug: String, ticket_id: String) -> Element {
    support_record_body(port.0, holding_slug, ticket_id)
}

fn support_record_body(port: Arc<dyn ServicePort>, holding_slug: String, ticket_id: String) -> Element {
    let first = port.clone();
    let want = ticket_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_support(&want).await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let got = record.read();
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Support case", &holding_slug)}
            section { class: "svc-card", aria_label: "Support case record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div {
                            {support_detail(detail)}
                        }
                    },
                    View::Ready(None) => not_found("Support case not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CollaborationList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}collaboration", scope_key(&holding_slug, &port));
    rsx! {
        CollaborationListBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn CollaborationListBodyView(port: SvcPort, holding_slug: String) -> Element {
    collaboration_list_body(port.0, holding_slug)
}

fn collaboration_list_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_collaboration().await }
    });
    let mut picked_rel = use_signal(|| None::<String>);
    let mut picked_card = use_signal(|| None::<String>);
    let mut link_source_type = use_signal(|| "field_service_order".to_owned());
    let mut link_source_id = use_signal(String::new);
    let mut link_target_type = use_signal(|| "support_ticket".to_owned());
    let mut link_target_id = use_signal(String::new);
    let mut link_relation = use_signal(|| "related".to_owned());
    let mut link_reason = use_signal(String::new);
    let mut link_draft = use_signal(|| None::<LinkDraft>);
    let mut link_key_error = use_signal(|| None::<String>);
    let mut unlink_reason = use_signal(String::new);
    let mut unlink_draft = use_signal(|| None::<UnlinkDraft>);
    let mut unlink_key_error = use_signal(|| None::<String>);
    let mut new_source_id = use_signal(String::new);
    let mut new_title = use_signal(String::new);
    let mut new_owner = use_signal(String::new);
    let mut new_due = use_signal(String::new);
    let mut new_reason = use_signal(String::new);
    let mut new_card_draft = use_signal(|| None::<NewCardDraft>);
    let mut new_card_key_error = use_signal(|| None::<String>);
    let mut act_pick = use_signal(|| CardAct::Complete);
    let mut act_owner = use_signal(String::new);
    let mut act_due = use_signal(String::new);
    let mut act_evidence = use_signal(String::new);
    let mut act_reason = use_signal(String::new);
    let mut card_draft = use_signal(|| None::<CardDraft>);
    let mut card_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let linked = use_resource(move || {
        let p = second.clone();
        async move {
            let current = link_draft.read().clone();
            match current {
                Some(want) => p
                    .create_relation(
                        &want.source_type,
                        &want.source_id,
                        &want.target_type,
                        &want.target_id,
                        &want.relation,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let unlinked = use_resource(move || {
        let p = third.clone();
        async move {
            let current = unlink_draft.read().clone();
            match current {
                Some(want) => p
                    .remove_relation(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let created = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = new_card_draft.read().clone();
            match current {
                Some(want) => p
                    .create_card(
                        &want.source_id,
                        &want.title,
                        &want.owner_id,
                        want.due_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let changed = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = card_draft.read().clone();
            match current {
                Some(want) => p
                    .change_card(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.due_at,
                        want.evidence.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let page = match view((*got).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let can_write = page.as_ref().is_some_and(|page| page.can_write);
    let can_review = page.as_ref().is_some_and(|page| page.can_review);
    let people_now: Vec<Person> = page
        .as_ref()
        .map(|page| page.people.clone())
        .unwrap_or_default();
    let rel_rows: Vec<Row> = page
        .as_ref()
        .map(|page| page.relations.iter().map(relation_row).collect())
        .unwrap_or_default();
    let card_rows: Vec<Row> = page
        .as_ref()
        .map(|page| page.cards.iter().map(card_row).collect())
        .unwrap_or_default();
    let shown_rel = page.as_ref().and_then(|page| {
        picked_rel
            .read()
            .as_ref()
            .and_then(|id| page.relations.iter().find(|rel| &rel.id == id).cloned())
    });
    let shown_card = page.as_ref().and_then(|page| {
        picked_card
            .read()
            .as_ref()
            .and_then(|id| page.cards.iter().find(|card| &card.id == id).cloned())
    });
    let got_linked = linked.read();
    let saved_link = match view((*got_linked).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let link_error = match view((*got_linked).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_link =
        link_draft.read().is_some() && *linked.state().read() == UseResourceState::Pending;
    let got_unlinked = unlinked.read();
    let saved_unlink = match view((*got_unlinked).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let unlink_error = match view((*got_unlinked).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_unlink =
        unlink_draft.read().is_some() && *unlinked.state().read() == UseResourceState::Pending;
    let got_created = created.read();
    let saved_card = match view((*got_created).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let new_card_error = match view((*got_created).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_new_card =
        new_card_draft.read().is_some() && *created.state().read() == UseResourceState::Pending;
    let got_changed = changed.read();
    let saved_change = match view((*got_changed).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let change_error = match view((*got_changed).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_change =
        card_draft.read().is_some() && *changed.state().read() == UseResourceState::Pending;
    let link_replay_held_now = {
        let held = link_draft.read().clone();
        link_replay_held(held.as_ref(), link_error.as_ref())
    };
    let new_card_replay_held_now = {
        let held = new_card_draft.read().clone();
        new_card_replay_held(held.as_ref(), new_card_error.as_ref())
    };
    let unlink_replay_held_now = {
        let held = unlink_draft.read().clone();
        let shown_id = shown_rel
            .as_ref()
            .map(|rel| rel.id.clone())
            .unwrap_or_default();
        unlink_replay_held(held.as_ref(), &shown_id, unlink_error.as_ref())
    };
    let card_replay_held_now = {
        let held = card_draft.read().clone();
        let shown_id = shown_card
            .as_ref()
            .map(|card| card.id.clone())
            .unwrap_or_default();
        card_replay_held(held.as_ref(), &shown_id, change_error.as_ref())
    };
    let action_now = {
        let held = act_pick.read().clone();
        let allowed = shown_card
            .as_ref()
            .map(|card| card_actions(card, can_write, can_review));
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_link = Callback::new(move |_: ()| {
        let mut r = linked;
        r.restart();
    });
    let retry_unlink = Callback::new(move |_: ()| {
        let mut r = unlinked;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_changed = Callback::new(move |_: ()| {
        let mut r = changed;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        link_draft.set(None);
        link_key_error.set(None);
        link_source_id.set(String::new());
        link_target_id.set(String::new());
        link_reason.set(String::new());
        unlink_draft.set(None);
        unlink_key_error.set(None);
        unlink_reason.set(String::new());
        new_card_draft.set(None);
        new_card_key_error.set(None);
        new_source_id.set(String::new());
        new_title.set(String::new());
        new_owner.set(String::new());
        new_due.set(String::new());
        new_reason.set(String::new());
        card_draft.set(None);
        card_key_error.set(None);
        act_owner.set(String::new());
        act_due.set(String::new());
        act_evidence.set(String::new());
        act_reason.set(String::new());
    });
    let link_key_error_now = link_key_error.read().clone();
    let unlink_key_error_now = unlink_key_error.read().clone();
    let new_card_key_error_now = new_card_key_error.read().clone();
    let card_key_error_now = card_key_error.read().clone();
    let want_rel = picked_rel.read().clone();
    let want_card = picked_card.read().clone();
    let link_handlers = LinkHandlers {
        source_type: Callback::new(move |value: String| link_source_type.set(value)),
        source_id: Callback::new(move |value: String| link_source_id.set(value)),
        target_type: Callback::new(move |value: String| link_target_type.set(value)),
        target_id: Callback::new(move |value: String| link_target_id.set(value)),
        relation: Callback::new(move |value: String| link_relation.set(value)),
        reason: Callback::new(move |value: String| link_reason.set(value)),
        submit: {
            let replay_for_submit = link_replay_held_now;
            let linked_for_submit = linked;
            Callback::new(move |_: ()| {
                if link_draft.read().is_some() && linked_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    link_key_error.set(None);
                    let mut r = linked_for_submit;
                    r.restart();
                    return;
                }
                let source_type = link_source_type.read().clone();
            let source_id = link_source_id.read().clone();
            let target_type = link_target_type.read().clone();
            let target_id = link_target_id.read().clone();
            let relation = link_relation.read().clone();
            let text = link_reason.read().clone();
            if !link_draft_ok(
                &source_type,
                &source_id,
                &target_type,
                &target_id,
                &relation,
                &text,
            ) {
                return;
            }
            let Some(key) = intent_key() else {
                link_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            link_key_error.set(None);
            link_draft.set(Some(LinkDraft {
                source_type: source_type.trim().to_owned(),
                source_id: source_id.trim().to_owned(),
                target_type: target_type.trim().to_owned(),
                target_id: target_id.trim().to_owned(),
                relation: relation.trim().to_owned(),
                reason: text.trim().to_owned(),
                key,
            }));
            })
        },
        refresh,
        retry: retry_link,
        dismiss: Callback::new(move |_: ()| {
            link_draft.set(None);
            link_key_error.set(None);
        }),
    };
    let unlink_handlers = UnlinkHandlers {
        reason: Callback::new(move |value: String| unlink_reason.set(value)),
        submit: {
            let rel_for_submit = shown_rel.clone();
            let replay_for_submit = unlink_replay_held_now;
            let saved_for_submit = unlinked;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    unlink_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if unlink_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(rel) = rel_for_submit.clone() else {
                    return;
                };
                let text = unlink_reason.read().clone();
                if !unlink_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    unlink_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                unlink_key_error.set(None);
                unlink_draft.set(Some(UnlinkDraft {
                    id: rel.id.clone(),
                    expected_version: rel.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_unlink,
        dismiss: Callback::new(move |_: ()| {
            unlink_draft.set(None);
            unlink_key_error.set(None);
        }),
    };
    let new_card_handlers = NewCardHandlers {
        source_id: Callback::new(move |value: String| new_source_id.set(value)),
        title: Callback::new(move |value: String| new_title.set(value)),
        owner: Callback::new(move |value: String| new_owner.set(value)),
        due: Callback::new(move |value: String| new_due.set(value)),
        reason: Callback::new(move |value: String| new_reason.set(value)),
        submit: {
            let replay_for_submit = new_card_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if new_card_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    new_card_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let source_id = new_source_id.read().clone();
            let title = new_title.read().clone();
            let owner = new_owner.read().clone();
            let due = new_due.read().clone();
            let text = new_reason.read().clone();
            if !new_card_draft_ok(&source_id, &title, &owner, &due, &text) {
                return;
            }
            let Some(at) = epoch_at(&due) else {
                return;
            };
            let Some(key) = intent_key() else {
                new_card_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            new_card_key_error.set(None);
            new_card_draft.set(Some(NewCardDraft {
                source_id: source_id.trim().to_owned(),
                title: title.trim().to_owned(),
                owner_id: owner.trim().to_owned(),
                due_at: at,
                reason: text.trim().to_owned(),
                key,
            }));
            })
        },
        refresh,
        retry: retry_created,
        dismiss: Callback::new(move |_: ()| {
            new_card_draft.set(None);
            new_card_key_error.set(None);
        }),
    };
    let card_handlers = CardHandlers {
        pick: Callback::new(move |act: CardAct| act_pick.set(act)),
        owner: Callback::new(move |value: String| act_owner.set(value)),
        due: Callback::new(move |value: String| act_due.set(value)),
        evidence: Callback::new(move |value: String| act_evidence.set(value)),
        reason: Callback::new(move |value: String| act_reason.set(value)),
        submit: {
            let card_for_submit = shown_card.clone();
            let replay_for_submit = card_replay_held_now;
            let saved_for_submit = changed;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    card_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if card_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(card) = card_for_submit.clone() else {
                    return;
                };
                if !card_actions(&card, can_write, can_review).contains(&action_now) {
                    return;
                }
                let owner = act_owner.read().clone();
                let due = act_due.read().clone();
                let evidence = act_evidence.read().clone();
                let text = act_reason.read().clone();
                if !card_draft_ok(action_now, &owner, &due, &evidence, &text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    card_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                card_key_error.set(None);
                card_draft.set(Some(CardDraft {
                    id: card.id.clone(),
                    action: action_now,
                    expected_version: card.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner.trim().to_owned())
                    } else {
                        None
                    },
                    due_at: if action_now.needs_owner() {
                        epoch_at(&due)
                    } else {
                        None
                    },
                    evidence: if action_now.needs_evidence() {
                        Some(evidence.trim().to_owned())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_changed,
        dismiss: Callback::new(move |_: ()| {
            card_draft.set(None);
            card_key_error.set(None);
        }),
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Collaboration", &holding_slug)}
            section { class: "svc-card", aria_label: "Collaboration",
                h2 { class: "svc-h2", "Collaboration" }
                p { class: "svc-muted", "Link Service orders and route accountable actions with their authorized source records." }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if page.is_some() && rel_rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No links yet" }
                        p { class: "svc-muted", "Linked Service orders and support tickets will appear here." }
                    }
                }
                div { class: "svc-rows",
                    for row in rel_rows.clone() {
                        button {
                            key: "rel-{row.id}",
                            class: if want_rel.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want_rel.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked_rel.set(Some(row.id.clone()));
                                unlink_draft.set(None);
                                unlink_key_error.set(None);
                                unlink_reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
                if page.is_some() && card_rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No action cards yet" }
                        p { class: "svc-muted", "Accountable actions for Service orders will appear here." }
                    }
                }
                div { class: "svc-rows",
                    for row in card_rows.clone() {
                        button {
                            key: "card-{row.id}",
                            class: if want_card.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want_card.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked_card.set(Some(row.id.clone()));
                                card_draft.set(None);
                                card_key_error.set(None);
                                act_owner.set(String::new());
                                act_due.set(String::new());
                                act_evidence.set(String::new());
                                act_reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if page.is_some() {
                {link_view(can_write, &link_source_type.read().clone(), &link_source_id.read().clone(), &link_target_type.read().clone(), &link_target_id.read().clone(), &link_relation.read().clone(), &link_reason.read().clone(), saving_link, link_replay_held_now, saved_link.as_ref(), link_error.as_ref(), link_key_error_now.as_deref(), link_handlers)}
                {new_card_view(can_write, &people_now, &new_source_id.read().clone(), &new_title.read().clone(), &new_owner.read().clone(), &new_due.read().clone(), &new_reason.read().clone(), saving_new_card, new_card_replay_held_now, saved_card.as_ref(), new_card_error.as_ref(), new_card_key_error_now.as_deref(), new_card_handlers)}
            }
            if let Some(rel) = &shown_rel {
                section { class: "svc-card", aria_label: "Linked records",
                    h2 { class: "svc-h2", "Linked records" }
                    {relation_detail(rel)}
                }
                {unlink_view(can_write, &unlink_reason.read().clone(), saving_unlink, unlink_replay_held_now, saved_unlink.as_ref(), unlink_error.as_ref(), unlink_key_error_now.as_deref(), unlink_handlers)}
            }
            if let Some(card) = &shown_card {
                section { class: "svc-card", aria_label: "Action card record",
                    h2 { class: "svc-h2", "Action card" }
                    {card_detail(card)}
                }
                {card_action_view(card, &people_now, can_write, can_review, action_now, &act_owner.read().clone(), &act_due.read().clone(), &act_evidence.read().clone(), &act_reason.read().clone(), saving_change, card_replay_held_now, saved_change.as_ref(), change_error.as_ref(), card_key_error_now.as_deref(), card_handlers)}
            }
        }
    }
}
