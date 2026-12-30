use std::collections::{BTreeMap};

use std::sync::Arc;

use dioxus::prelude::*;

use crate::AssetsPort;

use crate::port::{AssetsError, CreatePlanRequest, LIST_PAGE_SIZE, Occurrence, Plan, PlanChangeRequest, PlanDetailView, PlanPage, RevisePlanRequest, WorkWorkspaceView};

use crate::docs::{DocPanel};

use crate::shared::{AssignPort, CSS, PLAN_OVERLAY_CSS, Row, View, datetime_input_text, discard_clears, distinct_texts, drawer_dirty, error_line, fail_block, focus_plan_row, guard_close, has_next_page, head, join_bits, kept_drawer_pick, next_shown, not_found, pick_after_detail, plan_action_dirty, plan_focus_after_close, plan_overlay_id, plan_row_dom_id, port_scope, record_heading, record_unavailable, record_unavailable_block, retry_after_reject, revise_dirty, same_pick, scheduled_text, selected_detail, shown_count, view, work_datetime_ms, work_reason_error};

use crate::work::{SpareJournalPanel, WorkActionPanel, selected_work_detail, work_asset_label, work_detail_view};

pub fn plan_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<PlanDetailView>, AssetsError>>,
) -> Option<String> {
    pick_after_detail(picked, detail)
}

pub fn selected_plan_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<PlanDetailView>, AssetsError>>,
) -> Option<&'a PlanDetailView> {
    selected_detail(picked, detail, |view| view.plan.id.as_str())
}

pub fn plan_page_rows(page: &PlanPage, shown: usize) -> Vec<Row> {
    let all = plan_rows(page);
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn plan_matches(plan: &Plan, term: &str, state: &str, priority: &str) -> bool {
    let want = term.trim().to_lowercase();
    let found = want.is_empty()
        || [
            plan.title.as_str(),
            plan.asset_code.as_str(),
            plan.asset_name.as_str(),
            plan.priority.as_str(),
            plan.state.as_str(),
            plan.owner.as_str(),
            plan.time_zone.as_str(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(&want));
    found
        && (state.trim().is_empty() || plan.state.trim() == state.trim())
        && (priority.trim().is_empty() || plan.priority.trim() == priority.trim())
}

pub fn matching_plans<'a>(
    page: &'a PlanPage,
    term: &str,
    state: &str,
    priority: &str,
) -> Vec<&'a Plan> {
    page.items
        .iter()
        .filter(|plan| plan_matches(plan, term, state, priority))
        .collect()
}

pub fn plan_states(page: &PlanPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|plan| plan.state.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn plan_priorities(page: &PlanPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|plan| plan.priority.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn plan_page_rows_filtered(
    page: &PlanPage,
    term: &str,
    state: &str,
    priority: &str,
    shown: usize,
) -> Vec<Row> {
    let all: Vec<Row> = matching_plans(page, term, state, priority)
        .iter()
        .map(|plan| plan_row(*plan))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn generated_occurrences<'a>(view: &'a PlanDetailView) -> Vec<&'a Occurrence> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out: Vec<&Occurrence> = Vec::new();
    for occurrence in &view.occurrences {
        let work_id = occurrence.work_order_id.trim();
        if work_id.is_empty() || seen.contains(&work_id) {
            continue;
        }
        seen.push(work_id);
        out.push(occurrence);
    }
    out
}

pub fn occurrence_row(occurrence: &Occurrence) -> Row {
    let work_id = occurrence.work_order_id.trim();
    Row {
        id: work_id.to_owned(),
        title: join_bits(&[&occurrence.due_local, &occurrence.status]),
        sub: join_bits(&[
            &scheduled_text(Some(occurrence.due_at)),
            &format!("Work {work_id}"),
        ]),
        amount: work_id.to_owned(),
    }
}

pub fn plan_row(plan: &Plan) -> Row {
    Row {
        id: plan.id.clone(),
        title: join_bits(&[&plan.asset_code, &plan.title]),
        sub: join_bits(&[
            "Preventive",
            &format!("every {} days", plan.interval_days),
            &plan.time_zone,
            &plan.priority,
            &plan.state,
        ]),
        amount: String::new(),
    }
}

pub fn plan_rows(page: &PlanPage) -> Vec<Row> {
    page.items.iter().map(plan_row).collect()
}

pub fn plan_is_owner(view: &PlanDetailView) -> bool {
    !view.actor_id.trim().is_empty() && view.plan.owner_id == view.actor_id
}

pub fn plan_allowed_actions(view: &PlanDetailView) -> Vec<&'static str> {
    if !view.can_write || view.plan.state == "cancelled" {
        return Vec::new();
    }
    let mut actions = Vec::new();
    let actor_known = !view.actor_id.trim().is_empty();
    if view.can_review
        && matches!(view.plan.state.as_str(), "draft" | "paused")
        && actor_known
        && view.plan.edited_by != view.actor_id
        && view.plan.owner_eligible
    {
        actions.push("activate");
    }
    if view.plan.state == "active" && (plan_is_owner(view) || view.can_review) {
        actions.push("generate");
    }
    if view.can_review && view.plan.state == "active" {
        actions.push("pause");
    }
    if view.can_review {
        actions.push("cancel");
    }
    actions
}

