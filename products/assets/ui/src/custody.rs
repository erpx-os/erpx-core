use std::sync::Arc;

use dioxus::prelude::*;

use crate::AssetsPort;

use crate::port::decimal_minor_exact;

use crate::port::{Asset, AssetDetailView, AssetEvent, AssetPage, AssetWorkspaceView, AssetsError, ConditionRequest, CreateRequest, FinanceOption, LinkFinanceRequest, PlaceRequest, RetireOutcome, RetireRequest};

use crate::shared::{AssignPort, Custody, Row, assign_dirty, condition_dirty, create_blocker, create_branches, create_departments, create_finance_options, create_input_error, create_key, error_line, finance_candidate, finance_label, join_bits, link_dirty, named, named_detail, reason_dirty, retry_after_reject, scheduled_text};

pub fn custody_label(asset: &Asset) -> String {
    if named(asset) {
        format!("Custodian named · {}", asset.custodian.trim())
    } else {
        "No custodian named".to_owned()
    }
}

pub fn custody_counts(page: &AssetPage) -> (usize, usize) {
    let named_count = page.items.iter().filter(|asset| named(asset)).count();
    (named_count, page.items.len() - named_count)
}

pub fn custody_assets<'a>(page: &'a AssetPage, filter: Custody) -> Vec<&'a Asset> {
    page.items
        .iter()
        .filter(|asset| match filter {
            Custody::All => true,
            Custody::Named => named(asset),
            Custody::Unnamed => !named(asset),
        })
        .collect()
}

pub fn place_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to assign custody in this workspace.".to_owned());
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to assign against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.asset.condition == "unsafe" {
        return Some("Resolve the unsafe condition before placing this asset.".to_owned());
    }
    if !matches!(view.asset.state.as_str(), "registered" | "in_service") {
        return Some(format!(
            "Only available assets can be placed. This asset is {}.",
            view.asset.state
        ));
    }
    if view.asset.cost_minor > 0 && view.finance_asset_id.trim().is_empty() {
        return Some("Link a Finance asset before placing this cost-bearing asset.".to_owned());
    }
    if view.asset.cost_minor > 0 {
        let recognized = view.linked_finance.as_ref().is_some_and(|finance| {
            finance.id == view.finance_asset_id.trim()
                && finance
                    .activation_journal_id
                    .as_deref()
                    .is_some_and(|journal| !journal.trim().is_empty())
        });
        if !recognized {
            return Some(
                "The linked Finance asset is not recognized in service. Refresh the record and review the Finance link before placing this asset."
                    .to_owned(),
            );
        }
    }
    if view.people.is_empty() {
        return Some("No active people are available to assign as custodian.".to_owned());
    }
    None
}

pub fn place_input_error(
    placement: &str,
    custodian_id: &str,
    reason: &str,
) -> Option<&'static str> {
    if custodian_id.trim().is_empty() {
        Some("Choose a custodian.")
    } else if !(2..=200).contains(&placement.trim().chars().count()) {
        Some("Enter a placement between 2 and 200 characters.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn place_error_field(message: &str) -> Option<&'static str> {
    match message {
        "Choose a custodian." => Some("ast-custodian"),
        "Enter a placement between 2 and 200 characters." => Some("ast-placement"),
        "Enter a reason between 3 and 2000 characters." => Some("ast-reason"),
        _ => None,
    }
}

pub fn place_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-place-{nonce}"))
    } else {
        None
    }
}

pub fn place_intent_error(
    held: &PlaceRequest,
    placement: &str,
    custodian_id: &str,
    reason: &str,
    expected_version: i64,
) -> Option<&'static str> {
    if held.placement.trim() != placement.trim()
        || held.custodian_id.trim() != custodian_id.trim()
        || held.reason.trim() != reason.trim()
        || held.expected_version != expected_version
    {
        Some("Retry the submitted custody assignment first, or refresh the record to start again.")
    } else {
        None
    }
}

pub fn place_retry_blocked(pending: bool, error: Option<&AssetsError>) -> bool {
    pending || matches!(error, Some(error) if !retry_after_reject(error))
}

