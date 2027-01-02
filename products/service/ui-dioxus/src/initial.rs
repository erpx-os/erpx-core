use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{InitialCountAction, InitialCountAllocation, InitialCountFlow, InitialCountRecord, InitialCountReceipt, InitialCountWorkspace, ServiceError, ServicePort, StockMasterReceipt};
use crate::shared::{CSS, SvcPort, View, error_line, fail_block, head, job_reload, not_found, retryable, scope_key, selection_current, view};
use crate::issue::{intent_key};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialPrepareDraft {
    pub expected_version: i64,
    pub context_key: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub count_date: String,
    pub reason: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
    pub allocations: Vec<InitialCountAllocation>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialDecisionDraft {
    pub id: String,
    pub action: InitialCountAction,
    pub expected_version: i64,
    pub reason: Option<String>,
    pub attachment_set_ids: Vec<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialAssignDraft {
    pub id: String,
    pub step_key: String,
    pub user_id: String,
    pub expected_version: i64,
    pub record_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn initial_decision_replay_held(
    held: Option<&InitialDecisionDraft>,
    record_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == record_id) && error.is_some_and(retryable)
}

pub fn initial_assign_replay_held(
    held: Option<&InitialAssignDraft>,
    record_id: &str,
    step_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == record_id && draft.step_key == step_key)
        && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockWarehouseDraft {
    pub code: String,
    pub name: String,
    pub branch_id: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockProductDraft {
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub price: String,
    pub tax_bps: i64,
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockMasterFields {
    pub branch_id: String,
    pub warehouse_code: String,
    pub warehouse_name: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub price: String,
    pub tax_bps: String,
}

pub fn initial_unavailable_text(reason: Option<&str>) -> &'static str {
    match reason {
        Some("purchase-required") => {
            "Service, its parts add-on and included invoicing purchases are required."
        }
        Some("service-posting-required") => {
            "Service parts posting must be configured before an initial count."
        }
        Some("variance-account-required") => {
            "Variance needs a real active expense account 5400 in the same chart and currency."
        }
        Some("period-required") => {
            "An open current posting period is required for this count date."
        }
        Some("prior-stock-history") => {
            "This warehouse and item already have Stock history. Use the original workflow; an initial count cannot replace existing economics."
        }
        Some("schema-required") => {
            "Initial physical-count preparation is not ready. An authorized administrator must finish the reviewed setup first. Existing records are retained."
        }
        Some("selection-required") => {
            "Choose the actual warehouse, stock item and count date, then review those sources."
        }
        Some("selection-unavailable") => {
            "The reviewed warehouse, stock item and date are no longer available. Review the current sources again."
        }
        _ => "Use a current Stock assignment for the actual Company and branch scope.",
    }
}

pub fn initial_notice_text(workspace: &InitialCountWorkspace) -> Option<&'static str> {
    match workspace.unavailable_reason.as_deref() {
        Some(
            reason
            @ ("prior-stock-history"
                | "schema-required"
                | "selection-required"
                | "selection-unavailable"
                | "variance-account-required"
                | "period-required"),
        ) => Some(initial_unavailable_text(Some(reason))),
        _ => None,
    }
}

pub fn initial_selection_reviewed(
    workspace: &InitialCountWorkspace,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
) -> bool {
    let picked = |picked: &str, reviewed: &Option<String>| -> bool {
        let trimmed = picked.trim();
        !trimmed.is_empty() && reviewed.as_deref() == Some(trimmed)
    };
    picked(warehouse_id, &workspace.selection.warehouse_id)
        && picked(product_id, &workspace.selection.product_id)
        && picked(count_date, &workspace.selection.count_date)
}

pub fn initial_prepare_open(
    workspace: &InitialCountWorkspace,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
) -> bool {
    workspace.available
        && workspace.can_prepare
        && workspace.record.is_none()
        && workspace
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        && initial_selection_reviewed(workspace, warehouse_id, product_id, count_date)
}

fn decimal_milli(value: &str) -> Option<i64> {
    if !crate::port::count_decimal_ok(value, 3) {
        return None;
    }
    let trimmed = value.trim();
    let (whole, frac) = match trimmed.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (trimmed, ""),
    };
    let whole: i64 = whole.parse().ok()?;
    let mut milli = whole.checked_mul(1000)?;
    if !frac.is_empty() {
        let padded = format!("{frac:<03}");
        let part: i64 = padded.parse().ok()?;
        milli = milli.checked_add(part)?;
    }
    Some(milli)
}

pub fn initial_lot_total(allocations: &[InitialCountAllocation]) -> Option<String> {
    let mut total: i64 = 0;
    for allocation in allocations {
        total = total.checked_add(decimal_milli(&allocation.counted_quantity)?)?;
    }
    Some(format!("{}.{:03}", total / 1000, total % 1000))
}

pub fn initial_allocation_ok(
    allocation: &InitialCountAllocation,
    tracking_mode: &str,
) -> bool {
    if allocation.lot_id.is_some() || decimal_milli(&allocation.counted_quantity).is_none() {
        return false;
    }
    if allocation
        .unit_cost
        .as_deref()
        .is_some_and(|cost| !crate::port::count_decimal_ok(cost, 2))
    {
        return false;
    }
    for date in [
        &allocation.manufactured_date,
        &allocation.expiry_date,
    ] {
        if let Some(value) = date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            if !crate::port::count_date_ok(value) {
                return false;
            }
        }
    }
    match tracking_mode {
        "lot" => allocation
            .lot_code
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value.chars().count() <= 100)
            && allocation.unit_cost.is_some(),
        "serial" => allocation
            .serial_number
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value.chars().count() <= 160)
            && allocation.unit_cost.is_some(),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn initial_prepare_ok(
    workspace: &InitialCountWorkspace,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
    reason: &str,
    counted_quantity: &str,
    unit_cost: &str,
    allocations: &[InitialCountAllocation],
) -> bool {
    if !initial_prepare_open(workspace, warehouse_id, product_id, count_date)
        || !(5..=2000).contains(&reason.trim().chars().count())
    {
        return false;
    }
    let Some(product) = workspace
        .products
        .iter()
        .find(|row| row.id == product_id.trim())
    else {
        return false;
    };
    if workspace
        .warehouses
        .iter()
        .all(|row| row.id != warehouse_id.trim())
    {
        return false;
    }
    match product.tracking_mode.as_str() {
        "none" => {
            allocations.is_empty()
                && decimal_milli(counted_quantity).is_some()
                && crate::port::count_decimal_ok(unit_cost, 2)
        }
        "lot" | "serial" => {
            !allocations.is_empty()
                && allocations.len() <= 500
                && allocations
                    .iter()
                    .all(|row| initial_allocation_ok(row, &product.tracking_mode))
                && decimal_milli(counted_quantity)
                    == allocations.iter().try_fold(0i64, |sum, row| {
                        decimal_milli(&row.counted_quantity)
                            .and_then(|value| sum.checked_add(value))
                    })
        }
        _ => false,
    }
}

pub fn initial_actions(record: &InitialCountRecord) -> Vec<InitialCountAction> {
    InitialCountAction::ALL
        .into_iter()
        .filter(|action| action.allowed_on(record))
        .collect()
}

pub fn initial_attachment_ids(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in text.split(',').map(str::trim).filter(|value| !value.is_empty()) {
        if !out.iter().any(|seen| seen == value) {
            out.push(value.to_owned());
        }
    }
    out
}

pub fn initial_action_ok(
    record: &InitialCountRecord,
    action: InitialCountAction,
    reason: &str,
    attachment_set_ids: &[String],
) -> bool {
    if !action.allowed_on(record) {
        return false;
    }
    if action == InitialCountAction::Submit {
        reason.trim().is_empty()
            && attachment_set_ids.len() <= 10
            && attachment_set_ids
                .iter()
                .all(|id| !id.trim().is_empty() && id.trim().chars().count() <= 400)
            && !attachment_set_ids.iter().enumerate().any(|(index, id)| {
                attachment_set_ids[..index]
                    .iter()
                    .any(|seen| seen.trim() == id.trim())
            })
    } else {
        attachment_set_ids.is_empty()
            && (3..=2000).contains(&reason.trim().chars().count())
    }
}

pub fn initial_assign_open(flow: &InitialCountFlow) -> bool {
    flow.can_manage
}