pub fn plan_after_status(action: &str) -> &'static str {
    match action {
        "activate" | "generate" => "active",
        "pause" => "paused",
        "cancel" => "cancelled",
        _ => "",
    }
}

pub fn plan_action_label(action: &str) -> &'static str {
    match action {
        "activate" => "Review and activate",
        "generate" => "Generate due work",
        "pause" => "Pause for revision",
        "cancel" => "Cancel future occurrences",
        _ => "Record action",
    }
}

pub fn plan_action_blocker(view: &PlanDetailView, action: &str) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to change preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if plan_allowed_actions(view).contains(&action) {
        return None;
    }
    Some(match action {
        "activate" => {
            "Only an eligible reviewer other than the editor can activate this plan, and the assigned owner must still be eligible."
                .to_owned()
        }
        "generate" => {
            "Only the assigned owner or an eligible reviewer can generate due work from an active plan."
                .to_owned()
        }
        "pause" => "Only an eligible reviewer can pause an active plan.".to_owned(),
        "cancel" => "Only an eligible reviewer can cancel this plan.".to_owned(),
        _ => format!(
            "Plan in state {} cannot be {}. Refresh to review the current plan.",
            view.plan.state, action
        ),
    })
}

pub fn plan_blocker(view: &PlanDetailView) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to change preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if view.plan.state == "cancelled" {
        return Some("This plan is cancelled and cannot change further.".to_owned());
    }
    if plan_allowed_actions(view).is_empty() {
        return Some(
            "No plan action is available for your role in the plan's current state.".to_owned(),
        );
    }
    None
}

pub fn revise_blocker(view: &PlanDetailView) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to revise preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if !matches!(view.plan.state.as_str(), "draft" | "paused") {
        return Some(
            "Only a draft or paused plan can be revised. Pause this plan before revising its definition."
                .to_owned(),
        );
    }
    let actor_known = !view.actor_id.trim().is_empty();
    if !((actor_known && view.plan.created_by == view.actor_id) || view.can_review) {
        return Some(
            "Only the plan requester or an eligible reviewer can revise this plan.".to_owned(),
        );
    }
    if !view.asset_version.is_some_and(|version| version >= 1) {
        return Some(
            "This plan has no current asset version to revise against. Refresh and try again."
                .to_owned(),
        );
    }
    None
}

pub fn create_plan_blocker(view: &WorkWorkspaceView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to create preventive plans in this workspace.".to_owned(),
        );
    }
    if view.assets.is_empty() {
        return Some("No available asset can take a preventive plan right now.".to_owned());
    }
    if view.people.is_empty() {
        return Some("No active people are available as plan owner.".to_owned());
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn plan_save_input_error(
    asset_id: &str,
    asset_version: i64,
    title: &str,
    priority: &str,
    owner_id: &str,
    interval_text: &str,
    first_due_text: &str,
    time_zone: &str,
    lead_text: &str,
    reason: &str,
) -> Option<&'static str> {
    if asset_id.trim().is_empty() || asset_version < 1 {
        Some("Choose an asset.")
    } else if !(3..=160).contains(&title.trim().chars().count()) {
        Some("Enter a title between 3 and 160 characters.")
    } else if !matches!(priority, "normal" | "high" | "critical") {
        Some("Choose a priority.")
    } else if owner_id.trim().is_empty() {
        Some("Choose an owner.")
    } else if !matches!(interval_text.trim().parse::<i64>(), Ok(value) if (1..=3650).contains(&value))
    {
        Some("Enter a repeat interval between 1 and 3650 days.")
    } else if work_datetime_ms(first_due_text).is_none() {
        Some("Enter a valid first due time.")
    } else if !(1..=80).contains(&time_zone.trim().chars().count()) {
        Some("Enter a plan time zone.")
    } else if !matches!(lead_text.trim().parse::<i64>(), Ok(value) if (0..=60).contains(&value)) {
        Some("Enter a planning window between 0 and 60 days.")
    } else {
        work_reason_error(reason)
    }
}

pub fn plan_key(action: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-plan-{action}-{nonce}"))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanIntent {
    Change(&'static str, PlanChangeRequest),
}

impl PlanIntent {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Change(action, _) => action,
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Change(_, request) => request.expected_version,
        }
    }
}

pub fn same_plan_intent(held: &PlanIntent, candidate: &PlanIntent) -> bool {
    match (held, candidate) {
        (PlanIntent::Change(a1, r1), PlanIntent::Change(a2, r2)) => {
            a1 == a2
                && r1.expected_version == r2.expected_version
                && r1.reason.trim() == r2.reason.trim()
        }
    }
}