pub fn place_stale_blocker(
    view: &AssetDetailView,
    held: Option<&PlaceRequest>,
    done_version: Option<i64>,
) -> Option<String> {
    let held = held?;
    if let Some(done) = done_version {
        if view.version > done {
            return Some(format!(
                "This record changed since this custody assignment was recorded (version {done}). Reload the record to review the current detail."
            ));
        }
        return None;
    }
    if held.expected_version != view.version {
        return Some(format!(
            "This record changed since you prepared this custody assignment (version {}). Refresh the record to start again.",
            held.expected_version
        ));
    }
    None
}

pub fn pending_retirement_request<'a>(view: &'a AssetDetailView) -> Option<&'a AssetEvent> {
    if view.asset.state != "retirement_pending" {
        return None;
    }
    view.history
        .iter()
        .rev()
        .find(|event| event.action == "retire-request")
}

pub fn retirement_history_rows(view: &AssetDetailView) -> Vec<Row> {
    view.history
        .iter()
        .filter(|event| matches!(event.action.as_str(), "retire-request" | "retire-approve"))
        .map(|event| {
            let actor = event.actor_id.trim();
            let who = if actor.is_empty() {
                String::new()
            } else if event.action == "retire-approve" {
                format!("Approved by {actor}")
            } else {
                format!("Requested by {actor}")
            };
            let at = if event.created_at > 0 {
                scheduled_text(Some(event.created_at))
            } else {
                String::new()
            };
            Row {
                id: event.id.clone(),
                title: format!("Version {} · {}", event.version, event.action),
                sub: join_bits(&[&who, &event.reason]),
                amount: at,
            }
        })
        .collect()
}

pub fn retire_renewable(view: &AssetDetailView) -> bool {
    view.asset.state == "retirement_pending"
        && !view.actor_id.trim().is_empty()
        && view.retire_requester == view.actor_id
}

pub fn retire_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to request retirement in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if matches!(view.asset.state.as_str(), "registered" | "in_service") {
        return None;
    }
    if view.asset.state == "retirement_pending" {
        if retire_renewable(view) {
            return None;
        }
        return Some(
            "Only the original retirement requester can review and renew this pending request."
                .to_owned(),
        );
    }
    Some(format!(
        "Retirement cannot be requested for this asset. This asset is {}.",
        view.asset.state
    ))
}

pub fn approve_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to approve retirement in this workspace.".to_owned(),
        );
    }
    if !view.can_review {
        return Some(
            "You don't have permission to review retirements in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if view.asset.state != "retirement_pending" {
        return Some("Retirement is not awaiting review for this asset.".to_owned());
    }
    if view.actor_id.trim().is_empty() {
        return Some(
            "We could not confirm the current reviewer for this asset. Refresh the record and try again."
                .to_owned(),
        );
    }
    if !view.actor_id.trim().is_empty()
        && !view.retire_requester.trim().is_empty()
        && view.retire_requester == view.actor_id
    {
        return Some("A different reviewer must approve this retirement.".to_owned());
    }
    if view.asset.cost_minor > 0 {
        let linked_id = view.finance_asset_id.trim();
        let disposal_blocked = linked_id.is_empty()
            || view.linked_finance.as_ref().is_some_and(|finance| {
                finance.id != linked_id || !finance.has_posted_disposal
            });
        if disposal_blocked {
            return Some(
                "Finance must post the linked asset disposal before physical retirement can be approved."
                    .to_owned(),
            );
        }
    }
    None
}

pub fn retire_input_error(reason: &str) -> Option<&'static str> {
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn retire_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-retire-{nonce}"))
    } else {
        None
    }
}

pub fn retire_stale_blocker(
    view: &AssetDetailView,
    held: Option<&RetireRequest>,
    done_version: Option<i64>,
) -> Option<String> {
    let held = held?;
    if let Some(done) = done_version {
        if view.version > done {
            return Some(format!(
                "This record changed since this retirement change was recorded (version {done}). Reload the record to review the current detail."
            ));
        }
        return None;
    }
    if held.expected_version != view.version {
        return Some(format!(
            "This record changed since you prepared this retirement change (version {}). Refresh the record to start again.",
            held.expected_version
        ));
    }
    None
}

