use dioxus::prelude::*;
use std::sync::Arc;
use serde_json::Value;
use crate::port::{DispatchRoster, IssueAllocation, Job, Reservation, ServiceError, ServicePort};
use crate::shared::{View, epoch_at, error_line, fail_block, job_reload, join_bits, milli_label, minor_label, retryable, view};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpareChoice {
    pub warehouse_id: String,
    pub product_id: String,
    pub label: String,
    pub unit: String,
    pub available_milli: i64,
}

pub fn spare_choices(stock: &[Value]) -> Vec<SpareChoice> {
    let mut out = Vec::new();
    for row in stock {
        let Some(warehouse_id) = row.get("warehouse_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(product_id) = row.get("product_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(sku) = row.get("sku").and_then(Value::as_str) else {
            continue;
        };
        let Some(product_name) = row.get("product_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(warehouse_name) = row.get("warehouse_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(unit) = row.get("unit").and_then(Value::as_str) else {
            continue;
        };
        let Some(available_milli) = row.get("available_milli").and_then(Value::as_i64) else {
            continue;
        };
        if warehouse_id.trim().is_empty()
            || product_id.trim().is_empty()
            || available_milli < 1
        {
            continue;
        }
        let label = join_bits(&[product_name, sku, warehouse_name]);
        out.push(SpareChoice {
            warehouse_id: warehouse_id.to_owned(),
            product_id: product_id.to_owned(),
            label,
            unit: unit.to_owned(),
            available_milli,
        });
    }
    out
}

pub fn quantity_milli_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 3
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole_value: i64 = whole.parse().ok()?;
    let mut scale = 100_i64;
    let mut fraction_value = 0_i64;
    for byte in fraction.bytes() {
        fraction_value += i64::from(byte - b'0') * scale;
        scale /= 10;
    }
    let milli = whole_value.checked_mul(1000)?.checked_add(fraction_value)?;
    if milli < 1 || milli > 9_007_199_254_740_991 {
        return None;
    }
    Some(milli)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReserveDraft {
    pub id: String,
    pub expected_version: i64,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub expires_at: i64,
    pub reason: String,
    pub key: String,
}

pub fn reserve_draft_ok(
    choice: Option<&SpareChoice>,
    quantity: &str,
    expires: &str,
    reason: &str,
) -> bool {
    let Some(choice) = choice else {
        return false;
    };
    let Some(milli) = quantity_milli_of(quantity) else {
        return false;
    };
    milli <= choice.available_milli
        && epoch_at(expires).is_some_and(|at| at >= 1)
        && (3..=3000).contains(&reason.trim().chars().count())
}

pub fn reserve_open(job: &Job, can_use_parts: bool) -> bool {
    can_use_parts && job.can_work && matches!(job.status.as_str(), "open" | "scheduled")
}

pub fn reserve_replay_held(
    held: Option<&ReserveDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueChoice {
    pub reservation_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub label: String,
    pub unit: String,
    pub tracking_mode: String,
    pub remaining_milli: i64,
}

pub fn issue_choices(parts: &[Value], stock: &[Value]) -> Vec<IssueChoice> {
    let mut out = Vec::new();
    for row in parts {
        let Some(reservation_id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(warehouse_id) = row.get("warehouse_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(product_id) = row.get("product_id").and_then(Value::as_str) else {
            continue;
        };
        let (Some(quantity), Some(consumed), Some(released)) = (
            row.get("quantity_milli").and_then(Value::as_i64),
            row.get("consumed_milli").and_then(Value::as_i64),
            row.get("released_milli").and_then(Value::as_i64),
        ) else {
            continue;
        };
        let remaining = quantity - consumed - released;
        if reservation_id.trim().is_empty() || remaining < 1 {
            continue;
        }
        let Some(stock_row) = stock.iter().find(|candidate| {
            candidate.get("warehouse_id").and_then(Value::as_str) == Some(warehouse_id)
                && candidate.get("product_id").and_then(Value::as_str) == Some(product_id)
        }) else {
            continue;
        };
        let (Some(sku), Some(product_name), Some(warehouse_name), Some(unit), Some(tracking)) = (
            stock_row.get("sku").and_then(Value::as_str),
            stock_row.get("product_name").and_then(Value::as_str),
            stock_row.get("warehouse_name").and_then(Value::as_str),
            stock_row.get("unit").and_then(Value::as_str),
            stock_row.get("tracking_mode").and_then(Value::as_str),
        ) else {
            continue;
        };
        if warehouse_id.trim().is_empty()
            || product_id.trim().is_empty()
            || tracking.trim().is_empty()
        {
            continue;
        }
        out.push(IssueChoice {
            reservation_id: reservation_id.to_owned(),
            warehouse_id: warehouse_id.to_owned(),
            product_id: product_id.to_owned(),
            label: join_bits(&[product_name, sku, warehouse_name]),
            unit: unit.to_owned(),
            tracking_mode: tracking.to_owned(),
            remaining_milli: remaining,
        });
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueLot {
    pub lot_id: String,
    pub label: String,
    pub quantity_milli: i64,
    pub version: i64,
}

pub fn issue_lots(lots: &[Value], warehouse_id: &str, product_id: &str) -> Vec<IssueLot> {
    let mut out = Vec::new();
    for row in lots {
        if row.get("warehouse_id").and_then(Value::as_str) != Some(warehouse_id)
            || row.get("product_id").and_then(Value::as_str) != Some(product_id)
        {
            continue;
        }
        let Some(lot_id) = row.get("lot_id").and_then(Value::as_str) else {
            continue;
        };
        let (Some(quantity), Some(version)) = (
            row.get("quantity_milli").and_then(Value::as_i64),
            row.get("version").and_then(Value::as_i64),
        ) else {
            continue;
        };
        if lot_id.trim().is_empty() || quantity < 1 || version < 1 {
            continue;
        }
        let label = row
            .get("serial_number")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                row.get("lot_code")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
            })
            .unwrap_or(lot_id)
            .to_owned();
        out.push(IssueLot {
            lot_id: lot_id.to_owned(),
            label,
            quantity_milli: quantity,
            version,
        });
    }
    out
}

pub fn issue_lot_quantities_of(text: &str) -> Option<Vec<(String, String)>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for pair in trimmed.split(',') {
        let (lot_id, quantity) = pair.split_once('=')?;
        let lot_id = lot_id.trim();
        let quantity = quantity.trim();
        if lot_id.is_empty() || quantity.is_empty() {
            return None;
        }
        out.push((lot_id.to_owned(), quantity.to_owned()));
    }
    Some(out)
}

pub fn issue_allocations(
    lots: &[IssueLot],
    quantities: &[(String, String)],
) -> Option<Vec<IssueAllocation>> {
    let mut out: Vec<IssueAllocation> = Vec::new();
    for (lot_id, quantity) in quantities {
        if out.iter().any(|held| held.lot_id == *lot_id) {
            return None;
        }
        let lot = lots.iter().find(|lot| lot.lot_id == *lot_id)?;
        let milli = quantity_milli_of(quantity)?;
        if milli > lot.quantity_milli {
            return None;
        }
        out.push(IssueAllocation {
            lot_id: lot.lot_id.clone(),
            quantity_milli: milli,
            balance_version: lot.version,
        });
    }
    Some(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueDraft {
    pub id: String,
    pub expected_version: i64,
    pub reservation_id: String,
    pub quantity_milli: i64,
    pub entry_date: String,
    pub allocations: Vec<IssueAllocation>,
    pub reason: String,
    pub key: String,
}

pub fn issue_open(job: &Job, can_use_parts: bool) -> bool {
    can_use_parts && job.can_work && job.status == "in_visit"
}

pub fn issue_draft_ok(
    choice: Option<&IssueChoice>,
    quantity: &str,
    entry_date: &str,
    lot_text: &str,
    lots: &[IssueLot],
    reason: &str,
) -> bool {
    let Some(choice) = choice else {
        return false;
    };
    let Some(milli) = quantity_milli_of(quantity) else {
        return false;
    };
    if milli > choice.remaining_milli
        || !crate::port::count_date_ok(entry_date.trim())
        || !(3..=3000).contains(&reason.trim().chars().count())
    {
        return false;
    }
    if choice.tracking_mode == "none" {
        return true;
    }
    if lots.is_empty() {
        return false;
    }
    let Some(pairs) = issue_lot_quantities_of(lot_text) else {
        return false;
    };
    let Some(allocations) = issue_allocations(lots, &pairs) else {
        return false;
    };
    allocations.iter().map(|lot| lot.quantity_milli).sum::<i64>() == milli
}

pub fn issue_replay_held(
    held: Option<&IssueDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

pub(crate) fn intent_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(nonce)
}

pub struct ReserveHandlers {
    pub spare: Callback<String>,
    pub quantity: Callback<String>,
    pub expires: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn reserve_view(
    job: &Job,
    can_use_parts: bool,
    choices: &[SpareChoice],
    spare_pick: &str,
    quantity: &str,
    expires: &str,
    reason: &str,
    roster: View<DispatchRoster>,
    saving: bool,
    locked: bool,
    saved: Option<&Reservation>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: ReserveHandlers,
) -> Element {
    let picked = spare_choice_of(choices, spare_pick).or_else(|| choices.first());
    let ready_ok = reserve_draft_ok(picked, quantity, expires, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Reserve spare parts",
            h2 { class: "svc-h2", "Reserve spare parts" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "Reservation {done.id} · {milli_label(done.quantity_milli)} reserved. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !can_use_parts {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot use spare parts, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "Spare parts have been reserved. Refresh to reload parts, history and billing." } }
                    } else if !matches!(job.status.as_str(), "open" | "scheduled") {
                        rsx! { p { class: "svc-muted", "Parts can be reserved while this job is open or scheduled." } }
                    } else if choices.is_empty() {
                        rsx! { p { class: "svc-muted", "No available spare stock. Receive the required parts before reserving them." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-spare", "Spare and warehouse" }
                                    select {
                                        id: "svc-spare",
                                        class: "svc-input",
                                        value: "{spare_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.spare.call(event.value()),
                                        option { value: "", "Choose spare" }
                                        for choice in choices.iter() {
                                            option {
                                                key: "{choice.warehouse_id}:{choice.product_id}",
                                                value: "{choice.warehouse_id}:{choice.product_id}",
                                                "{choice.label} · {milli_label(choice.available_milli)} {choice.unit}"
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-quantity", if let Some(choice) = picked { "Quantity {choice.unit}" } else { "Quantity" } }
                                    input {
                                        id: "svc-quantity",
                                        class: "svc-input",
                                        r#type: "text",
                                        inputmode: "decimal",
                                        placeholder: if let Some(choice) = picked { "Up to {milli_label(choice.available_milli)} {choice.unit}" } else { "Quantity" },
                                        value: "{quantity}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.quantity.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-expires", "Reservation expires (UTC)" }
                                    input {
                                        id: "svc-expires",
                                        class: "svc-input",
                                        r#type: "datetime-local",
                                        value: "{expires}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.expires.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-reserve-reason", "Reason" }
                                    input {
                                        id: "svc-reserve-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this part being reserved?",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || locked || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Reserve parts" }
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

#[allow(non_snake_case)]
pub fn IssuePanel(
    port: Arc<dyn ServicePort>,
    job: Job,
    can_use_parts: bool,
    choices: Vec<IssueChoice>,
    lot_rows: Vec<Value>,
    roster_wait: bool,
    roster_error: Option<ServiceError>,
    roster_can_write: bool,
    retry_roster: Callback<()>,
    refresh: Callback<()>,
) -> Element {
    let mut pick = use_signal(String::new);
    let mut quantity_text = use_signal(String::new);
    let mut entry_text = use_signal(String::new);
    let mut lots_text = use_signal(String::new);
    let mut reason_text = use_signal(String::new);
    let mut draft = use_signal(|| None::<IssueDraft>);
    let mut key_error = use_signal(|| None::<String>);
    let issue_port = port.clone();
    let issue = use_resource(move || {
        let p = issue_port.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .issue_part(
                        &want.id,
                        want.expected_version,
                        &want.reservation_id,
                        want.quantity_milli,
                        Some(&want.entry_date),
                        &want.allocations,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = issue.read();
    let saved = match view((*got).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && *issue.state().read() == UseResourceState::Pending;
    let held = draft.read().clone();
    let locked = issue_replay_held(held.as_ref(), &job.id, error.as_ref());
    let picked = choices
        .iter()
        .find(|choice| choice.reservation_id == pick.read().as_str())
        .or_else(|| choices.first());
    let pick_now = picked
        .map(|choice| choice.reservation_id.clone())
        .unwrap_or_default();
    let eligible_lots = picked
        .map(|choice| issue_lots(&lot_rows, &choice.warehouse_id, &choice.product_id))
        .unwrap_or_default();
    let quantity_now = quantity_text.read().clone();
    let entry_now = entry_text.read().clone();
    let lots_now = lots_text.read().clone();
    let reason_now = reason_text.read().clone();
    let ready_ok = issue_draft_ok(
        picked,
        &quantity_now,
        &entry_now,
        &lots_now,
        &eligible_lots,
        &reason_now,
    );
    let tracked = picked.is_some_and(|choice| choice.tracking_mode != "none");
    let job_for_submit = job.clone();
    let choices_for_submit = choices.clone();
    let lots_for_submit = lot_rows.clone();
    let error_for_submit = error.clone();
    let submit = Callback::new(move |_: ()| {
        let held_now = draft.read().clone();
        if held_now.is_some() && issue.pending() {
            return;
        }
        if !issue_open(&job_for_submit, can_use_parts)
            || issue_replay_held(held_now.as_ref(), &job_for_submit.id, error_for_submit.as_ref())
        {
            return;
        }
        let quantity = quantity_text.read().clone();
        let entry = entry_text.read().clone();
        let lots_value = lots_text.read().clone();
        let text = reason_text.read().clone();
        let choice = choices_for_submit
            .iter()
            .find(|candidate| candidate.reservation_id == pick.read().as_str())
            .or_else(|| choices_for_submit.first())
            .cloned();
        let picked_lots = choice
            .as_ref()
            .map(|candidate| {
                issue_lots(&lots_for_submit, &candidate.warehouse_id, &candidate.product_id)
            })
            .unwrap_or_default();
        if !issue_draft_ok(
            choice.as_ref(),
            &quantity,
            &entry,
            &lots_value,
            &picked_lots,
            &text,
        ) {
            return;
        }
        let Some(choice) = choice else {
            return;
        };
        let Some(milli) = quantity_milli_of(&quantity) else {
            return;
        };
        let allocations = if choice.tracking_mode == "none" {
            Vec::new()
        } else {
            let Some(pairs) = issue_lot_quantities_of(&lots_value) else {
                return;
            };
            let Some(allocations) = issue_allocations(&picked_lots, &pairs) else {
                return;
            };
            allocations
        };
        let Some(key) = intent_key() else {
            key_error.set(Some(
                "A secure submission key could not be created. Try again.".to_owned(),
            ));
            return;
        };
        key_error.set(None);
        draft.set(Some(IssueDraft {
            id: job_for_submit.id.clone(),
            expected_version: job_for_submit.version,
            reservation_id: choice.reservation_id.clone(),
            quantity_milli: milli,
            entry_date: entry.trim().to_owned(),
            allocations,
            reason: text.trim().to_owned(),
            key,
        }));
    });
    let retry_issue = Callback::new(move |_: ()| {
        let mut r = issue;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        draft.set(None);
        key_error.set(None);
        refresh.call(());
    });
    let dismiss = Callback::new(move |_: ()| {
        draft.set(None);
        key_error.set(None);
    });
    let key_error_now = key_error.read().clone();
    rsx! {
        section { class: "svc-card", aria_label: "Issue spare parts",
            h2 { class: "svc-h2", "Issue spare parts" }
            if let Some(done) = saved.as_ref() {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "Part issued · {milli_label(done.quantity_milli)} · consumption {done.consumption_id} · journal evidence {done.journal_id} · cost {minor_label(done.cost_minor)}. Refresh to reload parts, consumptions, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh_all.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error_now.as_deref() {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if roster_wait {
                p { class: "svc-muted", "Loading technicians…" }
            } else if let Some(roster_error) = roster_error.as_ref() {
                {fail_block(roster_error, retry_roster)}
            } else if !roster_can_write {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "You do not have write access in this workspace, so parts cannot be issued here. You can still view the job." }
                }
            } else if saved.is_some() {
                p { class: "svc-muted", "Spare parts have been issued. Refresh to reload parts, consumptions, history and billing." }
            } else if !can_use_parts {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "Your selected role cannot use spare parts, so parts cannot be issued here. You can still view the job." }
                }
            } else if !job.can_work {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "Your selected role cannot work on this job, so parts cannot be issued here. You can still view the job." }
                }
            } else if job.status != "in_visit" {
                p { class: "svc-muted", "Parts can be issued while this visit is in progress." }
            } else if choices.is_empty() {
                p { class: "svc-muted", "No reserved parts with stock remaining. Reserve the required parts before issuing them." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-issue-reservation", "Reserved spare and warehouse" }
                        select {
                            id: "svc-issue-reservation",
                            class: "svc-input",
                            value: "{pick_now}",
                            disabled: saving || locked,
                            onchange: move |event| pick.set(event.value()),
                            option { value: "", "Choose reserved spare" }
                            for choice in choices.iter() {
                                option {
                                    key: "{choice.reservation_id}",
                                    value: "{choice.reservation_id}",
                                    "{choice.label} · {milli_label(choice.remaining_milli)} {choice.unit} reserved"
                                }
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-issue-quantity", if let Some(choice) = picked { "Quantity {choice.unit}" } else { "Quantity" } }
                        input {
                            id: "svc-issue-quantity",
                            class: "svc-input",
                            r#type: "text",
                            inputmode: "decimal",
                            placeholder: if let Some(choice) = picked { "Up to {milli_label(choice.remaining_milli)} {choice.unit}" } else { "Quantity" },
                            value: "{quantity_now}",
                            disabled: saving || locked,
                            oninput: move |event| quantity_text.set(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-issue-entry", "Used on" }
                        input {
                            id: "svc-issue-entry",
                            class: "svc-input",
                            r#type: "date",
                            value: "{entry_now}",
                            disabled: saving || locked,
                            oninput: move |event| entry_text.set(event.value()),
                        }
                    }
                    if tracked {
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-issue-lots", "Source lots or serials" }
                            if eligible_lots.is_empty() {
                                p { class: "svc-muted", "No eligible lot or serial is available." }
                            } else {
                                for lot in eligible_lots.iter() {
                                    p { key: "{lot.lot_id}", class: "svc-muted", "{lot.label} ({lot.lot_id}) · up to {milli_label(lot.quantity_milli)}" }
                                }
                            }
                            input {
                                id: "svc-issue-lots",
                                class: "svc-input",
                                r#type: "text",
                                inputmode: "decimal",
                                placeholder: "lot1=1, lot2=0.5",
                                value: "{lots_now}",
                                disabled: saving || locked,
                                oninput: move |event| lots_text.set(event.value()),
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-issue-reason", "Usage and evidence" }
                        input {
                            id: "svc-issue-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this part being issued?",
                            value: "{reason_now}",
                            disabled: saving || locked,
                            oninput: move |event| reason_text.set(event.value()),
                        }
                    }
                    p { class: "svc-muted", "Finance reviews the spare cost before this work can close." }
                }
                if locked {
                    p { class: "svc-muted", role: "status", "The original request awaits confirmation. Retry the original request before submitting again." }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || locked || !ready_ok,
                        onclick: move |_| submit.call(()),
                        if saving { "Saving…" } else { "Issue parts" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            if let Some(error) = error.as_ref() {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh_all.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, retry_issue)}
                }
            }
        }
    }
}

pub(crate) fn spare_pick_of(choices: &[SpareChoice], held: &str) -> String {
    if choices
        .iter()
        .any(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id) == held)
    {
        return held.to_owned();
    }
    choices
        .first()
        .map(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id))
        .unwrap_or_default()
}

pub(crate) fn spare_choice_of<'a>(choices: &'a [SpareChoice], pick: &str) -> Option<&'a SpareChoice> {
    choices
        .iter()
        .find(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id) == pick)
}