pub fn initial_assign_ok(
    flow: &InitialCountFlow,
    step_key: &str,
    user_id: &str,
    reason: &str,
) -> bool {
    (3..=2000).contains(&reason.trim().chars().count())
        && flow.steps.iter().any(|step| {
            step.key == step_key.trim()
                && step.status != "recorded"
                && step
                    .candidates
                    .iter()
                    .any(|person| person.user_id == user_id.trim())
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialUpdateDraft {
    pub id: String,
    pub expected_version: i64,
    pub warehouse_id: String,
    pub product_id: String,
    pub count_date: String,
    pub reason: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
    pub allocations: Vec<InitialCountAllocation>,
    pub key: String,
}

pub fn initial_update_open(record: &InitialCountRecord) -> bool {
    matches!(record.status.as_str(), "draft" | "rejected") && record.can_submit
}

#[allow(clippy::too_many_arguments)]
pub fn initial_update_ok(
    record: &InitialCountRecord,
    count_date: &str,
    reason: &str,
    counted_quantity: &str,
    unit_cost: &str,
    allocations: &[InitialCountAllocation],
) -> bool {
    if !initial_update_open(record)
        || !crate::port::count_date_ok(count_date.trim())
        || !(5..=2000).contains(&reason.trim().chars().count())
    {
        return false;
    }
    match record.tracking_mode.as_str() {
        "none" => {
            allocations.is_empty()
                && decimal_milli(counted_quantity).is_some()
                && crate::port::count_decimal_ok(unit_cost, 2)
        }
        "lot" | "serial" => {
            !allocations.is_empty()
                && allocations.len() <= 500
                && allocations
                    .iter()
                    .all(|row| initial_allocation_ok(row, &record.tracking_mode))
                && decimal_milli(counted_quantity)
                    == allocations.iter().try_fold(0i64, |sum, row| {
                        decimal_milli(&row.counted_quantity)
                            .and_then(|value| sum.checked_add(value))
                    })
        }
        _ => false,
    }
}

pub fn initial_update_replay_held(
    held: Option<&InitialUpdateDraft>,
    record_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == record_id) && error.is_some_and(retryable)
}

pub fn stock_warehouse_open(workspace: &InitialCountWorkspace) -> bool {
    workspace.available
        && workspace.record.is_none()
        && workspace.can_create_warehouse
        && !workspace.branches.is_empty()
}

pub fn stock_product_open(workspace: &InitialCountWorkspace) -> bool {
    workspace.available && workspace.record.is_none() && workspace.can_create_product
}

pub fn stock_branch_preparation_needed(workspace: &InitialCountWorkspace) -> bool {
    workspace.available
        && workspace.can_create_warehouse
        && workspace.branches.is_empty()
}

pub fn stock_warehouse_draft_ok(
    workspace: &InitialCountWorkspace,
    branch_id: &str,
    code: &str,
    name: &str,
) -> bool {
    workspace
        .branches
        .iter()
        .any(|row| row.id == branch_id.trim())
        && (2..=40).contains(&code.trim().encode_utf16().count())
        && (2..=160).contains(&name.trim().encode_utf16().count())
}

pub fn stock_tax_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Some(0)
    } else {
        trimmed
            .parse::<i64>()
            .ok()
            .filter(|value| (0..=10_000).contains(value))
    }
}

pub fn stock_product_draft_ok(
    sku: &str,
    name: &str,
    unit: &str,
    tracking_mode: &str,
    price: &str,
    tax_bps: &str,
) -> bool {
    let unit_ok = unit.trim().is_empty()
        || (1..=30).contains(&unit.trim().encode_utf16().count());
    unit_ok
        && (2..=40).contains(&sku.trim().encode_utf16().count())
        && (2..=160).contains(&name.trim().encode_utf16().count())
        && matches!(tracking_mode.trim(), "none" | "lot" | "serial")
        && crate::port::count_decimal_ok(price, 2)
        && stock_tax_of(tax_bps).is_some()
}

pub fn initial_prepare_replay_held(
    held: Option<&InitialPrepareDraft>,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| {
        draft.warehouse_id == warehouse_id
            && draft.product_id == product_id
            && draft.count_date == count_date
    }) && error.is_some_and(retryable)
}

pub fn stock_warehouse_replay_held(
    held: Option<&StockWarehouseDraft>,
    branch_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.branch_id == branch_id) && error.is_some_and(retryable)
}

pub fn stock_product_replay_held(
    held: Option<&StockProductDraft>,
    sku: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.sku == sku.trim()) && error.is_some_and(retryable)
}