pub fn retirement_readback_confirmed(
    view: &AssetDetailView,
    done: &RetireOutcome,
    approve: bool,
) -> bool {
    let expected_status = if approve { "retired" } else { "retirement_pending" };
    let expected_action = if approve {
        "retire-approve"
    } else {
        "retire-request"
    };
    if view.asset.id != done.id
        || view.version != done.version
        || view.asset.state != expected_status
        || done.status != expected_status
        || view.retire_requester.trim().is_empty()
    {
        return false;
    }
    if approve
        && (!view.custodian_id.trim().is_empty() || !view.asset.placement.trim().is_empty())
    {
        return false;
    }
    let Some(event) = view
        .history
        .iter()
        .rev()
        .find(|event| event.version == done.version)
    else {
        return false;
    };
    event.action == expected_action
        && event.asset_id == done.id
        && event.lifecycle_status == expected_status
        && !event.actor_id.trim().is_empty()
        && !event.reason.trim().is_empty()
        && if approve {
            event.actor_id != view.retire_requester
        } else {
            event.actor_id == view.retire_requester
        }
}

pub const RETIRE_RELOAD_TEXT: &str = "This retirement change may already have been recorded. Reload the record to check the current detail before trying again.";

pub fn retire_reload_required(error: &AssetsError) -> bool {
    !retry_after_reject(error)
}

pub fn retire_submit_blocked(error: Option<&AssetsError>) -> bool {
    error.is_some_and(retire_reload_required)
}

pub async fn retire_submit(
    port: &dyn AssetsPort,
    id: &str,
    request: &RetireRequest,
    approve: bool,
) -> Result<RetireOutcome, AssetsError> {
    let done = if approve {
        port.approve_retirement(id, request).await?
    } else {
        port.request_retirement(id, request).await?
    };
    let readback = port.get_asset_detail(id).await?;
    match readback {
        Some(view) if retirement_readback_confirmed(&view, &done, approve) => Ok(done),
        _ => Err(AssetsError::Unavailable(
            "asset retirement readback mismatch".into(),
        )),
    }
}

pub fn condition_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to record condition in this workspace.".to_owned());
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if view.asset.state == "retired" {
        return Some("A retired asset cannot receive a current condition.".to_owned());
    }
    None
}

pub fn condition_input_error(condition: &str, reason: &str) -> Option<&'static str> {
    if !matches!(condition, "good" | "degraded" | "unsafe") {
        Some("Choose a condition.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn condition_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-condition-{nonce}"))
    } else {
        None
    }
}

pub fn link_candidates(view: &AssetDetailView) -> Vec<&FinanceOption> {
    view.finance_options
        .iter()
        .filter(|option| {
            option.currency == view.asset.currency
                && option.cost_minor == view.asset.cost_minor
                && option
                    .activation_journal_id
                    .as_deref()
                    .is_some_and(|journal| !journal.trim().is_empty())
                && (option.status == "in_service"
                    || (option.status == "retired" && view.asset.state == "retirement_pending"))
        })
        .collect()
}

pub fn link_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_link_finance {
        return Some(
            "You don't have permission to link a Finance asset in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if !view.finance_asset_id.trim().is_empty() {
        return Some("The recorded Finance asset cannot be replaced.".to_owned());
    }
    if link_candidates(view).is_empty() {
        return Some("No recognized Finance asset is available to link.".to_owned());
    }
    None
}

pub fn link_input_error(
    finance_asset_id: &str,
    finance_asset_version: i64,
    reason: &str,
) -> Option<&'static str> {
    if finance_asset_id.trim().is_empty() || finance_asset_version < 1 {
        Some("Choose a Finance asset.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn link_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-link-finance-{nonce}"))
    } else {
        None
    }
}

pub fn custody_row(asset: &Asset) -> Row {
    let label = custody_label(asset);
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.code, &asset.name]),
        sub: join_bits(&[&label, &asset.placement, &asset.state]),
        amount: String::new(),
    }
}

pub fn current_custody_event<'a>(view: &'a AssetDetailView) -> Option<&'a AssetEvent> {
    let custodian_id = view.custodian_id.trim();
    if custodian_id.is_empty() {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == "place"
            && event.custodian_id.as_deref().unwrap_or("").trim() == custodian_id
    })
}