pub fn same_create_plan(held: &CreatePlanRequest, candidate: &CreatePlanRequest) -> bool {
    held.asset_id.trim() == candidate.asset_id.trim()
        && held.asset_version == candidate.asset_version
        && held.title.trim() == candidate.title.trim()
        && held.priority == candidate.priority
        && held.owner_id.trim() == candidate.owner_id.trim()
        && held.interval_days == candidate.interval_days
        && held.first_due_at == candidate.first_due_at
        && held.time_zone.trim() == candidate.time_zone.trim()
        && held.lead_days == candidate.lead_days
        && held.reason.trim() == candidate.reason.trim()
}

pub fn same_revise_plan(held: &RevisePlanRequest, candidate: &RevisePlanRequest) -> bool {
    held.expected_version == candidate.expected_version
        && held.asset_id.trim() == candidate.asset_id.trim()
        && held.asset_version == candidate.asset_version
        && held.title.trim() == candidate.title.trim()
        && held.priority == candidate.priority
        && held.owner_id.trim() == candidate.owner_id.trim()
        && held.interval_days == candidate.interval_days
        && held.first_due_at == candidate.first_due_at
        && held.time_zone.trim() == candidate.time_zone.trim()
        && held.lead_days == candidate.lead_days
        && held.reason.trim() == candidate.reason.trim()
}

fn plan_detail_view(view: &PlanDetailView) -> Element {
    let plan = &view.plan;
    let asset_label = join_bits(&[&plan.asset_code, &plan.asset_name]);
    let owner_label = if plan.owner.trim().is_empty() {
        plan.owner_id.trim()
    } else {
        plan.owner.trim()
    };
    let next_due = scheduled_text(Some(plan.next_due_at));
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Title" } dd { "{plan.title}" } }
                div { class: "ast-field", dt { "Asset" } dd { "{asset_label}" } }
                div { class: "ast-field", dt { "Priority" } dd { "{plan.priority}" } }
                div { class: "ast-field", dt { "State" } dd { "{plan.state}" } }
                div { class: "ast-field", dt { "Owner" } dd { "{owner_label}" } }
                div { class: "ast-field", dt { "Repeat" } dd { "Every {plan.interval_days} days" } }
                div { class: "ast-field", dt { "Time zone" } dd { "{plan.time_zone}" } }
                div { class: "ast-field", dt { "Next due" } dd { "{plan.next_due_local} · {next_due}" } }
                div { class: "ast-field", dt { "Planning window" } dd { "{plan.lead_days} days" } }
                div { class: "ast-field", dt { "Version" } dd { "{plan.version}" } }
            }
            h3 { class: "ast-h3", "History" }
            if view.history.is_empty() {
                p { class: "ast-muted", "No history yet." }
            }
            div { class: "ast-rows",
                for event in view.history.clone() {
                    div { key: "plan-event-{event.version}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{event.action}" }
                            span { class: "ast-row-sub", "{event.reason}" }
                        }
                        span { class: "ast-row-amount", "v{event.version}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Generated work" }
            if view.occurrences.is_empty() {
                p { class: "ast-muted", "No work generated yet." }
            }
            div { class: "ast-rows",
                for occurrence in view.occurrences.clone() {
                    div { key: "plan-occurrence-{occurrence.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{occurrence.due_local} · {occurrence.status}" }
                            span { class: "ast-row-sub", "{scheduled_text(Some(occurrence.due_at))}" }
                        }
                        span { class: "ast-row-amount", "{occurrence.work_order_id}" }
                    }
                }
            }
        }
    }
}