pub struct InitialCountHandlers {
    pub warehouse: Callback<String>,
    pub product: Callback<String>,
    pub date: Callback<String>,
    pub review: Callback<()>,
    pub reason: Callback<String>,
    pub quantity: Callback<String>,
    pub unit_cost: Callback<String>,
    pub lot_code: Callback<String>,
    pub serial: Callback<String>,
    pub lot_quantity: Callback<String>,
    pub lot_cost: Callback<String>,
    pub manufactured: Callback<String>,
    pub expiry: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_workspace: Callback<()>,
    pub dismiss: Callback<()>,
    pub stock_branch: Callback<String>,
    pub stock_warehouse_code: Callback<String>,
    pub stock_warehouse_name: Callback<String>,
    pub stock_submit_warehouse: Callback<()>,
    pub stock_sku: Callback<String>,
    pub stock_name: Callback<String>,
    pub stock_unit: Callback<String>,
    pub stock_tracking: Callback<String>,
    pub stock_price: Callback<String>,
    pub stock_tax: Callback<String>,
    pub stock_submit_product: Callback<()>,
    pub stock_retry: Callback<()>,
    pub stock_dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn stock_master_view(
    workspace: &InitialCountWorkspace,
    master_fields: &StockMasterFields,
    master_saving: bool,
    warehouse_locked: bool,
    product_locked: bool,
    master_saved: Option<&StockMasterReceipt>,
    master_error: Option<&ServiceError>,
    master_key_error: Option<&str>,
    stock_branch: Callback<String>,
    stock_warehouse_code: Callback<String>,
    stock_warehouse_name: Callback<String>,
    stock_submit_warehouse: Callback<()>,
    stock_sku: Callback<String>,
    stock_name: Callback<String>,
    stock_unit: Callback<String>,
    stock_tracking: Callback<String>,
    stock_price: Callback<String>,
    stock_tax: Callback<String>,
    stock_submit_product: Callback<()>,
    stock_retry: Callback<()>,
    stock_dismiss: Callback<()>,
    refresh: Callback<()>,
) -> Element {
    rsx! {
        div { class: "svc-notice",
            p { class: "svc-notice-title", "Warehouse or stock item missing?" }
            p { class: "svc-muted", "Create the actual warehouse or stock item with your current Stock assignment. After saving, refresh the count and choose it above." }
            if stock_branch_preparation_needed(workspace) {
                p { class: "svc-muted", "Prepare an actual Branch with original organization authority before creating a warehouse." }
            }
            if let Some(done) = master_saved {
                p { class: "svc-muted", role: "status", "Saved {done.id} · version {done.version}" }
            }
            if let Some(key_error) = master_key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if stock_warehouse_open(workspace) {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-branch", "Warehouse branch" }
                        select {
                            id: "svc-stock-branch",
                            class: "svc-input",
                            value: "{master_fields.branch_id}",
                            disabled: master_saving || warehouse_locked,
                            onchange: move |event| stock_branch.call(event.value()),
                            option { value: "", "Choose branch" }
                            for row in workspace.branches.clone() {
                                option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-wh-code", "Warehouse code" }
                        input {
                            id: "svc-stock-wh-code",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Warehouse code",
                            value: "{master_fields.warehouse_code}",
                            disabled: master_saving || warehouse_locked,
                            oninput: move |event| stock_warehouse_code.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-wh-name", "Warehouse name" }
                        input {
                            id: "svc-stock-wh-name",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Warehouse name",
                            value: "{master_fields.warehouse_name}",
                            disabled: master_saving || warehouse_locked,
                            oninput: move |event| stock_warehouse_name.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: master_saving || (!warehouse_locked && !stock_warehouse_draft_ok(workspace, &master_fields.branch_id, &master_fields.warehouse_code, &master_fields.warehouse_name)),
                        onclick: move |_| stock_submit_warehouse.call(()),
                        if master_saving { "Saving…" } else if warehouse_locked { "Try again" } else { "Create warehouse" }
                    }
                }
            }
            if stock_product_open(workspace) {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-sku", "Stock item code" }
                        input {
                            id: "svc-stock-sku",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Stock item code",
                            value: "{master_fields.sku}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_sku.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-name", "Stock item name" }
                        input {
                            id: "svc-stock-name",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Stock item name",
                            value: "{master_fields.name}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_name.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-unit", "Unit" }
                        input {
                            id: "svc-stock-unit",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "each",
                            value: "{master_fields.unit}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_unit.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-tracking", "Tracking" }
                        select {
                            id: "svc-stock-tracking",
                            class: "svc-input",
                            value: "{master_fields.tracking_mode}",
                            disabled: master_saving || product_locked,
                            onchange: move |event| stock_tracking.call(event.value()),
                            option { value: "", "Choose actual tracking" }
                            option { value: "none", "No tracking" }
                            option { value: "lot", "Lot tracked" }
                            option { value: "serial", "Serial tracked" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-price", "Price" }
                        input {
                            id: "svc-stock-price",
                            class: "svc-input",
                            r#type: "text",
                            inputmode: "decimal",
                            placeholder: "0.00",
                            value: "{master_fields.price}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_price.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-tax", "Tax (basis points)" }
                        input {
                            id: "svc-stock-tax",
                            class: "svc-input",
                            r#type: "text",
                            inputmode: "numeric",
                            placeholder: "0",
                            value: "{master_fields.tax_bps}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_tax.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: master_saving || (!product_locked && !stock_product_draft_ok(&master_fields.sku, &master_fields.name, &master_fields.unit, &master_fields.tracking_mode, &master_fields.price, &master_fields.tax_bps)),
                        onclick: move |_| stock_submit_product.call(()),
                        if master_saving { "Saving…" } else if product_locked { "Try again" } else { "Create stock item" }
                    }
                }
            }
            if master_saved.is_some() {
                div { class: "svc-actions",
                    button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                    button { class: "svc-btn svc-btn-ghost", onclick: move |_| stock_dismiss.call(()), "Dismiss" }
                }
            }
            if let Some(error) = master_error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                    }
                } else {
                    {fail_block(error, stock_retry)}
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn initial_count_view(
    workspace_view: View<InitialCountWorkspace>,
    warehouse: &str,
    product: &str,
    count_date: &str,
    reason: &str,
    quantity: &str,
    unit_cost: &str,
    lot_code: &str,
    serial: &str,
    lot_quantity: &str,
    lot_cost: &str,
    manufactured: &str,
    expiry: &str,
    saving: bool,
    locked: bool,
    saved: Option<&InitialCountReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    master_fields: &StockMasterFields,
    master_saving: bool,
    warehouse_locked: bool,
    product_locked: bool,
    master_saved: Option<&StockMasterReceipt>,
    master_error: Option<&ServiceError>,
    master_key_error: Option<&str>,
    h: InitialCountHandlers,
) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Service initial physical stock count",
            h2 { class: "svc-h2", "Service initial physical stock count" }
            p { class: "svc-muted", "Record actual counted quantities and verified costs. An independent Stock reviewer approves and posts current-period variance. This is not a Purchase receipt, opening balance or equity contribution." }
            p { class: "svc-muted", "If the actual warehouse or stock item does not exist yet, create it below, refresh the count, then review it above." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id} · version {done.version}" }
                    p { class: "svc-muted", "Refresh to reload the current count." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh initial count" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match workspace_view {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(workspace_error) => fail_block(workspace_error, h.retry_workspace),
                View::Ready(workspace) => {
                    if !workspace.available {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{initial_unavailable_text(workspace.unavailable_reason.as_deref())}" }
                            }
                        }
                    } else if let Some(record) = &workspace.record {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "{record.number} · {record.status}" }
                                p { class: "svc-muted", "{record.warehouse_name} · {record.sku} · {record.product_name}" }
                                p { class: "svc-muted", "{record.counted_quantity} {record.unit} · {record.count_date} · {record.reason}" }
                            }
                            if let Some(notice) = initial_notice_text(workspace) {
                                div { class: "svc-notice",
                                    p { class: "svc-muted", "{notice}" }
                                }
                            }
                        }
                    } else {
                        let reviewed = initial_selection_reviewed(workspace, warehouse, product, count_date);
                        let selected_product = workspace.products.iter().find(|row| row.id == product);
                        let tracking = selected_product.map(|row| row.tracking_mode.as_str()).unwrap_or("");
                        let allocations = if tracking == "lot" || tracking == "serial" {
                            vec![InitialCountAllocation {
                                lot_id: None,
                                lot_code: if tracking == "lot" { Some(lot_code.to_owned()) } else { None },
                                serial_number: if tracking == "serial" { Some(serial.to_owned()) } else { None },
                                manufactured_date: if manufactured.trim().is_empty() { None } else { Some(manufactured.to_owned()) },
                                expiry_date: if expiry.trim().is_empty() { None } else { Some(expiry.to_owned()) },
                                counted_quantity: lot_quantity.to_owned(),
                                unit_cost: if lot_cost.trim().is_empty() { None } else { Some(lot_cost.to_owned()) },
                            }]
                        } else {
                            Vec::new()
                        };
                        let counted_for_check = if tracking == "lot" || tracking == "serial" {
                            initial_lot_total(&allocations).unwrap_or_default()
                        } else {
                            quantity.to_owned()
                        };
                        let prepare_ok = initial_prepare_ok(workspace, warehouse, product, count_date, reason, &counted_for_check, unit_cost, &allocations);
                        let variance_text = if !reviewed {
                            "Review selected sources first"
                        } else if workspace.readiness.variance_account_available {
                            "Ready"
                        } else {
                            "Not ready"
                        };
                        let period_text = if !reviewed {
                            "Review selected sources first"
                        } else if workspace.readiness.posting_period_available {
                            "Ready"
                        } else {
                            "Not ready"
                        };
                        let posting_text = if workspace.readiness.posting_configured { "Configured" } else { "Not ready" };
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-count-warehouse", "Actual warehouse" }
                                    select {
                                        id: "svc-count-warehouse",
                                        class: "svc-input",
                                        value: "{warehouse}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.warehouse.call(event.value()),
                                        option { value: "", "Choose warehouse" }
                                        for row in workspace.warehouses.clone() {
                                            option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-count-product", "Stock item" }
                                    select {
                                        id: "svc-count-product",
                                        class: "svc-input",
                                        value: "{product}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.product.call(event.value()),
                                        option { value: "", "Choose stock item" }
                                        for row in workspace.products.clone() {
                                            option { key: "{row.id}", value: "{row.id}", "{row.sku} · {row.name}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-count-date", "Physical count date" }
                                    input {
                                        id: "svc-count-date",
                                        class: "svc-input",
                                        r#type: "date",
                                        value: "{count_date}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.date.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn svc-btn-ghost",
                                    disabled: saving || locked || warehouse.trim().is_empty() || product.trim().is_empty() || count_date.trim().is_empty(),
                                    onclick: move |_| h.review.call(()),
                                    "Review warehouse, item, accounts and current period"
                                }
                            }
                            p { class: "svc-muted", "Service parts posting: {posting_text} · Variance account 5400: {variance_text} · Open period: {period_text}" }
                            if stock_warehouse_open(workspace)
                                || stock_product_open(workspace)
                                || stock_branch_preparation_needed(workspace)
                            {
                                {stock_master_view(
                                    workspace,
                                    master_fields,
                                    master_saving,
                                    warehouse_locked,
                                    product_locked,
                                    master_saved,
                                    master_error,
                                    master_key_error,
                                    h.stock_branch,
                                    h.stock_warehouse_code,
                                    h.stock_warehouse_name,
                                    h.stock_submit_warehouse,
                                    h.stock_sku,
                                    h.stock_name,
                                    h.stock_unit,
                                    h.stock_tracking,
                                    h.stock_price,
                                    h.stock_tax,
                                    h.stock_submit_product,
                                    h.stock_retry,
                                    h.stock_dismiss,
                                    h.refresh,
                                )}
                            }
                            if let Some(notice) = initial_notice_text(workspace) {
                                div { class: "svc-notice",
                                    p { class: "svc-muted", "{notice}" }
                                }
                            }
                            if saved.is_some() {
                                p { class: "svc-muted", "This count has been prepared. Refresh to reload the current count." }
                            } else if initial_prepare_open(workspace, warehouse, product, count_date) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-count-reason", "Physical-count evidence and reason" }
                                        input {
                                            id: "svc-count-reason",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Physical-count evidence and reason",
                                            value: "{reason}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.reason.call(event.value()),
                                        }
                                    }
                                    if tracking == "serial" {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-serial", "Serial" }
                                            input {
                                                id: "svc-count-serial",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "Serial",
                                                value: "{serial}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.serial.call(event.value()),
                                            }
                                        }
                                    } else if tracking == "lot" {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-lot", "Actual lot code" }
                                            input {
                                                id: "svc-count-lot",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "Actual lot code",
                                                value: "{lot_code}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.lot_code.call(event.value()),
                                            }
                                        }
                                    }
                                    if tracking == "lot" || tracking == "serial" {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-lot-qty", "Physical quantity" }
                                            input {
                                                id: "svc-count-lot-qty",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "0",
                                                value: "{lot_quantity}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.lot_quantity.call(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-lot-cost", "Verified unit cost" }
                                            input {
                                                id: "svc-count-lot-cost",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "0",
                                                value: "{lot_cost}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.lot_cost.call(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-manufactured", "Manufactured date" }
                                            input {
                                                id: "svc-count-manufactured",
                                                class: "svc-input",
                                                r#type: "date",
                                                value: "{manufactured}",
                                                disabled: saving || locked,
                                                onchange: move |event| h.manufactured.call(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-expiry", "Expiry date" }
                                            input {
                                                id: "svc-count-expiry",
                                                class: "svc-input",
                                                r#type: "date",
                                                value: "{expiry}",
                                                disabled: saving || locked,
                                                onchange: move |event| h.expiry.call(event.value()),
                                            }
                                        }
                                    } else {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-qty", "Actual counted quantity" }
                                            input {
                                                id: "svc-count-qty",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "0",
                                                value: "{quantity}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.quantity.call(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-cost", "Verified unit cost" }
                                            input {
                                                id: "svc-count-cost",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "0",
                                                value: "{unit_cost}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.unit_cost.call(event.value()),
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked && !prepare_ok),
                                        onclick: move |_| h.submit.call(()),
                                        if saving { "Saving…" } else if locked { "Try again" } else { "Record counted quantity and verified cost" }
                                    }
                                    if saving {
                                        span { class: "svc-muted", role: "status", "Saving…" }
                                    }
                                }
                            } else {
                                p { class: "svc-muted", "Review the actual warehouse, stock item and count date before recording a count." }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh initial count" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InitialCountScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}initial-count", scope_key(&holding_slug, &port));
    rsx! {
        InitialCountBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
pub(crate) fn InitialCountBodyView(port: SvcPort, holding_slug: String) -> Element {
    initial_count_body(port.0, holding_slug)
}

fn initial_count_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let mut review = use_signal(|| None::<(String, String, String)>);
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move {
            loop {
                let picked = review.read().clone();
                let result = match picked.as_ref() {
                    Some((warehouse, product, date)) => {
                        p.get_initial_count(Some(warehouse), Some(product), Some(date))
                            .await
                    }
                    None => p.get_initial_count(None, None, None).await,
                };
                if selection_current(&picked, &*review.read()) {
                    return result;
                }
            }
        }
    });
    let mut warehouse_pick = use_signal(String::new);
    let mut product_pick = use_signal(String::new);
    let mut date_text = use_signal(String::new);
    let mut reason_text = use_signal(String::new);
    let mut quantity_text = use_signal(String::new);
    let mut unit_cost_text = use_signal(String::new);
    let mut lot_code_text = use_signal(String::new);
    let mut serial_text = use_signal(String::new);
    let mut lot_quantity_text = use_signal(String::new);
    let mut lot_cost_text = use_signal(String::new);
    let mut manufactured_text = use_signal(String::new);
    let mut expiry_text = use_signal(String::new);
    let mut prepare_draft = use_signal(|| None::<InitialPrepareDraft>);
    let mut prepare_key_error = use_signal(|| None::<String>);
    let mut stock_branch_pick = use_signal(String::new);
    let mut stock_wh_code_text = use_signal(String::new);
    let mut stock_wh_name_text = use_signal(String::new);
    let mut stock_sku_text = use_signal(String::new);
    let mut stock_name_text = use_signal(String::new);
    let mut stock_unit_text = use_signal(String::new);
    let mut stock_tracking_text = use_signal(String::new);
    let mut stock_price_text = use_signal(String::new);
    let mut stock_tax_text = use_signal(String::new);
    let mut stock_warehouse_want = use_signal(|| None::<StockWarehouseDraft>);
    let mut stock_product_want = use_signal(|| None::<StockProductDraft>);
    let mut stock_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            let current = prepare_draft.read().clone();
            match current {
                Some(want) => p
                    .create_initial_count(
                        want.expected_version,
                        &want.context_key,
                        &want.warehouse_id,
                        &want.product_id,
                        &want.count_date,
                        &want.reason,
                        &want.counted_quantity,
                        want.unit_cost.as_deref(),
                        &want.allocations,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_workspace = workspace.read();
    let workspace_view = view((*got_workspace).as_ref());
    let ready_workspace = match &workspace_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let third = port.clone();
    let warehouse_created = use_resource(move || {
        let p = third.clone();
        async move {
            let current = stock_warehouse_want.read().clone();
            match current {
                Some(want) => p
                    .create_stock_warehouse(
                        &want.code,
                        &want.name,
                        &want.branch_id,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let product_created = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = stock_product_want.read().clone();
            match current {
                Some(want) => p
                    .create_stock_product(
                        &want.sku,
                        &want.name,
                        &want.unit,
                        &want.tracking_mode,
                        &want.price,
                        want.tax_bps,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let warehouse_now = {
        let held = warehouse_pick.read().clone();
        match &workspace_view {
            View::Ready(current) if current.warehouses.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .selection
                .warehouse_id
                .clone()
                .filter(|value| current.warehouses.iter().any(|row| row.id == *value))
                .or_else(|| current.warehouses.first().map(|row| row.id.clone()))
                .unwrap_or_default(),
            _ => held,
        }
    };
    let product_now = {
        let held = product_pick.read().clone();
        match &workspace_view {
            View::Ready(current) if current.products.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .selection
                .product_id
                .clone()
                .filter(|value| current.products.iter().any(|row| row.id == *value))
                .or_else(|| current.products.first().map(|row| row.id.clone()))
                .unwrap_or_default(),
            _ => held,
        }
    };
    let date_now = {
        let held = date_text.read().clone();
        if !held.trim().is_empty() {
            held
        } else {
            match &workspace_view {
                View::Ready(current) => current.selection.count_date.clone().unwrap_or_default(),
                _ => held,
            }
        }
    };
    let stock_branch_now = {
        let held = stock_branch_pick.read().clone();
        match &workspace_view {
            View::Ready(current) if current.branches.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .branches
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let master_fields = StockMasterFields {
        branch_id: stock_branch_now.clone(),
        warehouse_code: stock_wh_code_text.read().clone(),
        warehouse_name: stock_wh_name_text.read().clone(),
        sku: stock_sku_text.read().clone(),
        name: stock_name_text.read().clone(),
        unit: stock_unit_text.read().clone(),
        tracking_mode: stock_tracking_text.read().clone(),
        price: stock_price_text.read().clone(),
        tax_bps: stock_tax_text.read().clone(),
    };
    let initial_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = prepare_draft.read().clone();
        initial_prepare_replay_held(
            held.as_ref(),
            warehouse_now.trim(),
            product_now.trim(),
            date_now.trim(),
            error.as_ref(),
        )
    };
    let stock_warehouse_replay_held_now = {
        let got = warehouse_created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = stock_warehouse_want.read().clone();
        stock_warehouse_replay_held(held.as_ref(), stock_branch_now.trim(), error.as_ref())
    };
    let stock_product_replay_held_now = {
        let got = product_created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = stock_product_want.read().clone();
        stock_product_replay_held(held.as_ref(), &stock_sku_text.read().clone(), error.as_ref())
    };
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_stock = Callback::new(move |_: ()| {
        let mut w = warehouse_created;
        w.restart();
        let mut p = product_created;
        p.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
        review.set(None);
        prepare_draft.set(None);
        prepare_key_error.set(None);
        warehouse_pick.set(String::new());
        product_pick.set(String::new());
        date_text.set(String::new());
        reason_text.set(String::new());
        quantity_text.set(String::new());
        unit_cost_text.set(String::new());
        lot_code_text.set(String::new());
        serial_text.set(String::new());
        lot_quantity_text.set(String::new());
        lot_cost_text.set(String::new());
        manufactured_text.set(String::new());
        expiry_text.set(String::new());
        stock_branch_pick.set(String::new());
        stock_wh_code_text.set(String::new());
        stock_wh_name_text.set(String::new());
        stock_sku_text.set(String::new());
        stock_name_text.set(String::new());
        stock_unit_text.set(String::new());
        stock_tracking_text.set(String::new());
        stock_price_text.set(String::new());
        stock_tax_text.set(String::new());
        stock_warehouse_want.set(None);
        stock_product_want.set(None);
        stock_key_error.set(None);
    });
    let handlers = InitialCountHandlers {
        warehouse: Callback::new(move |value: String| warehouse_pick.set(value)),
        product: Callback::new(move |value: String| product_pick.set(value)),
        date: Callback::new(move |value: String| date_text.set(value)),
        review: {
            let warehouse_now = warehouse_now.clone();
            let product_now = product_now.clone();
            let date_now = date_now.clone();
            Callback::new(move |_: ()| {
                if !warehouse_now.trim().is_empty()
                    && !product_now.trim().is_empty()
                    && !date_now.trim().is_empty()
                {
                    review.set(Some((
                        warehouse_now.trim().to_owned(),
                        product_now.trim().to_owned(),
                        date_now.trim().to_owned(),
                    )));
                }
            })
        },
        reason: Callback::new(move |value: String| reason_text.set(value)),
        quantity: Callback::new(move |value: String| quantity_text.set(value)),
        unit_cost: Callback::new(move |value: String| unit_cost_text.set(value)),
        lot_code: Callback::new(move |value: String| lot_code_text.set(value)),
        serial: Callback::new(move |value: String| serial_text.set(value)),
        lot_quantity: Callback::new(move |value: String| lot_quantity_text.set(value)),
        lot_cost: Callback::new(move |value: String| lot_cost_text.set(value)),
        manufactured: Callback::new(move |value: String| manufactured_text.set(value)),
        expiry: Callback::new(move |value: String| expiry_text.set(value)),
        submit: {
            let current_workspace = ready_workspace.clone();
            let warehouse_now = warehouse_now.clone();
            let product_now = product_now.clone();
            let date_now = date_now.clone();
            let replay_for_submit = initial_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if prepare_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    prepare_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let reason = reason_text.read().clone();
                let quantity_raw = quantity_text.read().clone();
                let unit_cost_raw = unit_cost_text.read().clone();
                let tracking = current
                    .products
                    .iter()
                    .find(|row| row.id == product_now.trim())
                    .map(|row| row.tracking_mode.clone())
                    .unwrap_or_default();
                let allocations = if tracking == "lot" || tracking == "serial" {
                    vec![InitialCountAllocation {
                        lot_id: None,
                        lot_code: if tracking == "lot" {
                            Some(lot_code_text.read().trim().to_owned())
                        } else {
                            None
                        },
                        serial_number: if tracking == "serial" {
                            Some(serial_text.read().trim().to_owned())
                        } else {
                            None
                        },
                        manufactured_date: {
                            let value = manufactured_text.read().trim().to_owned();
                            if value.is_empty() { None } else { Some(value) }
                        },
                        expiry_date: {
                            let value = expiry_text.read().trim().to_owned();
                            if value.is_empty() { None } else { Some(value) }
                        },
                        counted_quantity: lot_quantity_text.read().trim().to_owned(),
                        unit_cost: {
                            let value = lot_cost_text.read().trim().to_owned();
                            if value.is_empty() { None } else { Some(value) }
                        },
                    }]
                } else {
                    Vec::new()
                };
                let counted = if tracking == "lot" || tracking == "serial" {
                    initial_lot_total(&allocations).unwrap_or_default()
                } else {
                    quantity_raw.trim().to_owned()
                };
                if !initial_prepare_ok(
                    &current, &warehouse_now, &product_now, &date_now, &reason, &counted,
                    &unit_cost_raw, &allocations,
                ) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    prepare_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                prepare_key_error.set(None);
                prepare_draft.set(Some(InitialPrepareDraft {
                    expected_version: 0,
                    context_key,
                    warehouse_id: warehouse_now.trim().to_owned(),
                    product_id: product_now.trim().to_owned(),
                    count_date: date_now.trim().to_owned(),
                    reason: reason.trim().to_owned(),
                    counted_quantity: counted,
                    unit_cost: if tracking == "none" {
                        Some(unit_cost_raw.trim().to_owned())
                    } else {
                        None
                    },
                    allocations,
                    key,
                }));
            })
        },
        refresh,
        retry: retry_created,
        retry_workspace,
        dismiss: Callback::new(move |_: ()| {
            prepare_draft.set(None);
            prepare_key_error.set(None);
        }),
        stock_branch: Callback::new(move |value: String| stock_branch_pick.set(value)),
        stock_warehouse_code: Callback::new(move |value: String| stock_wh_code_text.set(value)),
        stock_warehouse_name: Callback::new(move |value: String| stock_wh_name_text.set(value)),
        stock_submit_warehouse: {
            let current_workspace = ready_workspace.clone();
            let branch_now = stock_branch_now.clone();
            let replay_for_submit = stock_warehouse_replay_held_now;
            let created_for_submit = warehouse_created;
            Callback::new(move |_: ()| {
                if stock_warehouse_want.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    stock_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let code = stock_wh_code_text.read().clone();
                let name = stock_wh_name_text.read().clone();
                if !stock_warehouse_open(&current)
                    || !stock_warehouse_draft_ok(&current, &branch_now, &code, &name)
                {
                    return;
                }
                let Some(key) = intent_key() else {
                    stock_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                stock_key_error.set(None);
                stock_warehouse_want.set(Some(StockWarehouseDraft {
                    code: code.trim().to_owned(),
                    name: name.trim().to_owned(),
                    branch_id: branch_now.trim().to_owned(),
                    key,
                }));
            })
        },
        stock_sku: Callback::new(move |value: String| stock_sku_text.set(value)),
        stock_name: Callback::new(move |value: String| stock_name_text.set(value)),
        stock_unit: Callback::new(move |value: String| stock_unit_text.set(value)),
        stock_tracking: Callback::new(move |value: String| stock_tracking_text.set(value)),
        stock_price: Callback::new(move |value: String| stock_price_text.set(value)),
        stock_tax: Callback::new(move |value: String| stock_tax_text.set(value)),
        stock_submit_product: {
            let current_workspace = ready_workspace.clone();
            let replay_for_submit = stock_product_replay_held_now;
            let created_for_submit = product_created;
            Callback::new(move |_: ()| {
                if stock_product_want.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    stock_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let sku = stock_sku_text.read().clone();
                let name = stock_name_text.read().clone();
                let unit = stock_unit_text.read().clone();
                let tracking_mode = stock_tracking_text.read().clone();
                let price = stock_price_text.read().clone();
                let tax_text = stock_tax_text.read().clone();
                if !stock_product_open(&current)
                    || !stock_product_draft_ok(
                        &sku,
                        &name,
                        &unit,
                        &tracking_mode,
                        &price,
                        &tax_text,
                    )
                {
                    return;
                }
                let Some(tax_bps) = stock_tax_of(&tax_text) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    stock_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                stock_key_error.set(None);
                stock_product_want.set(Some(StockProductDraft {
                    sku: sku.trim().to_owned(),
                    name: name.trim().to_owned(),
                    unit: unit.trim().to_owned(),
                    tracking_mode: tracking_mode.trim().to_owned(),
                    price: price.trim().to_owned(),
                    tax_bps,
                    key,
                }));
            })
        },
        stock_retry: retry_stock,
        stock_dismiss: Callback::new(move |_: ()| {
            stock_warehouse_want.set(None);
            stock_product_want.set(None);
            stock_key_error.set(None);
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving, saved, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (prepare_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (prepare_draft.read().is_some() && created_pending, None, None),
    };
    let got_warehouse = warehouse_created.read();
    let warehouse_pending = *warehouse_created.state().read() == UseResourceState::Pending;
    let (warehouse_saving, warehouse_saved, warehouse_error) = match (*got_warehouse).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (
            stock_warehouse_want.read().is_some() && warehouse_pending,
            None,
            None,
        ),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (stock_warehouse_want.read().is_some() && warehouse_pending, None, None),
    };
    let got_product = product_created.read();
    let product_pending = *product_created.state().read() == UseResourceState::Pending;
    let (product_saving, product_saved, product_error) = match (*got_product).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (stock_product_want.read().is_some() && product_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (stock_product_want.read().is_some() && product_pending, None, None),
    };
    let master_saving = warehouse_saving || product_saving;
    let master_saved = warehouse_saved.or(product_saved);
    let master_error = warehouse_error.or(product_error);
    let _ = holding_slug;
    rsx! {
        {initial_count_view(
            workspace_view,
            &warehouse_now,
            &product_now,
            &date_now,
            &reason_text.read().clone(),
            &quantity_text.read().clone(),
            &unit_cost_text.read().clone(),
            &lot_code_text.read().clone(),
            &serial_text.read().clone(),
            &lot_quantity_text.read().clone(),
            &lot_cost_text.read().clone(),
            &manufactured_text.read().clone(),
            &expiry_text.read().clone(),
            saving,
            initial_replay_held_now,
            saved.as_ref(),
            create_error.as_ref(),
            prepare_key_error.read().as_deref(),
            &master_fields,
            master_saving,
            stock_warehouse_replay_held_now,
            stock_product_replay_held_now,
            master_saved.as_ref(),
            master_error.as_ref(),
            stock_key_error.read().as_deref(),
            handlers,
        )}
    }
}

fn initial_record_block(
    record: &InitialCountRecord,
    currency: Option<&str>,
) -> Element {
    let currency = currency.unwrap_or_default();
    rsx! {
        div {
            h2 { class: "svc-h2", "{record.number} · {record.status}" }
            dl { class: "svc-fields",
                div { class: "svc-field",
                    dt { "Warehouse and item" }
                    dd { "{record.warehouse_name} · {record.sku} · {record.product_name}" }
                }
                div { class: "svc-field",
                    dt { "Physical quantity / value" }
                    dd { "{record.counted_quantity} {record.unit} · {currency} {record.counted_value}" }
                }
                div { class: "svc-field",
                    dt { "Count date and evidence" }
                    dd { "{record.count_date} · {record.reason}" }
                }
            }
            p { class: "svc-muted", "Current-period variance only: debit Inventory and credit variance expense 5400. Review the verified physical costs before posting." }
            for lot in record.lots.clone() {
                p { key: "{lot.lot_code.as_deref().unwrap_or_default()}{lot.serial_number.as_deref().unwrap_or_default()}", class: "svc-muted", "{lot.lot_code.as_deref().unwrap_or(lot.serial_number.as_deref().unwrap_or(\"—\"))} · {lot.counted_quantity} · {lot.unit_cost.as_deref().unwrap_or_default()}" }
            }
            if let Some(journal) = &record.journal_id {
                p { class: "svc-muted", "Posted journal evidence: {journal}" }
            }
            for decision in record.decisions.clone() {
                p { key: "{decision.action}{decision.actor_name}{decision.created_at}", class: "svc-muted", "{decision.action} · {decision.actor_name} · {decision.reason.as_deref().unwrap_or_default()}" }
            }
        }
    }
}

fn initial_flow_block(flow: &InitialCountFlow) -> Element {
    rsx! {
        div {
            h3 { class: "svc-h3", "Original workflow responsibility" }
            for step in flow.steps.clone() {
                p { key: "{step.key}", class: "svc-muted", "{step.action} · {step.primary.as_ref().map(|p| p.name.as_str()).unwrap_or(\"Unassigned\")} · {step.blocker.as_deref().unwrap_or_default()}" }
            }
            for entry in flow.history.clone() {
                p { key: "{entry.action}{entry.actor_name}{entry.at}", class: "svc-muted", "{entry.action} · {entry.actor_name} · {entry.reason}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InitialCountRecordScreen(
    port: Arc<dyn ServicePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}initial-count-record\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        InitialCountRecordBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn InitialCountRecordBodyView(port: SvcPort, holding_slug: String, id: String) -> Element {
    initial_count_record_body(port.0, holding_slug, id)
}

fn initial_count_record_body(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record_ws = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_initial_count_record(&want).await }
    });
    let second = port.clone();
    let want_flow = id.clone();
    let flow = use_resource(move || {
        let p = second.clone();
        let want = want_flow.clone();
        async move { p.get_initial_count_flow(&want).await }
    });
    let mut action_pick = use_signal(|| InitialCountAction::Submit);
    let mut decision_reason = use_signal(String::new);
    let mut attachments_text = use_signal(String::new);
    let mut decision_draft = use_signal(|| None::<InitialDecisionDraft>);
    let mut decision_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let acted = use_resource(move || {
        let p = third.clone();
        async move {
            let current = decision_draft.read().clone();
            match current {
                Some(want) => p
                    .initial_count_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.reason.as_deref(),
                        &want.attachment_set_ids,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut step_pick = use_signal(String::new);
    let mut user_pick = use_signal(String::new);
    let mut assign_reason = use_signal(String::new);
    let mut assign_draft = use_signal(|| None::<InitialAssignDraft>);
    let mut assign_key_error = use_signal(|| None::<String>);
    let fourth = port.clone();
    let assigned = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = assign_draft.read().clone();
            match current {
                Some(want) => p
                    .assign_initial_count(
                        &want.id,
                        &want.step_key,
                        &want.user_id,
                        want.expected_version,
                        want.record_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut update_date = use_signal(String::new);
    let mut update_reason = use_signal(String::new);
    let mut update_quantity = use_signal(String::new);
    let mut update_unit_cost = use_signal(String::new);
    let mut update_lot_code = use_signal(String::new);
    let mut update_serial = use_signal(String::new);
    let mut update_lot_quantity = use_signal(String::new);
    let mut update_lot_cost = use_signal(String::new);
    let mut update_manufactured = use_signal(String::new);
    let mut update_expiry = use_signal(String::new);
    let mut update_draft = use_signal(|| None::<InitialUpdateDraft>);
    let mut update_key_error = use_signal(|| None::<String>);
    let fifth = port.clone();
    let updated = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = update_draft.read().clone();
            match current {
                Some(want) => {
                    p.update_initial_count(
                        &want.id,
                        want.expected_version,
                        &want.warehouse_id,
                        &want.product_id,
                        &want.count_date,
                        &want.reason,
                        &want.counted_quantity,
                        want.unit_cost.as_deref(),
                        &want.allocations,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got_ws = record_ws.read();
    let ws_view = view((*got_ws).as_ref());
    let ready_record = match &ws_view {
        View::Ready(current) => current.record.clone(),
        _ => None,
    };
    let ready_currency = match &ws_view {
        View::Ready(current) => current.currency.clone(),
        _ => None,
    };
    let ready_available = match &ws_view {
        View::Ready(current) => current.available,
        _ => false,
    };
    let unavailable_reason = match &ws_view {
        View::Ready(current) => current.unavailable_reason.clone(),
        _ => None,
    };
    let got_flow = flow.read();
    let flow_view = view((*got_flow).as_ref());
    let ready_flow = match (&flow_view, &ready_record) {
        (View::Ready(current), Some(record))
            if current.record_id == record.id
                && current.record_version == record.version =>
        {
            Some((*current).clone())
        }
        _ => None,
    };
    let allowed_actions = ready_record
        .as_ref()
        .map(|record| initial_actions(record))
        .unwrap_or_default();
    let action_now = {
        let held = action_pick.read().clone();
        if allowed_actions.contains(&held) {
            held
        } else {
            allowed_actions.first().copied().unwrap_or(held)
        }
    };
    let step_now = {
        let held = step_pick.read().clone();
        match &ready_flow {
            Some(current)
                if current.steps.iter().any(|step| {
                    step.key == held && step.status != "recorded" && !step.candidates.is_empty()
                }) =>
            {
                held
            }
            Some(current) => current
                .steps
                .iter()
                .find(|step| step.status != "recorded" && !step.candidates.is_empty())
                .map(|step| step.key.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let user_now = {
        let held = user_pick.read().clone();
        match &ready_flow {
            Some(current) => {
                let step = current.steps.iter().find(|step| step.key == step_now);
                match step {
                    Some(step) if step.candidates.iter().any(|p| p.user_id == held) => held,
                    Some(step) => step
                        .candidates
                        .first()
                        .map(|p| p.user_id.clone())
                        .unwrap_or_default(),
                    None => held,
                }
            }
            _ => held,
        }
    };
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record_ws;
        r.restart();
    });
    let retry_flow = Callback::new(move |_: ()| {
        let mut r = flow;
        r.restart();
    });
    let retry_acted = Callback::new(move |_: ()| {
        let mut r = acted;
        r.restart();
    });
    let retry_assigned = Callback::new(move |_: ()| {
        let mut r = assigned;
        r.restart();
    });
    let retry_updated = Callback::new(move |_: ()| {
        let mut r = updated;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record_ws;
        r.restart();
        let mut f = flow;
        f.restart();
        decision_draft.set(None);
        decision_key_error.set(None);
        decision_reason.set(String::new());
        attachments_text.set(String::new());
        assign_draft.set(None);
        assign_key_error.set(None);
        step_pick.set(String::new());
        user_pick.set(String::new());
        assign_reason.set(String::new());
        update_draft.set(None);
        update_key_error.set(None);
        update_date.set(String::new());
        update_reason.set(String::new());
        update_quantity.set(String::new());
        update_unit_cost.set(String::new());
        update_lot_code.set(String::new());
        update_serial.set(String::new());
        update_lot_quantity.set(String::new());
        update_lot_cost.set(String::new());
        update_manufactured.set(String::new());
        update_expiry.set(String::new());
    });
    let decision_locked_now = {
        let got = acted.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = decision_draft.read().clone();
        initial_decision_replay_held(held.as_ref(), &id, error.as_ref())
    };
    let assign_locked_now = {
        let got = assigned.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = assign_draft.read().clone();
        initial_assign_replay_held(held.as_ref(), &id, &step_now, error.as_ref())
    };
    let submit_decision = {
        let current_record = ready_record.clone();
        let action_now = action_now;
        let replay_for_submit = decision_locked_now;
        let saved_for_submit = acted;
        Callback::new(move |_: ()| {
            if replay_for_submit {
                decision_key_error.set(None);
                let mut r = saved_for_submit;
                r.restart();
                return;
            }
            if decision_draft.read().is_some() && saved_for_submit.pending() {
                return;
            }
            let Some(record) = current_record.clone() else {
                return;
            };
            let reason = decision_reason.read().clone();
            let ids = initial_attachment_ids(&attachments_text.read().clone());
            if !initial_action_ok(&record, action_now, &reason, &ids) {
                return;
            }
            let Some(key) = intent_key() else {
                decision_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            decision_key_error.set(None);
            decision_draft.set(Some(InitialDecisionDraft {
                id: record.id.clone(),
                action: action_now,
                expected_version: record.version,
                reason: if action_now == InitialCountAction::Submit {
                    None
                } else {
                    Some(reason.trim().to_owned())
                },
                attachment_set_ids: ids,
                key,
            }));
        })
    };
    let submit_assign = {
        let current_flow = ready_flow.clone();
        let current_record = ready_record.clone();
        let step_now = step_now.clone();
        let user_now = user_now.clone();
        let replay_for_submit = assign_locked_now;
        let saved_for_submit = assigned;
        Callback::new(move |_: ()| {
            if replay_for_submit {
                assign_key_error.set(None);
                let mut r = saved_for_submit;
                r.restart();
                return;
            }
            if assign_draft.read().is_some() && saved_for_submit.pending() {
                return;
            }
            let (Some(current_flow), Some(record)) = (current_flow.clone(), current_record.clone())
            else {
                return;
            };
            let reason = assign_reason.read().clone();
            if !initial_assign_ok(&current_flow, &step_now, &user_now, &reason) {
                return;
            }
            let Some(key) = intent_key() else {
                assign_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            assign_key_error.set(None);
            assign_draft.set(Some(InitialAssignDraft {
                id: record.id.clone(),
                step_key: step_now.trim().to_owned(),
                user_id: user_now.trim().to_owned(),
                expected_version: current_flow.version,
                record_version: current_flow.record_version,
                reason: reason.trim().to_owned(),
                key,
            }));
        })
    };
    let got_acted = acted.read();
    let (decision_saving, decision_saved, decision_error) = match (*got_acted).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (decision_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (decision_draft.read().is_some(), None, None),
    };
    let got_assigned = assigned.read();
    let (assign_saving, assign_saved, assign_error) = match (*got_assigned).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (assign_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (assign_draft.read().is_some(), None, None),
    };
    let got_updated = updated.read();
    let (update_saving, update_saved, update_error) = match (*got_updated).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (update_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (update_draft.read().is_some(), None, None),
    };
    let update_replay_held_now = initial_update_replay_held(
        update_draft.read().as_ref(),
        &id,
        update_error.as_ref(),
    );
    let submit_update = {
        let current_record = ready_record.clone();
        let replay_for_submit = update_replay_held_now;
        Callback::new(move |_: ()| {
            if replay_for_submit {
                update_key_error.set(None);
                let mut r = updated;
                r.restart();
                return;
            }
            let Some(record) = current_record.clone() else {
                return;
            };
            let tracking = record.tracking_mode.clone();
            let allocations = if tracking == "lot" || tracking == "serial" {
                vec![InitialCountAllocation {
                    lot_id: None,
                    lot_code: if tracking == "lot" {
                        Some(update_lot_code.read().trim().to_owned())
                    } else {
                        None
                    },
                    serial_number: if tracking == "serial" {
                        Some(update_serial.read().trim().to_owned())
                    } else {
                        None
                    },
                    manufactured_date: {
                        let value = update_manufactured.read().trim().to_owned();
                        if value.is_empty() { None } else { Some(value) }
                    },
                    expiry_date: {
                        let value = update_expiry.read().trim().to_owned();
                        if value.is_empty() { None } else { Some(value) }
                    },
                    counted_quantity: update_lot_quantity.read().trim().to_owned(),
                    unit_cost: {
                        let value = update_lot_cost.read().trim().to_owned();
                        if value.is_empty() { None } else { Some(value) }
                    },
                }]
            } else {
                Vec::new()
            };
            let counted = if tracking == "lot" || tracking == "serial" {
                initial_lot_total(&allocations).unwrap_or_default()
            } else {
                update_quantity.read().trim().to_owned()
            };
            if !initial_update_ok(
                &record,
                &update_date.read().clone(),
                &update_reason.read().clone(),
                &counted,
                &update_unit_cost.read().clone(),
                &allocations,
            ) {
                return;
            }
            let Some(key) = intent_key() else {
                update_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            update_key_error.set(None);
            update_draft.set(Some(InitialUpdateDraft {
                id: record.id.clone(),
                expected_version: record.version,
                warehouse_id: record.warehouse_id.clone(),
                product_id: record.product_id.clone(),
                count_date: update_date.read().trim().to_owned(),
                reason: update_reason.read().trim().to_owned(),
                counted_quantity: counted,
                unit_cost: if tracking == "none" {
                    Some(update_unit_cost.read().trim().to_owned())
                } else {
                    None
                },
                allocations,
                key,
            }));
        })
    };
    let record_block = match &ready_record {
        Some(record) => initial_record_block(record, ready_currency.as_deref()),
        None => rsx! {},
    };
    let flow_block = match (&flow_view, &ready_flow) {
        (_, Some(current)) => initial_flow_block(current),
        (View::Wait, _) => rsx! { p { class: "svc-muted", "Loading count flow…" } },
        (View::Fail(error), _) => fail_block(error, retry_flow),
        (View::Ready(_), _) => rsx! { p { class: "svc-muted", "Count flow does not belong to this record version." } },
    };
    let decision_ids = initial_attachment_ids(&attachments_text.read().clone());
    let decision_reason_now = decision_reason.read().clone();
    let assign_reason_now = assign_reason.read().clone();
    let update_date_now = update_date.read().clone();
    let update_reason_now = update_reason.read().clone();
    let update_quantity_now = update_quantity.read().clone();
    let update_unit_cost_now = update_unit_cost.read().clone();
    let update_lot_code_now = update_lot_code.read().clone();
    let update_serial_now = update_serial.read().clone();
    let update_lot_quantity_now = update_lot_quantity.read().clone();
    let update_lot_cost_now = update_lot_cost.read().clone();
    let update_manufactured_now = update_manufactured.read().clone();
    let update_expiry_now = update_expiry.read().clone();
    let update_tracking_now = ready_record
        .as_ref()
        .map(|record| record.tracking_mode.clone())
        .unwrap_or_default();
    let update_allocations_now = if update_tracking_now == "lot"
        || update_tracking_now == "serial"
    {
        vec![InitialCountAllocation {
            lot_id: None,
            lot_code: if update_tracking_now == "lot" {
                Some(update_lot_code_now.trim().to_owned())
            } else {
                None
            },
            serial_number: if update_tracking_now == "serial" {
                Some(update_serial_now.trim().to_owned())
            } else {
                None
            },
            manufactured_date: {
                let value = update_manufactured_now.trim().to_owned();
                if value.is_empty() { None } else { Some(value) }
            },
            expiry_date: {
                let value = update_expiry_now.trim().to_owned();
                if value.is_empty() { None } else { Some(value) }
            },
            counted_quantity: update_lot_quantity_now.trim().to_owned(),
            unit_cost: {
                let value = update_lot_cost_now.trim().to_owned();
                if value.is_empty() { None } else { Some(value) }
            },
        }]
    } else {
        Vec::new()
    };
    let update_counted_now = if update_tracking_now == "lot"
        || update_tracking_now == "serial"
    {
        initial_lot_total(&update_allocations_now).unwrap_or_default()
    } else {
        update_quantity_now.trim().to_owned()
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Service initial physical stock count", &holding_slug)}
            section { class: "svc-card", aria_label: "Initial physical stock count record",
                if let Some(done) = &decision_saved {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "{done.status} · {done.id} · version {done.version}" }
                        if let Some(journal) = &done.journal_id {
                            p { class: "svc-muted", "Posted journal evidence: {journal}" }
                        }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| { decision_draft.set(None); decision_key_error.set(None); }, "Dismiss" }
                        }
                    }
                }
                if let Some(done) = &assign_saved {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "Assigned · {done.id} · version {done.version}" }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| { assign_draft.set(None); assign_key_error.set(None); }, "Dismiss" }
                        }
                    }
                }
                if let Some(done) = &update_saved {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "{done.status} · {done.id} · version {done.version}" }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| { update_draft.set(None); update_key_error.set(None); }, "Dismiss" }
                        }
                    }
                }
                if let Some(key_error) = decision_key_error.read().as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
                if let Some(key_error) = assign_key_error.read().as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
                if let Some(key_error) = update_key_error.read().as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
                match ws_view {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(record_error) => fail_block(record_error, retry_record),
                    View::Ready(_) => {
                        if !ready_available {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "{initial_unavailable_text(unavailable_reason.as_deref())}" }
                                }
                            }
                        } else if let Some(record) = &ready_record {
                            rsx! {
                                {record_block}
                                if initial_update_open(record) && update_saved.is_none() {
                                    div { class: "svc-form",
                                        p { class: "svc-muted", "Correct this count before review. The warehouse and stock item stay the same, and the count returns to draft at the next version." }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-edit-date", "Count date" }
                                            input {
                                                id: "svc-count-edit-date",
                                                class: "svc-input",
                                                r#type: "date",
                                                value: "{update_date_now}",
                                                disabled: update_saving,
                                                onchange: move |event| update_date.set(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-edit-reason", "Physical-count evidence and reason" }
                                            input {
                                                id: "svc-count-edit-reason",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "Physical-count evidence and reason",
                                                value: "{update_reason_now}",
                                                disabled: update_saving,
                                                oninput: move |event| update_reason.set(event.value()),
                                            }
                                        }
                                        if record.tracking_mode == "serial" {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-serial", "Serial" }
                                                input {
                                                    id: "svc-count-edit-serial",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Serial",
                                                    value: "{update_serial_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_serial.set(event.value()),
                                                }
                                            }
                                        } else if record.tracking_mode == "lot" {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-lot", "Actual lot code" }
                                                input {
                                                    id: "svc-count-edit-lot",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Actual lot code",
                                                    value: "{update_lot_code_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_lot_code.set(event.value()),
                                                }
                                            }
                                        }
                                        if record.tracking_mode == "lot" || record.tracking_mode == "serial" {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-lot-qty", "Physical quantity" }
                                                input {
                                                    id: "svc-count-edit-lot-qty",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "0",
                                                    value: "{update_lot_quantity_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_lot_quantity.set(event.value()),
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-lot-cost", "Verified unit cost" }
                                                input {
                                                    id: "svc-count-edit-lot-cost",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "0",
                                                    value: "{update_lot_cost_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_lot_cost.set(event.value()),
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-manufactured", "Manufactured date" }
                                                input {
                                                    id: "svc-count-edit-manufactured",
                                                    class: "svc-input",
                                                    r#type: "date",
                                                    value: "{update_manufactured_now}",
                                                    disabled: update_saving,
                                                    onchange: move |event| update_manufactured.set(event.value()),
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-expiry", "Expiry date" }
                                                input {
                                                    id: "svc-count-edit-expiry",
                                                    class: "svc-input",
                                                    r#type: "date",
                                                    value: "{update_expiry_now}",
                                                    disabled: update_saving,
                                                    onchange: move |event| update_expiry.set(event.value()),
                                                }
                                            }
                                        } else {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-qty", "Actual counted quantity" }
                                                input {
                                                    id: "svc-count-edit-qty",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "0",
                                                    value: "{update_quantity_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_quantity.set(event.value()),
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-cost", "Verified unit cost" }
                                                input {
                                                    id: "svc-count-edit-cost",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "0",
                                                    value: "{update_unit_cost_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_unit_cost.set(event.value()),
                                                }
                                            }
                                        }
                                    }
                                    div { class: "svc-actions",
                                        button {
                                            class: "svc-btn",
                                            disabled: update_saving || !initial_update_ok(record, &update_date_now, &update_reason_now, &update_counted_now, &update_unit_cost_now, &update_allocations_now),
                                            onclick: move |_| submit_update.call(()),
                                            if update_saving { "Saving…" } else if update_replay_held_now { "Retry save" } else { "Save corrected count" }
                                        }
                                        if update_saving {
                                            span { class: "svc-muted", role: "status", "Saving…" }
                                        }
                                    }
                                }
                                if allowed_actions.is_empty() {
                                    p { class: "svc-muted", "No further step is available for this count in your role." }
                                } else if decision_saved.is_none() {
                                    div { class: "svc-form",
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-action", "Original step" }
                                            select {
                                                id: "svc-count-action",
                                                class: "svc-input",
                                                value: "{action_now.wire()}",
                                                disabled: decision_saving || decision_locked_now,
                                                onchange: move |event| {
                                                    let picked = event.value();
                                                    for act in InitialCountAction::ALL {
                                                        if act.wire() == picked {
                                                            action_pick.set(act);
                                                        }
                                                    }
                                                },
                                                for act in allowed_actions.clone() {
                                                    option { key: "{act.wire()}", value: "{act.wire()}", "{act.label()}" }
                                                }
                                            }
                                        }
                                        if action_now == InitialCountAction::Submit {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-attachments", "Attached evidence set ids" }
                                                input {
                                                    id: "svc-count-attachments",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Evidence set ids, comma separated (optional)",
                                                    value: "{attachments_text.read().clone()}",
                                                    disabled: decision_saving || decision_locked_now,
                                                    oninput: move |event| attachments_text.set(event.value()),
                                                }
                                            }
                                        } else {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-decision-reason", "Reviewed reason" }
                                                input {
                                                    id: "svc-count-decision-reason",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Reviewed reason",
                                                    value: "{decision_reason_now}",
                                                    disabled: decision_saving || decision_locked_now,
                                                    oninput: move |event| decision_reason.set(event.value()),
                                                }
                                            }
                                        }
                                    }
                                    div { class: "svc-actions",
                                        button {
                                            class: "svc-btn",
                                            disabled: decision_saving || (!decision_locked_now && !initial_action_ok(record, action_now, &decision_reason_now, &decision_ids)),
                                            onclick: move |_| submit_decision.call(()),
                                            if decision_saving { "Saving…" } else if decision_locked_now { "Try again" } else { "{action_now.label()}" }
                                        }
                                        if decision_saving {
                                            span { class: "svc-muted", role: "status", "Saving…" }
                                        }
                                    }
                                    p { class: "svc-muted", "Debit Inventory and credit variance expense 5400 in the current period. Review the verified physical costs before posting." }
                                }
                                {flow_block}
                                if let Some(current_flow) = &ready_flow {
                                    if initial_assign_open(current_flow) && assign_saved.is_none() {
                                        div { class: "svc-form",
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-step", "Step" }
                                                select {
                                                    id: "svc-count-step",
                                                    class: "svc-input",
                                                    value: "{step_now}",
                                                    disabled: assign_saving || assign_locked_now,
                                                    onchange: move |event| { step_pick.set(event.value()); user_pick.set(String::new()); },
                                                    option { value: "", "Choose step" }
                                                    for step in current_flow.steps.clone().into_iter().filter(|s| s.status != "recorded" && !s.candidates.is_empty()) {
                                                        option { key: "{step.key}", value: "{step.key}", "{step.action}" }
                                                    }
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-user", "Original eligible responsible person" }
                                                select {
                                                    id: "svc-count-user",
                                                    class: "svc-input",
                                                    value: "{user_now}",
                                                    disabled: assign_saving || assign_locked_now,
                                                    onchange: move |event| user_pick.set(event.value()),
                                                    option { value: "", "Choose actual eligible person" }
                                                    if let Some(step) = current_flow.steps.iter().find(|s| s.key == step_now) {
                                                        for person in step.candidates.clone() {
                                                            option { key: "{person.user_id}", value: "{person.user_id}", "{person.name} · {person.team_name}" }
                                                        }
                                                    }
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-assign-reason", "Assignment reason" }
                                                input {
                                                    id: "svc-count-assign-reason",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Assignment reason",
                                                    value: "{assign_reason_now}",
                                                    disabled: assign_saving || assign_locked_now,
                                                    oninput: move |event| assign_reason.set(event.value()),
                                                }
                                            }
                                        }
                                        div { class: "svc-actions",
                                            button {
                                                class: "svc-btn",
                                                disabled: assign_saving || (!assign_locked_now && !initial_assign_ok(current_flow, &step_now, &user_now, &assign_reason_now)),
                                                onclick: move |_| submit_assign.call(()),
                                                if assign_saving { "Saving…" } else if assign_locked_now { "Try again" } else { "Assign this count only" }
                                            }
                                            if assign_saving {
                                                span { class: "svc-muted", role: "status", "Saving…" }
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button { class: "svc-btn svc-btn-ghost", disabled: decision_saving || assign_saving || update_saving, onclick: move |_| refresh.call(()), "Reload current count" }
                                }
                            }
                        } else {
                            not_found("Initial count not found")
                        }
                    }
                }
                if let Some(error) = &assign_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                        }
                    } else {
                        {fail_block(error, retry_assigned)}
                    }
                }
                if let Some(error) = &decision_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                        }
                    } else {
                        {fail_block(error, retry_acted)}
                    }
                }
                if let Some(error) = &update_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                        }
                    } else {
                        {fail_block(error, retry_updated)}
                    }
                }
            }
        }
    }
}