pub fn custody_history_rows(view: &AssetDetailView) -> Vec<Row> {
    let current_version = current_custody_event(view).map(|event| event.version);
    view.history
        .iter()
        .filter(|event| event.action == "place")
        .map(|event| {
            let custodian_id = event.custodian_id.as_deref().unwrap_or("").trim();
            let who = if custodian_id.is_empty() {
                "No custodian named".to_owned()
            } else {
                view.people
                    .iter()
                    .find(|person| person.id == custodian_id)
                    .map(|person| person.name.trim())
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| custodian_id.to_owned())
            };
            let recorded_by = if event.actor_id.trim().is_empty() {
                String::new()
            } else {
                format!("Recorded by {}", event.actor_id.trim())
            };
            let at = if event.created_at > 0 {
                scheduled_text(Some(event.created_at))
            } else {
                String::new()
            };
            let amount = if Some(event.version) == current_version {
                join_bits(&["Current", &at])
            } else {
                at
            };
            Row {
                id: event.id.clone(),
                title: format!("Custodian · {who}"),
                sub: join_bits(&[
                    event.placement.as_deref().unwrap_or(""),
                    &recorded_by,
                    &event.reason,
                ]),
                amount,
            }
        })
        .collect()
}

pub(crate) fn custody_detail_view(view: &AssetDetailView) -> Element {
    let asset = &view.asset;
    let has = named_detail(view);
    let status = if has {
        "Custodian named"
    } else {
        "No custodian named"
    };
    let who = if !asset.custodian.trim().is_empty() {
        asset.custodian.trim()
    } else if has {
        "Custodian recorded — name unavailable"
    } else {
        "Not named on this record"
    };
    let finance = if view.finance_asset_id.trim().is_empty() {
        "Not linked"
    } else {
        view.finance_asset_id.trim()
    };
    let placed = if asset.placement.trim().is_empty() {
        "Not placed"
    } else {
        asset.placement.trim()
    };
    let assignment = current_custody_event(view);
    let assigned_by = assignment
        .map(|event| event.actor_id.trim())
        .filter(|actor| !actor.is_empty())
        .unwrap_or("Not recorded");
    let assigned_at = assignment
        .filter(|event| event.created_at > 0)
        .map(|event| scheduled_text(Some(event.created_at)))
        .unwrap_or_else(|| "Not recorded".to_owned());
    rsx! {
        div { class: "ast-custody", aria_label: "Custody and assignment",
            h3 { class: "ast-h3", "Custody and assignment" }
            span {
                class: if has { "ast-badge" } else { "ast-badge ast-badge-open" },
                "{status}"
            }
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Custodian" } dd { "{who}" } }
                div { class: "ast-field", dt { "Assigned by" } dd { "{assigned_by}" } }
                div { class: "ast-field", dt { "Assigned at" } dd { "{assigned_at}" } }
                div { class: "ast-field", dt { "Placement" } dd { "{placed}" } }
                div { class: "ast-field", dt { "State" } dd { "{asset.state}" } }
                div { class: "ast-field", dt { "Finance asset" } dd { "{finance}" } }
                div { class: "ast-field", dt { "Version" } dd { "{view.version}" } }
            }
        }
    }
}