#[component]
fn CreatePlanPanel(
    port: AssignPort,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    CreatePlan(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn CreatePlan(
    port: Arc<dyn AssetsPort>,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut asset = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut priority = use_signal(|| "normal".to_owned());
    let mut owner = use_signal(String::new);
    let mut interval = use_signal(|| "30".to_owned());
    let mut due = use_signal(String::new);
    let mut zone = use_signal(|| "Asia/Bangkok".to_owned());
    let mut lead = use_signal(|| "7".to_owned());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreatePlanRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_plan(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == format!("maintenance-plan-{}", held.idempotency_key)
                && done.version == 1
                && done.status == "draft" =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let asset_now = asset.read().clone();
    let title_now = title.read().clone();
    let priority_now = priority.read().clone();
    let owner_now = owner.read().clone();
    let interval_now = interval.read().clone();
    let due_now = due.read().clone();
    let zone_now = zone.read().clone();
    let lead_now = lead.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let asset_field = format!("{prefix}-plan-asset");
    let title_field = format!("{prefix}-plan-title");
    let priority_field = format!("{prefix}-plan-priority");
    let owner_field = format!("{prefix}-plan-owner");
    let interval_field = format!("{prefix}-plan-interval");
    let due_field = format!("{prefix}-plan-due");
    let zone_field = format!("{prefix}-plan-zone");
    let lead_field = format!("{prefix}-plan-lead");
    let reason_field = format!("{prefix}-plan-reason");
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        asset.set(String::new());
        title.set(String::new());
        priority.set("normal".to_owned());
        owner.set(String::new());
        interval.set("30".to_owned());
        due.set(String::new());
        zone.set("Asia/Bangkok".to_owned());
        lead.set("7".to_owned());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = create_plan_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Create preventive plan",
                h3 { class: "ast-h3", "Create preventive plan" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Create preventive plan",
            h3 { class: "ast-h3", "Create preventive plan" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Preventive plan created" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated plans." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload plans"
                    }
                }
            } else {
                p { class: "ast-muted", "The schedule keeps its local time in the plan time zone. A new plan starts as a draft; a different reviewer must activate it before work can be generated. Your permission is checked again when the plan is created." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh plans"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{asset_field}",
                    "Asset"
                    select {
                        id: "{asset_field}",
                        class: "ast-input",
                        value: "{asset_now}",
                        onchange: move |event| asset.set(event.value()),
                        option { value: "", "Choose an asset" }
                        for option in view.assets.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{work_asset_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{title_field}",
                    "Inspection or service"
                    input {
                        id: "{title_field}",
                        class: "ast-input",
                        value: "{title_now}",
                        oninput: move |event| title.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{priority_field}",
                    "Priority"
                    select {
                        id: "{priority_field}",
                        class: "ast-input",
                        value: "{priority_now}",
                        onchange: move |event| priority.set(event.value()),
                        option { value: "normal", "Normal" }
                        option { value: "high", "High" }
                        option { value: "critical", "Critical" }
                    }
                }
                label { class: "ast-form-label", r#for: "{owner_field}",
                    "Assigned owner"
                    select {
                        id: "{owner_field}",
                        class: "ast-input",
                        value: "{owner_now}",
                        onchange: move |event| owner.set(event.value()),
                        option { value: "", "Choose an owner" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{interval_field}",
                    "Repeat every days"
                    input {
                        id: "{interval_field}",
                        class: "ast-input",
                        r#type: "number",
                        value: "{interval_now}",
                        oninput: move |event| interval.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{due_field}",
                    "First due time"
                    input {
                        id: "{due_field}",
                        class: "ast-input",
                        r#type: "datetime-local",
                        value: "{due_now}",
                        oninput: move |event| due.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{zone_field}",
                    "Plan time zone"
                    input {
                        id: "{zone_field}",
                        class: "ast-input",
                        value: "{zone_now}",
                        oninput: move |event| zone.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{lead_field}",
                    "Planning window in days"
                    input {
                        id: "{lead_field}",
                        class: "ast-input",
                        r#type: "number",
                        value: "{lead_now}",
                        oninput: move |event| lead.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_field}",
                    "Reason"
                    textarea {
                        id: "{reason_field}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let asset_text = asset.read().clone();
                        let asset_version = view_for_submit
                            .assets
                            .iter()
                            .find(|option| option.id == asset_text.trim())
                            .map(|option| option.version)
                            .unwrap_or(0);
                        let title_text = title.read().clone();
                        let priority_text = priority.read().clone();
                        let owner_text = owner.read().clone();
                        let interval_text = interval.read().clone();
                        let due_text = due.read().clone();
                        let zone_text = zone.read().clone();
                        let lead_text = lead.read().clone();
                        let reason_text = reason.read().clone();
                        match plan_save_input_error(
                            &asset_text,
                            asset_version,
                            &title_text,
                            &priority_text,
                            &owner_text,
                            &interval_text,
                            &due_text,
                            &zone_text,
                            &lead_text,
                            &reason_text,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = plan_key("create").map(|key| CreatePlanRequest {
                                    asset_id: asset_text.trim().to_owned(),
                                    asset_version,
                                    title: title_text.trim().to_owned(),
                                    priority: priority_text.clone(),
                                    owner_id: owner_text.trim().to_owned(),
                                    interval_days: interval_text.trim().parse().unwrap_or(0),
                                    first_due_at: work_datetime_ms(&due_text).unwrap_or(0),
                                    time_zone: zone_text.trim().to_owned(),
                                    lead_days: lead_text.trim().parse().unwrap_or(0),
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: key,
                                });
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_create_plan(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted preventive plan first, or refresh the plans to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Creating…" } else { "Create plan" }
                }
            }
        }
    }
}

#[component]
fn RevisePlanPanel(
    port: AssignPort,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    RevisePlan(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn RevisePlan(
    port: Arc<dyn AssetsPort>,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let initial_title = view.plan.title.clone();
    let initial_priority = view.plan.priority.clone();
    let initial_owner = view.plan.owner_id.clone();
    let initial_interval = view.plan.interval_days.to_string();
    let initial_due = datetime_input_text(view.plan.next_due_at);
    let initial_zone = view.plan.time_zone.clone();
    let initial_lead = view.plan.lead_days.to_string();
    let first_title = initial_title.clone();
    let first_priority = initial_priority.clone();
    let first_owner = initial_owner.clone();
    let first_interval = initial_interval.clone();
    let first_due = initial_due.clone();
    let first_zone = initial_zone.clone();
    let first_lead = initial_lead.clone();
    let mut title = use_signal(move || first_title);
    let mut priority = use_signal(move || first_priority);
    let mut owner = use_signal(move || first_owner);
    let mut interval = use_signal(move || first_interval);
    let mut due = use_signal(move || first_due);
    let mut zone = use_signal(move || first_zone);
    let mut lead = use_signal(move || first_lead);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<RevisePlanRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.plan.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.revise_plan(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = revise_dirty(
            &title.read().clone(),
            &initial_title,
            &priority.read().clone(),
            &initial_priority,
            &owner.read().clone(),
            &initial_owner,
            &interval.read().clone(),
            &initial_interval,
            &due.read().clone(),
            &initial_due,
            &zone.read().clone(),
            &initial_zone,
            &lead.read().clone(),
            &initial_lead,
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.plan.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == view.plan.state =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let title_now = title.read().clone();
    let priority_now = priority.read().clone();
    let owner_now = owner.read().clone();
    let interval_now = interval.read().clone();
    let due_now = due.read().clone();
    let zone_now = zone.read().clone();
    let lead_now = lead.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let asset_label = join_bits(&[&view.plan.asset_code, &view.plan.asset_name]);
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = revise_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Revise preventive definition",
                h3 { class: "ast-h3", "Revise preventive definition" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Revise preventive definition",
            h3 { class: "ast-h3", "Revise preventive definition" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Preventive definition revised" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated plan." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Only a draft or paused plan can be revised, and only for the same asset. The schedule keeps its local time in the plan time zone. Your permission is checked again when the revision is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                p { class: "ast-muted", "Asset: {asset_label}" }
                label { class: "ast-form-label", r#for: "ast-plan-revise-title",
                    "Inspection or service"
                    input {
                        id: "ast-plan-revise-title",
                        class: "ast-input",
                        value: "{title_now}",
                        oninput: move |event| title.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-priority",
                    "Priority"
                    select {
                        id: "ast-plan-revise-priority",
                        class: "ast-input",
                        value: "{priority_now}",
                        onchange: move |event| priority.set(event.value()),
                        option { value: "normal", "Normal" }
                        option { value: "high", "High" }
                        option { value: "critical", "Critical" }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-owner",
                    "Assigned owner"
                    select {
                        id: "ast-plan-revise-owner",
                        class: "ast-input",
                        value: "{owner_now}",
                        onchange: move |event| owner.set(event.value()),
                        option { value: "", "Choose an owner" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-interval",
                    "Repeat every days"
                    input {
                        id: "ast-plan-revise-interval",
                        class: "ast-input",
                        r#type: "number",
                        value: "{interval_now}",
                        oninput: move |event| interval.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-due",
                    "Next first due time"
                    input {
                        id: "ast-plan-revise-due",
                        class: "ast-input",
                        r#type: "datetime-local",
                        value: "{due_now}",
                        oninput: move |event| due.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-zone",
                    "Plan time zone"
                    input {
                        id: "ast-plan-revise-zone",
                        class: "ast-input",
                        value: "{zone_now}",
                        oninput: move |event| zone.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-lead",
                    "Planning window in days"
                    input {
                        id: "ast-plan-revise-lead",
                        class: "ast-input",
                        r#type: "number",
                        value: "{lead_now}",
                        oninput: move |event| lead.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-reason",
                    "Reason"
                    textarea {
                        id: "ast-plan-revise-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let asset_version = view_for_submit.asset_version.unwrap_or(0);
                        let title_text = title.read().clone();
                        let priority_text = priority.read().clone();
                        let owner_text = owner.read().clone();
                        let interval_text = interval.read().clone();
                        let due_text = due.read().clone();
                        let zone_text = zone.read().clone();
                        let lead_text = lead.read().clone();
                        let reason_text = reason.read().clone();
                        match plan_save_input_error(
                            &view_for_submit.plan.asset_id,
                            asset_version,
                            &title_text,
                            &priority_text,
                            &owner_text,
                            &interval_text,
                            &due_text,
                            &zone_text,
                            &lead_text,
                            &reason_text,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = plan_key("revise").map(|key| RevisePlanRequest {
                                    expected_version: view_for_submit.plan.version,
                                    asset_id: view_for_submit.plan.asset_id.clone(),
                                    asset_version,
                                    title: title_text.trim().to_owned(),
                                    priority: priority_text.clone(),
                                    owner_id: owner_text.trim().to_owned(),
                                    interval_days: interval_text.trim().parse().unwrap_or(0),
                                    first_due_at: work_datetime_ms(&due_text).unwrap_or(0),
                                    time_zone: zone_text.trim().to_owned(),
                                    lead_days: lead_text.trim().parse().unwrap_or(0),
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: key,
                                });
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_revise_plan(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted revision first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Save definition" }
                }
            }
        }
    }
}

#[component]
fn PlanActionPanel(
    port: AssignPort,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    PlanActions(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn PlanActions(
    port: Arc<dyn AssetsPort>,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let allowed = plan_allowed_actions(&view);
    let first_action = allowed.first().copied().unwrap_or("").to_owned();
    let initial_action = first_action.clone();
    let mut action = use_signal(|| first_action);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PlanIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.plan.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(PlanIntent::Change("activate", request)) => {
                    p.activate_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("generate", request)) => {
                    p.generate_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("pause", request)) => {
                    p.pause_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("cancel", request)) => {
                    p.cancel_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change(_, _)) => {
                    Err(AssetsError::Invalid("Choose an action.".to_owned()))
                }
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = plan_action_dirty(
            &action.read().clone(),
            &initial_action,
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.plan.id
                && held.expected_version().checked_add(1) == Some(done.version)
                && done.status == plan_after_status(held.action()) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = plan_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Plan actions",
                h3 { class: "ast-h3", "Plan actions" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Plan actions",
            h3 { class: "ast-h3", "Plan actions" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Plan updated" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated preventive plan." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Activation requires a different reviewer than the editor. Generation requires the assigned owner or a reviewer and a due occurrence inside the planning window. Your permission is checked again when the action is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh plan"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-action",
                    "Action"
                    select {
                        id: "ast-plan-action",
                        class: "ast-input",
                        value: "{action_now}",
                        onchange: move |event| action.set(event.value()),
                        for name in allowed.clone() {
                            option { key: "{name}", value: "{name}", "{plan_action_label(name)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-action-reason",
                    "Review evidence"
                    textarea {
                        id: "ast-plan-action-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let chosen = action.read().clone();
                        let reason_text = reason.read().clone();
                        let chosen_static = match chosen.as_str() {
                            "activate" => "activate",
                            "generate" => "generate",
                            "pause" => "pause",
                            "cancel" => "cancel",
                            _ => "",
                        };
                        match work_reason_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = if chosen_static.is_empty() {
                                    None
                                } else {
                                    plan_key(chosen_static).map(|key| {
                                        PlanIntent::Change(
                                            chosen_static,
                                            PlanChangeRequest {
                                                expected_version: view_for_submit.plan.version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    })
                                };
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_plan_intent(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted plan action first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record action" }
                }
            }
        }
    }
}

#[component]
fn GeneratedWorkPanel(
    port: AssignPort,
    holding_slug: String,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    GeneratedWork(port.0, holding_slug, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn GeneratedWork(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    plan: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let occurrences = generated_occurrences(&plan);
    let mut picked = use_signal(|| None::<String>);
    let work = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut w = work;
        w.restart();
    }
    let retry_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
    });
    let refresh_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
        on_saved.call(());
    });
    let mut work_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_work = use_signal(|| None::<Option<String>>);
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = drawer_dirty(&work_panels.read().clone());
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let request_work = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&work_panels.read().clone()), target.clone())
        {
            pending_work.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_work = Callback::new(move |_: ()| {
        pending_work.set(None);
    });
    let discard_work = Callback::new(move |_: ()| {
        let target = pending_work.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_work.set(None);
        if discard_clears(&current, &target) {
            work_panels.write().clear();
        }
    });
    let pending_work_now = pending_work.read().clone();
    if occurrences.is_empty() {
        return rsx! {};
    }
    let rows: Vec<Row> = occurrences
        .iter()
        .map(|occurrence| occurrence_row(occurrence))
        .collect();
    let want_work = picked.read().clone();
    let got_work = work.read();
    let heading = record_heading(
        "Work",
        want_work.as_deref().unwrap_or_default(),
        selected_work_detail(&want_work, (*got_work).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-assign", aria_label: "Generated work record",
            h3 { class: "ast-h3", "Open generated work" }
            p { class: "ast-muted", "Open a work order generated by this plan to schedule, start, issue spare parts, or complete it." }
            div { class: "ast-rows",
                for row in rows.clone() {
                    button {
                        key: "generated-{row.id}",
                        class: if want_work.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                        aria_pressed: if want_work.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| request_work.call(Some(row.id.clone())),
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            if let Some(_work_id) = &want_work {
                div { class: "ast-detail-head",
                    h3 { class: "ast-h3", "{heading}" }
                    button {
                        class: "ast-btn ast-btn-ghost ast-clear",
                        onclick: move |_| request_work.call(None),
                        "Clear"
                    }
                }
                if let Some(target) = &pending_work_now {
                    div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                        p { class: "ast-muted",
                            if target.is_some() {
                                "You have unsaved changes in this generated work record. Leaving it will discard them."
                            } else {
                                "You have unsaved changes in this generated work record. Closing it will discard them."
                            }
                        }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn",
                                r#type: "button",
                                onclick: move |_| keep_work.call(()),
                                "Keep editing"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                r#type: "button",
                                onclick: move |_| discard_work.call(()),
                                "Discard changes"
                            }
                        }
                    }
                }
                match view((*got_work).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            fail_block(error, retry_work)
                        }
                    },
                    View::Ready(Some(detail)) if selected_work_detail(&want_work, (*got_work).as_ref()).is_some() => rsx! {
                        {work_detail_view(detail)}
                        WorkActionPanel {
                            key: "generated-work-actions-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_work,
                            on_dirty: Callback::new(move |value: bool| {
                                let mut panels = work_panels;
                                if panels.read().get("actions") != Some(&value) {
                                    panels.write().insert("actions".to_owned(), value);
                                }
                            }),
                        }
                        SpareJournalPanel {
                            key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            holding_slug: holding_slug.clone(),
                            work_id: detail.work.id.clone(),
                        }
                        DocPanel {
                            key: "work-docs-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            target_type: "maintenance_work".to_owned(),
                            target_id: detail.work.id.clone(),
                            version: detail.work.version,
                            editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                            title: "Maintenance files".to_owned(),
                            work: true,
                            on_dirty: Callback::new(move |value: bool| {
                                let mut panels = work_panels;
                                if panels.read().get("docs") != Some(&value) {
                                    panels.write().insert("docs".to_owned(), value);
                                }
                            }),
                        }
                    },
                    View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Ready(None) => not_found("Generated work not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PlanList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        PlanListBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
        }
    }
}

#[component]
fn PlanListBodyView(port: AssignPort, holding_slug: String) -> Element {
    PlanListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PlanListBody(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_plans().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut open = use_signal(|| None::<String>);
    let mut dirty_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_close = use_signal(|| None::<Option<String>>);
    let mut shown = use_signal(|| LIST_PAGE_SIZE);
    let mut term = use_signal(String::new);
    let mut state = use_signal(String::new);
    let mut priority = use_signal(String::new);
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_plan_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let create_port = port.clone();
    let workspace = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.get_work_workspace().await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    }
    let got = list.read();
    let shown_now = *shown.read();
    let term_now = term.read().clone();
    let state_now = state.read().clone();
    let priority_now = priority.read().clone();
    let (rows, total, filtered_total, list_error, states, priorities) =
        match view((*got).as_ref()) {
            View::Ready(page) => (
                plan_page_rows_filtered(page, &term_now, &state_now, &priority_now, shown_now),
                page.items.len(),
                matching_plans(page, &term_now, &state_now, &priority_now).len(),
                None,
                plan_states(page),
                plan_priorities(page),
            ),
            View::Fail(error) => (Vec::new(), 0, 0, Some(error.clone()), Vec::new(), Vec::new()),
            View::Wait => (Vec::new(), 0, 0, None, Vec::new(), Vec::new()),
        };
    let visible = shown_count(filtered_total, shown_now);
    let waiting = (*got).is_none();
    let ready = matches!(view((*got).as_ref()), View::Ready(_));
    let got_record = record.read();
    let picked_now = picked.read().clone();
    let detail_confirms = match (*got_record).as_ref() {
        Some(Ok(Some(detail))) => picked_now.as_ref() == Some(&detail.plan.id),
        _ => false,
    };
    let want = plan_pick_after_detail(
        &kept_drawer_pick(
            &picked_now,
            &rows,
            ready,
            drawer_dirty(&dirty_panels.read().clone()),
            detail_confirms,
        ),
        (*got_record).as_ref(),
    );
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = record.read();
        let settled = plan_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut current_open = open;
            if current_open.read().is_some() {
                current_open.set(None);
            }
            let mut panels = dirty_panels;
            panels.write().clear();
            let mut pending = pending_close;
            pending.set(None);
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let close_overlay = Callback::new(move |_: ()| {
        let target = plan_focus_after_close(&picked.read().clone(), &open.read().clone());
        if let Some(held) =
            guard_close(drawer_dirty(&dirty_panels.read().clone()), target.clone())
        {
            pending_close.set(Some(held));
        } else {
            open.set(None);
            if let Some(target) = target {
                focus_plan_row(&target);
            }
        }
    });
    let keep_editing = Callback::new(move |_: ()| {
        pending_close.set(None);
    });
    let discard_close = Callback::new(move |_: ()| {
        let target = pending_close.read().clone().flatten();
        let current = open.read().clone();
        pending_close.set(None);
        dirty_panels.write().clear();
        if matches!(&target, Some(id) if current.as_ref() != Some(id)) {
            picked.set(target.clone());
            open.set(target);
        } else {
            open.set(None);
            if let Some(target) = target {
                focus_plan_row(&target);
            }
        }
    });
    let pending_now = pending_close.read().clone();
    let overlay_id = plan_overlay_id(&want, &open.read().clone());
    let heading = record_heading(
        "Plan",
        overlay_id.as_deref().unwrap_or_default(),
        selected_plan_detail(&overlay_id, (*got_record).as_ref()).is_some(),
    );
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_create = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Preventive plans", &holding_slug)}
            section { class: "ast-card", aria_label: "Preventive plans",
                h2 { class: "ast-h2", "Preventive plans" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No preventive plans yet" }
                        p { class: "ast-muted", "Created plans will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 {
                    label { class: "ast-form-label", r#for: "ast-plan-search",
                        "Search plans"
                        input {
                            id: "ast-plan-search",
                            class: "ast-input",
                            value: "{term_now}",
                            oninput: move |event| {
                                term.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-plan-state",
                        "State"
                        select {
                            id: "ast-plan-state",
                            class: "ast-input",
                            value: "{state_now}",
                            onchange: move |event| {
                                state.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All states" }
                            for option in states.clone() {
                                option { key: "pst-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-plan-priority",
                        "Priority"
                        select {
                            id: "ast-plan-priority",
                            class: "ast-input",
                            value: "{priority_now}",
                            onchange: move |event| {
                                priority.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All priorities" }
                            for option in priorities.clone() {
                                option { key: "ppr-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && filtered_total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No preventive plans match these filters" }
                        p { class: "ast-muted", "Try another search or filter." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            id: plan_row_dom_id(&row.id),
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            aria_haspopup: "dialog",
                            onclick: move |_| {
                                let target = Some(row.id.clone());
                                if same_pick(&open.read().clone(), &target) {
                                    return;
                                }
                                if open.read().is_some() {
                                    if let Some(held) = guard_close(
                                        drawer_dirty(&dirty_panels.read().clone()),
                                        target.clone(),
                                    ) {
                                        pending_close.set(Some(held));
                                        return;
                                    }
                                }
                                picked.set(target.clone());
                                open.set(target);
                            },
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && has_next_page(filtered_total, shown_now) {
                    div { class: "ast-more",
                        button {
                            class: "ast-btn ast-btn-ghost",
                            onclick: move |_| {
                                let next = next_shown(filtered_total, *shown.read());
                                shown.set(next);
                            },
                            "Load next page"
                        }
                        p { class: "ast-muted", "Showing {visible} of {filtered_total}" }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Create preventive plan",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        CreatePlanPanel {
                            port: AssignPort(create_port.clone()),
                            view: workspace.clone(),
                            prefix: "plan-list",
                            on_saved: refresh_create,
                        }
                    },
                }
            }
            if *scope_denied.read() {
                {record_unavailable_block()}
            }
            if let Some(_id) = &overlay_id {
                button {
                    class: "ast-plan-scrim",
                    type: "button",
                    aria_label: "Close preventive plan record",
                    onclick: move |_| close_overlay.call(()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            close_overlay.call(());
                        }
                    },
                }
                section { class: "ast-plan-overlay ast-card", role: "dialog", aria_modal: "true", aria_label: "Preventive plan record",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            close_overlay.call(());
                        }
                    },
                    style { "{PLAN_OVERLAY_CSS}" }
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            type: "button",
                            autofocus: true,
                            onclick: move |_| close_overlay.call(()),
                            "Close"
                        }
                    }
                    if let Some(_target) = &pending_now {
                        div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                            p { class: "ast-muted",
                                "You have unsaved changes in this plan record. Closing it will discard them."
                            }
                            div { class: "ast-form-actions",
                                button {
                                    class: "ast-btn",
                                    r#type: "button",
                                    onclick: move |_| keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| discard_close.call(()),
                                    "Discard changes"
                                }
                            }
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                fail_block(error, retry_record)
                            }
                        },
                        View::Ready(Some(detail)) if selected_plan_detail(&overlay_id, (*got_record).as_ref()).is_some() => rsx! {
                            {plan_detail_view(detail)}
                            RevisePlanPanel {
                                key: "plan-revise-{detail.plan.id}-v{detail.plan.version}",
                                port: AssignPort(create_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("revise") != Some(&value) {
                                        panels.write().insert("revise".to_owned(), value);
                                    }
                                }),
                            }
                            PlanActionPanel {
                                key: "plan-actions-{detail.plan.id}-v{detail.plan.version}",
                                port: AssignPort(create_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("actions") != Some(&value) {
                                        panels.write().insert("actions".to_owned(), value);
                                    }
                                }),
                            }
                            GeneratedWorkPanel {
                                key: "generated-work-{detail.plan.id}-v{detail.plan.version}",
                                port: AssignPort(create_port.clone()),
                                holding_slug: holding_slug.clone(),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("generated") != Some(&value) {
                                        panels.write().insert("generated".to_owned(), value);
                                    }
                                }),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => not_found("Preventive plan not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PlanRecord(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        PlanRecordBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            id,
        }
    }
}

#[component]
fn PlanRecordBodyView(port: AssignPort, holding_slug: String, id: String) -> Element {
    PlanRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn PlanRecordBody(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = id.clone();
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_plan_detail(&want).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut r = record;
        r.restart();
    }
    let assign_port = port.clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let heading = record_heading(
        "Plan",
        &id,
        selected_plan_detail(&Some(id.clone()), (*got).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Preventive plan", &holding_slug)}
            section { class: "ast-card", aria_label: "Preventive plan record",
                h2 { class: "ast-h2", "{heading}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            fail_block(error, retry)
                        }
                    },
                    View::Ready(Some(detail)) if selected_plan_detail(&Some(id.clone()), (*got).as_ref()).is_some() => rsx! {
                        {plan_detail_view(detail)}
                        RevisePlanPanel {
                            key: "plan-revise-{detail.plan.id}-v{detail.plan.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        PlanActionPanel {
                            key: "plan-actions-{detail.plan.id}-v{detail.plan.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        GeneratedWorkPanel {
                            key: "generated-work-{detail.plan.id}-v{detail.plan.version}",
                            port: AssignPort(assign_port.clone()),
                            holding_slug: holding_slug.clone(),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                    },
                    View::Ready(Some(_)) => record_unavailable_block(),
                    View::Ready(None) => record_unavailable_block(),
                }
            }
        }
    }
}