#[component]
pub(crate) fn AssignCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    AssignCustody(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn AssignCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut placement = use_signal(String::new);
    let mut custodian = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PlaceRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.place_asset(&submit_id, &request).await.map(Some),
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
        let dirty = assign_dirty(
            &placement.read().clone(),
            &custodian.read().clone(),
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
            if done.id == view.asset.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == "in_service" =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && matches!(*submit.state().read(), UseResourceState::Pending);
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let placement_now = placement.read().clone();
    let custodian_now = custodian.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_error = submit_error.clone();
    let retry_same = Callback::new(move |_: ()| {
        if place_retry_blocked(submit.pending(), retry_error.as_ref()) {
            return;
        }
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
        placement.set(String::new());
        custodian.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let held_intent = intent.read().clone();
    let stale_blocker = if (*got_submit).is_some() {
        place_stale_blocker(
            &view,
            held_intent.as_ref(),
            receipt.as_ref().map(|done| done.version),
        )
    } else {
        None
    };
    if let Some(message) = &stale_blocker {
        let reload_receipt = receipt.is_some();
        return rsx! {
            div { class: "ast-assign", aria_label: "Assign custody",
                h3 { class: "ast-h3", "Assign custody" }
                p { class: "ast-muted", role: "status", "{message}" }
                if reload_receipt {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                } else {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Refresh record"
                    }
                }
            }
        };
    }
    if let Some(blocker) = place_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Assign custody",
                h3 { class: "ast-h3", "Assign custody" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    let bad_field = validation_now.as_deref().and_then(place_error_field);
    rsx! {
        div { class: "ast-assign", aria_label: "Assign custody",
            h3 { class: "ast-h3", "Assign custody" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Assignment recorded" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated custody detail." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Placing this asset records the custodian and placement. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    disabled: submitting,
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
                label { class: "ast-form-label", r#for: "ast-placement",
                    "Placement"
                    input {
                        id: "ast-placement",
                        class: "ast-input",
                        aria_invalid: if bad_field == Some("ast-placement") { "true" } else { "false" },
                        aria_describedby: if bad_field == Some("ast-placement") { "ast-place-error" } else { "" },
                        value: "{placement_now}",
                        oninput: move |event| placement.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-custodian",
                    "Custodian"
                    select {
                        id: "ast-custodian",
                        class: "ast-input",
                        aria_invalid: if bad_field == Some("ast-custodian") { "true" } else { "false" },
                        aria_describedby: if bad_field == Some("ast-custodian") { "ast-place-error" } else { "" },
                        value: "{custodian_now}",
                        onchange: move |event| custodian.set(event.value()),
                        option { value: "", "Choose a custodian" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-reason",
                    "Reason"
                    textarea {
                        id: "ast-reason",
                        class: "ast-input",
                        aria_invalid: if bad_field == Some("ast-reason") { "true" } else { "false" },
                        aria_describedby: if bad_field == Some("ast-reason") { "ast-place-error" } else { "" },
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { id: "ast-place-error", class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let placement_text = placement.read().clone();
                        let custodian_text = custodian.read().clone();
                        let reason_text = reason.read().clone();
                        match place_input_error(&placement_text, &custodian_text, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    match place_intent_error(
                                        &held,
                                        &placement_text,
                                        &custodian_text,
                                        &reason_text,
                                        view_for_submit.version,
                                    ) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()))
                                        }
                                        None => {
                                            validation.set(None);
                                            let mut s = submit;
                                            s.restart();
                                        }
                                    }
                                } else {
                                    match place_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            let request = PlaceRequest {
                                                expected_version: view_for_submit.version,
                                                placement: placement_text.trim().to_owned(),
                                                custodian_id: custodian_text.trim().to_owned(),
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            };
                                            intent.set(Some(request));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again."
                                                .to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record assignment" }
                }
            }
        }
    }
}

#[component]
pub(crate) fn RetireCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    approve: bool,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    RetireCustody(port.0, view, approve, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn RetireCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    approve: bool,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<RetireRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => retire_submit(&*p, &submit_id, &request, approve)
                    .await
                    .map(Some),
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
        let dirty = reason_dirty(&reason.read().clone(), intent.read().is_some());
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.asset.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status
                    == if approve {
                        "retired"
                    } else {
                        "retirement_pending"
                    } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let pending = view.asset.state == "retirement_pending";
    let title = if approve {
        "Approve retirement"
    } else if pending {
        "Review updated retirement request"
    } else {
        "Request retirement"
    };
    let intro = if approve {
        "Approving retirement retires this asset and clears its placement and custodian. For assets with cost, Finance disposal must already be posted. Your permission is checked again when it is recorded."
    } else if pending {
        "Review the current asset before renewing. Enter the current reason and evidence. A different authorized reviewer must approve the renewed request."
    } else {
        "Requesting retirement starts review of this asset. The custodian stays named until a reviewer approves. Your permission is checked again when it is recorded."
    };
    let view_for_submit = view.clone();
    let reason_id = if approve {
        "ast-approve-reason"
    } else {
        "ast-retire-reason"
    };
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
    let blocker = if approve {
        approve_blocker(&view)
    } else {
        retire_blocker(&view)
    };
    let pending_line = pending_retirement_request(&view).map(|event| {
        let who = event.actor_id.trim();
        let who = if who.is_empty() { "Not recorded" } else { who };
        let at = if event.created_at > 0 {
            scheduled_text(Some(event.created_at))
        } else {
            "Not recorded".to_owned()
        };
        let reason = event.reason.trim();
        let reason = if reason.is_empty() { "Not recorded" } else { reason };
        format!("Requested by {who} · {at}. {reason}")
    });
    let held_intent = intent.read().clone();
    let stale_blocker = if (*got_submit).is_some() {
        retire_stale_blocker(
            &view,
            held_intent.as_ref(),
            receipt.as_ref().map(|done| done.version),
        )
    } else {
        None
    };
    if retire_submit_blocked(submit_error.as_ref()) {
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                p { class: "ast-muted", role: "status", "{RETIRE_RELOAD_TEXT}" }
                button {
                    class: "ast-btn ast-btn-ghost",
                    type: "button",
                    onclick: move |_| reload_done.call(()),
                    "Reload record"
                }
            }
        };
    }
    if let Some(message) = &stale_blocker {
        let reload_receipt = receipt.is_some();
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                p { class: "ast-muted", role: "status", "{message}" }
                if reload_receipt {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                } else {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Refresh record"
                    }
                }
            }
        };
    }
    if let Some(blocker) = &blocker {
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "{title}",
            h3 { class: "ast-h3", "{title}" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", if approve { "Retirement approved" } else { "Retirement requested" } }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}) after the record was read back. Reload to review the current detail." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "{intro}" }
                if let Some(text) = &pending_line {
                    p { class: "ast-muted", role: "status", "{text}" }
                }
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
                label { class: "ast-form-label", r#for: "{reason_id}",
                    "Reason and evidence"
                    textarea {
                        id: "{reason_id}",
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
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        match retire_input_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted retirement change first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match retire_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(RetireRequest {
                                                expected_version: view_for_submit.version,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting {
                        "Recording…"
                    } else if approve {
                        "Approve retirement"
                    } else if pending {
                        "Send updated request"
                    } else {
                        "Send retirement request"
                    }
                }
            }
        }
    }
}

#[component]
pub(crate) fn ConditionCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    ConditionCustody(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn ConditionCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let initial = if matches!(
        view.asset.condition.as_str(),
        "good" | "degraded" | "unsafe"
    ) {
        view.asset.condition.clone()
    } else {
        "good".to_owned()
    };
    let initial_condition = initial.clone();
    let mut condition = use_signal(move || initial.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<ConditionRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.record_condition(&submit_id, &request).await.map(Some),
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
        let dirty = condition_dirty(
            &condition.read().clone(),
            &initial_condition,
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
            if done.id == view.asset.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == view.asset.state =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let condition_now = condition.read().clone();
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
    if let Some(blocker) = condition_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Record condition",
                h3 { class: "ast-h3", "Record condition" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Record condition",
            h3 { class: "ast-h3", "Record condition" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Condition recorded" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Recording condition updates this asset's condition without changing its custodian or placement. Marking an asset unsafe blocks custody assignment until its condition is resolved. Your permission is checked again when it is recorded." }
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
                label { class: "ast-form-label", r#for: "ast-condition",
                    "Condition"
                    select {
                        id: "ast-condition",
                        class: "ast-input",
                        value: "{condition_now}",
                        onchange: move |event| condition.set(event.value()),
                        option { value: "good", "Good" }
                        option { value: "degraded", "Degraded" }
                        option { value: "unsafe", "Unsafe" }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-condition-reason",
                    "Reason and evidence"
                    textarea {
                        id: "ast-condition-reason",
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
                        let condition_text = condition.read().clone();
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        match condition_input_error(&condition_text, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.condition != condition_text
                                        || held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted condition change first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match condition_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(ConditionRequest {
                                                expected_version: view_for_submit.version,
                                                condition: condition_text,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record condition" }
                }
            }
        }
    }
}

#[component]
pub(crate) fn LinkCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    LinkCustody(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn LinkCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut finance = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<LinkFinanceRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.link_finance(&submit_id, &request).await.map(Some),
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
        let dirty = link_dirty(
            &finance.read().clone(),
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
            if done.id == view.asset.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == view.asset.state =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let finance_now = finance.read().clone();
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
        finance.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = link_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Link Finance asset",
                h3 { class: "ast-h3", "Link Finance asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    let candidates = link_candidates(&view);
    rsx! {
        div { class: "ast-assign", aria_label: "Link Finance asset",
            h3 { class: "ast-h3", "Link Finance asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Finance asset linked" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Linking records a recognized Finance asset against this physical asset. The recorded Finance asset cannot be replaced. Your permission is checked again when it is recorded." }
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
                label { class: "ast-form-label", r#for: "ast-finance-asset",
                    "Finance asset"
                    select {
                        id: "ast-finance-asset",
                        class: "ast-input",
                        value: "{finance_now}",
                        onchange: move |event| finance.set(event.value()),
                        option { value: "", "Choose a Finance asset" }
                        for option in candidates.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{finance_label(option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-link-reason",
                    "Reason and evidence"
                    textarea {
                        id: "ast-link-reason",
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
                        let finance_text = finance.read().clone();
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        let candidate = finance_candidate(&view_for_submit, &finance_text);
                        let candidate_id = candidate
                            .map(|option| option.id.clone())
                            .unwrap_or_default();
                        let candidate_version =
                            candidate.map(|option| option.version).unwrap_or(0);
                        match link_input_error(&candidate_id, candidate_version, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.finance_asset_id != candidate_id
                                        || held.finance_asset_version != candidate_version
                                        || held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted Finance link first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match link_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(LinkFinanceRequest {
                                                expected_version: view_for_submit.version,
                                                finance_asset_id: candidate_id,
                                                finance_asset_version: candidate_version,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Link Finance asset" }
                }
            }
        }
    }
}

#[component]
pub(crate) fn RegisterCustodyPanel(
    port: AssignPort,
    view: AssetWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    RegisterCustody(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn RegisterCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut branch = use_signal(String::new);
    let mut department = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut category = use_signal(String::new);
    let mut currency = use_signal(|| "THB".to_owned());
    let mut cost = use_signal(|| "0.00".to_owned());
    let mut finance = use_signal(String::new);
    let mut acquired = use_signal(String::new);
    let mut warranty = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_asset(&request).await.map(Some),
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
            if done.id == format!("asset-{}", held.idempotency_key)
                && done.version == 1
                && done.status == "registered"
                && decimal_minor_exact(&held.cost)
                    .zip(decimal_minor_exact(&done.cost))
                    .is_some_and(|(want, got)| want == got)
                && done.currency.trim().eq_ignore_ascii_case(held.currency.trim())
                && !done.currency.trim().is_empty() =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let branches = create_branches(&view);
    let branch_now = branch.read().clone();
    let departments = create_departments(&view, &branch_now);
    let finance_options = create_finance_options(&view);
    let department_now = department.read().clone();
    let code_now = code.read().clone();
    let name_now = name.read().clone();
    let category_now = category.read().clone();
    let currency_now = currency.read().clone();
    let cost_now = cost.read().clone();
    let finance_now = finance.read().clone();
    let acquired_now = acquired.read().clone();
    let warranty_now = warranty.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let branch_id = format!("{prefix}-branch");
    let department_id = format!("{prefix}-department");
    let code_id = format!("{prefix}-code");
    let name_id = format!("{prefix}-name");
    let category_id = format!("{prefix}-category");
    let currency_id = format!("{prefix}-currency");
    let cost_id = format!("{prefix}-cost");
    let finance_id = format!("{prefix}-finance");
    let acquired_id = format!("{prefix}-acquired");
    let warranty_id = format!("{prefix}-warranty");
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
        branch.set(String::new());
        department.set(String::new());
        code.set(String::new());
        name.set(String::new());
        category.set(String::new());
        currency.set("THB".to_owned());
        cost.set("0.00".to_owned());
        finance.set(String::new());
        acquired.set(String::new());
        warranty.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = create_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Register asset",
                h3 { class: "ast-h3", "Register asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Register asset",
            h3 { class: "ast-h3", "Register asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Asset registered" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated register." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Registering creates the asset in the selected branch. A chosen Finance asset must already be recognized and in service with the same cost and currency. Your permission is checked again when it is recorded." }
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
                                "Refresh register"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{branch_id}",
                    "Branch"
                    select {
                        id: "{branch_id}",
                        class: "ast-input",
                        value: "{branch_now}",
                        onchange: move |event| {
                            branch.set(event.value());
                            department.set(String::new());
                        },
                        option { value: "", "Choose a branch" }
                        for node in branches.clone() {
                            option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{department_id}",
                    "Department"
                    select {
                        id: "{department_id}",
                        class: "ast-input",
                        value: "{department_now}",
                        onchange: move |event| department.set(event.value()),
                        option { value: "", "No department" }
                        for node in departments.clone() {
                            option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{code_id}",
                    "Asset code"
                    input {
                        id: "{code_id}",
                        class: "ast-input",
                        value: "{code_now}",
                        oninput: move |event| code.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{name_id}",
                    "Name"
                    input {
                        id: "{name_id}",
                        class: "ast-input",
                        value: "{name_now}",
                        oninput: move |event| name.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{category_id}",
                    "Category"
                    input {
                        id: "{category_id}",
                        class: "ast-input",
                        value: "{category_now}",
                        oninput: move |event| category.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{currency_id}",
                    "Currency"
                    input {
                        id: "{currency_id}",
                        class: "ast-input",
                        value: "{currency_now}",
                        oninput: move |event| currency.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{cost_id}",
                    "Acquisition cost"
                    input {
                        id: "{cost_id}",
                        class: "ast-input",
                        value: "{cost_now}",
                        oninput: move |event| cost.set(event.value()),
                    }
                }
                if view.can_link_finance {
                    label { class: "ast-form-label", r#for: "{finance_id}",
                        "Recognized Finance asset (optional)"
                        select {
                            id: "{finance_id}",
                            class: "ast-input",
                            value: "{finance_now}",
                            onchange: move |event| finance.set(event.value()),
                            option { value: "", "Link after registration" }
                            for option in finance_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{finance_label(option)}" }
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{acquired_id}",
                    "Acquired date"
                    input {
                        id: "{acquired_id}",
                        class: "ast-input",
                        type: "date",
                        value: "{acquired_now}",
                        oninput: move |event| acquired.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{warranty_id}",
                    "Warranty end (optional)"
                    input {
                        id: "{warranty_id}",
                        class: "ast-input",
                        type: "date",
                        value: "{warranty_now}",
                        oninput: move |event| warranty.set(event.value()),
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
                        let branch_text = branch.read().clone();
                        let department_text = department.read().clone().trim().to_owned();
                        let code_text = code.read().clone();
                        let name_text = name.read().clone();
                        let category_text = category.read().clone();
                        let currency_text = currency.read().clone();
                        let cost_text = cost.read().clone();
                        let finance_text = finance.read().clone();
                        let acquired_text = acquired.read().clone();
                        let warranty_text = warranty.read().clone();
                        let candidate = view_for_submit
                            .finance_options
                            .iter()
                            .find(|option| option.id == finance_text.trim());
                        let candidate_id = candidate
                            .map(|option| option.id.clone())
                            .unwrap_or_default();
                        let candidate_version =
                            candidate.map(|option| option.version).unwrap_or(0);
                        match create_input_error(
                            &branch_text,
                            &code_text,
                            &name_text,
                            &category_text,
                            &currency_text,
                            &cost_text,
                            &acquired_text,
                            &warranty_text,
                            &candidate_id,
                            candidate_version,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let next = CreateRequest {
                                    branch_id: branch_text.trim().to_owned(),
                                    department_id: (!department_text.is_empty())
                                        .then_some(department_text.clone()),
                                    code: code_text.trim().to_owned(),
                                    name: name_text.trim().to_owned(),
                                    category: category_text.trim().to_owned(),
                                    currency: currency_text.trim().to_owned(),
                                    cost: cost_text.trim().to_owned(),
                                    acquired_date: acquired_text.trim().to_owned(),
                                    warranty_end: (!warranty_text.trim().is_empty())
                                        .then_some(warranty_text.trim().to_owned()),
                                    finance_asset_id: (!candidate_id.is_empty())
                                        .then_some(candidate_id.clone()),
                                    finance_asset_version: (candidate_version >= 1)
                                        .then_some(candidate_version),
                                    idempotency_key: String::new(),
                                };
                                if let Some(held) = intent.read().clone() {
                                    let same = held.branch_id == next.branch_id
                                        && held.department_id == next.department_id
                                        && held.code == next.code
                                        && held.name == next.name
                                        && held.category == next.category
                                        && held.currency == next.currency
                                        && held.cost == next.cost
                                        && held.acquired_date == next.acquired_date
                                        && held.warranty_end == next.warranty_end
                                        && held.finance_asset_id == next.finance_asset_id
                                        && held.finance_asset_version
                                            == next.finance_asset_version;
                                    if same {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        validation.set(Some(
                                            "Retry the submitted registration first, or refresh the register to start again.".to_owned(),
                                        ));
                                    }
                                } else {
                                    match create_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(CreateRequest {
                                                idempotency_key: key,
                                                ..next
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the register and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Register asset" }
                }
            }
        }
    }
}
