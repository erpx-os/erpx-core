use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, CashForecast, CashForecastMonth, CollectionCase, CollectionInvoice,
    CollectionPrepareInput, CollectionReviseInput, CollectionWorkspace, DecidedCollection,
    FinanceError, FinancePort, InvoiceDetail, PreparedCollection, RevisedCollection,
    collection_decision_key, collection_prepare_key,
    collection_revise_key, validate_collection_decision, validate_collection_prepare,
    validate_collection_revise,
};

use super::{
    AppPort, CSS, View, ctx_scope, error_line, fail_block, fixed_same_user, head,
    invoice_denied_note, invoice_is, invoice_row, money, not_found, record_section, view,
};


pub fn collection_invoice_row(invoice: &CollectionInvoice, selected: bool) -> String {
    format!(
        "{} | {} | {} | {} | balance {} | due {}",
        if selected { "selected" } else { "open" },
        invoice.id,
        invoice.invoice_number,
        invoice.party_name,
        money(invoice.outstanding_minor, &invoice.currency),
        invoice.due_date
    )
}

pub fn can_prepare_collection(access: &Access) -> bool {
    access.write
}

pub fn build_collection_prepare(
    access: &Access,
    invoice: &CollectionInvoice,
    as_of: &str,
    message_text: &str,
) -> Result<CollectionPrepareInput, String> {
    if !can_prepare_collection(access) {
        return Err("read-only access cannot prepare a collection case".to_string());
    }
    let message = message_text.trim();
    let input = CollectionPrepareInput {
        invoice_id: invoice.id.clone(),
        expected_version: invoice.version,
        as_of: as_of.to_string(),
        message: if message.is_empty() { None } else { Some(message.to_string()) },
    };
    validate_collection_prepare(&input)?;
    Ok(input)
}

pub fn confirm_collection_prepare(
    prepared: &PreparedCollection,
    draft: &CollectionCase,
    workspace: &CollectionWorkspace,
) -> bool {
    prepared.id == draft.id
        && draft.version == 1
        && workspace.cases.iter().any(|case| case.id == prepared.id)
}

pub fn collection_case_is_current(case: &CollectionCase) -> bool {
    case.is_current
}

pub fn can_revise_collection(case: &CollectionCase, access: &Access) -> bool {
    access.write
        && case.is_current
        && matches!(case.status.as_str(), "draft" | "approved" | "cancelled")
}

pub fn build_collection_revise(
    case: &CollectionCase,
    access: &Access,
    as_of: &str,
    message_text: &str,
    reason: &str,
) -> Result<CollectionReviseInput, String> {
    if !can_revise_collection(case, access) {
        return Err("only a current draft, approved or cancelled case can be revised".to_string());
    }
    let message = message_text.trim();
    let input = CollectionReviseInput {
        expected_version: case.version,
        expected_invoice_version: case.current_invoice_version,
        as_of: if as_of.trim().is_empty() { case.as_of_date.clone() } else { as_of.trim().to_string() },
        message: if message.is_empty() { None } else { Some(message.to_string()) },
        reason: reason.to_string(),
    };
    validate_collection_revise(&input)?;
    Ok(input)
}

pub fn confirm_collection_revise(
    prepared: &RevisedCollection,
    draft: &CollectionCase,
    workspace: &CollectionWorkspace,
) -> bool {
    prepared.id == draft.id
        && draft.parent_case_id.as_deref() == Some(prepared.parent_id.as_str())
        && workspace.cases.iter().any(|case| case.id == prepared.id)
}

pub fn can_decide_collection(
    case: &CollectionCase,
    access: &Access,
    viewer_id: Option<&str>,
    action: &str,
) -> bool {
    match action {
        "approve" => {
            access.approve
                && case.status == "draft"
                && case.is_current
                && !fixed_same_user(viewer_id, &case.prepared_by)
        }
        "test-deliver" => access.write && case.status == "approved" && case.is_current,
        "cancel" => access.write && case.is_current && matches!(case.status.as_str(), "draft" | "approved"),
        _ => false,
    }
}

pub fn build_collection_decide(
    case: &CollectionCase,
    access: &Access,
    viewer_id: Option<&str>,
    action: &str,
    reason: &str,
) -> Result<(String, CollectionCase), String> {
    if !can_decide_collection(case, access, viewer_id, action) {
        return Err("this collection action is not available for the current case".to_string());
    }
    validate_collection_decision(case.version, reason)?;
    Ok((action.to_string(), case.clone()))
}

pub fn confirm_collection_decide(
    decided: &DecidedCollection,
    case: &CollectionCase,
    workspace: &CollectionWorkspace,
) -> bool {
    decided.id == case.id
        && workspace.cases.iter().any(|item| {
            item.id == decided.id
                && item.version == decided.version
                && item.status == decided.status
        })
}

pub fn held_collection_line(workspace: &CollectionWorkspace) -> String {
    let overdue = workspace.invoices.len();
    let open = workspace
        .cases
        .iter()
        .filter(|case| case.status == "draft" || case.status == "approved")
        .count();
    format!("{} overdue invoices; {} open cases", overdue, open)
}

pub fn uncertain_collection_line(key: &str) -> String {
    format!("Outcome unknown for key {}; re-read the workspace before resubmitting", key)
}

pub fn forecast_month_row(month: &CashForecastMonth, selected: bool) -> String {
    format!(
        "{} | {} | movement {} | closing {}",
        if selected { "selected" } else { "month" },
        month.month,
        month.movement,
        month.closing
    )
}

pub fn forecast_invoice_label(id: &str, invoices: &[CollectionInvoice]) -> String {
    invoices
        .iter()
        .find(|invoice| invoice.id == id)
        .map(|invoice| format!("{} ({})", invoice.invoice_number, invoice.party_name))
        .unwrap_or_else(|| id.to_string())
}

pub fn live_forecast_pick(
    picked: &Option<String>,
    forecast: Option<&CashForecast>,
) -> Option<String> {
    let want = picked.as_ref()?;
    let forecast = forecast?;
    forecast
        .months
        .iter()
        .find(|month| &month.month == want)
        .map(|month| month.month.clone())
}


#[derive(Clone)]
pub struct PreparedCollectionForm {
    pub input: CollectionPrepareInput,
    pub key: String,
}

#[derive(Clone)]
struct CollectionPrepareReceipt {
    written: PreparedCollection,
}

fn held_collection_prepare_uncertain(
    held: Option<&PreparedCollectionForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

#[allow(non_snake_case)]
fn CollectionPrepareForm(
    port: Arc<dyn FinancePort>,
    invoice: CollectionInvoice,
    as_of: String,
    access: Access,
    done: Callback<()>,
) -> Element {
    let mut message_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedCollectionForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PreparedCollectionForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<CollectionPrepareReceipt>);
    let prep_port = port.clone();
    let prep_res = use_resource(move || {
        let p = prep_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((a.key.clone(), p.prepare_collection(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*prep_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(written) => {
                latched_uncertain.set(false);
                receipt.set(Some(CollectionPrepareReceipt { written }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_collection_workspace(None, None, None).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let invoice_now = invoice.clone();
    let as_of_now = as_of.clone();
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_collection_prepare_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_collection_line(&held_item.key)));
            }
            return;
        }
        match build_collection_prepare(
            &access_prepare,
            &invoice_now,
            &as_of_now,
            &message_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| collection_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedCollectionForm { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(current));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let message_now = message_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let prepared_line = prepared_now.as_ref().map(|item| format!("Prepared under reference {} for invoice {}. Submitting sends exactly this case.", item.key, item.input.invoice_id)).unwrap_or_default();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_collection_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        section { class: "fin-card", aria_label: "Prepare collection case",
            h3 { class: "fin-h2", "Prepare collection case" }
            p { class: "fin-muted", "{collection_invoice_row(&invoice, false)}" }
            if !can_prepare_collection(&access) {
                p { class: "fin-muted", "Your role cannot prepare collection cases." }
            } else if let Some(current_receipt) = &receipt_now {
                match (*receipt_res.read()).as_ref() {
                    None => rsx! { p { class: "fin-muted", role: "status", "Confirming…" } },
                    Some(None) => rsx! {},
                    Some(Some(Err(error))) => rsx! {
                        div {
                            p { class: "fin-error", role: "alert", "The case was prepared, but the workspace could not be re-read ({error_line(error)}). Refresh before doing anything else with it." }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                        }
                    },
                    Some(Some(Ok(ws))) => match collection_prepare_receipt_notice(&current_receipt.written, ws) {
                        Ok(line) => rsx! { p { class: "fin-muted", "{line}" } },
                        Err(line) => rsx! { p { class: "fin-error", role: "alert", "{line}" } },
                    },
                }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
            } else {
                label { class: "fin-label", r#for: "fin-collection-message", "Collections message (optional)" }
                textarea { id: "fin-collection-message", class: "fin-input", value: "{message_now}", disabled: busy || locked,
                    oninput: move |event| message_in.set(event.value()) }
                if let Some(message) = &prep_error_now {
                    p { class: "fin-error", role: "alert", "{message}" }
                }
                div { class: "fin-void-actions",
                    button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare case" }
                }
                if let Some(current) = &prepared_now {
                    p { class: "fin-muted", "{prepared_line}" }
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()), "Confirm and prepare" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| reset_prepared.call(()), "Change" }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
                    }
                    if let Some((failed_key, error)) = &failed_now {
                        if failed_key == &current.key {
                            p { class: "fin-error", role: "alert", "{error_line(error)}" }
                            div { class: "fin-void-actions",
                                button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct PreparedCollectionReviseForm {
    pub id: String,
    pub input: CollectionReviseInput,
    pub key: String,
}

#[derive(Clone)]
struct CollectionReviseReceipt {
    written: RevisedCollection,
}

fn held_collection_revise_uncertain(
    held: Option<&PreparedCollectionReviseForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

#[allow(non_snake_case)]
fn CollectionReviseForm(
    port: Arc<dyn FinancePort>,
    case: CollectionCase,
    access: Access,
    done: Callback<()>,
) -> Element {
    let mut message_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedCollectionReviseForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PreparedCollectionReviseForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<CollectionReviseReceipt>);
    let revise_port = port.clone();
    let revise_res = use_resource(move || {
        let p = revise_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.revise_collection(&a.id, &a.input, &a.key).await,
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
        let outcome = (*revise_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(written) => {
                latched_uncertain.set(false);
                receipt.set(Some(CollectionReviseReceipt { written }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_collection_workspace(None, None, None).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let case_now = case.clone();
    let access_revise = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_collection_revise_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_collection_line(&held_item.key)));
            }
            return;
        }
        match build_collection_revise(
            &case_now,
            &access_revise,
            "",
            &message_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| collection_revise_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedCollectionReviseForm {
                            id: case_now.id.clone(),
                            input,
                            key,
                        }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(current));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let message_now = message_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_collection_revise_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        section { class: "fin-card", aria_label: "Revise collection case",
            h3 { class: "fin-h2", "Revise case" }
            if !can_revise_collection(&case, &access) {
                p { class: "fin-muted", "Only a current draft, approved or cancelled case can be revised, and only with write access." }
            } else if let Some(current_receipt) = &receipt_now {
                match (*receipt_res.read()).as_ref() {
                    None => rsx! { p { class: "fin-muted", role: "status", "Confirming…" } },
                    Some(None) => rsx! {},
                    Some(Some(Err(error))) => rsx! {
                        div {
                            p { class: "fin-error", role: "alert", "The revision was saved, but the workspace could not be re-read ({error_line(error)}). Refresh before doing anything else with it." }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                        }
                    },
                    Some(Some(Ok(ws))) => match collection_revise_receipt_notice(&current_receipt.written, ws) {
                        Ok(line) => rsx! { p { class: "fin-muted", "{line}" } },
                        Err(line) => rsx! { p { class: "fin-error", role: "alert", "{line}" } },
                    },
                }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
            } else {
                label { class: "fin-label", r#for: "fin-collection-revise-message", "Collections message (optional)" }
                textarea { id: "fin-collection-revise-message", class: "fin-input", value: "{message_now}", disabled: busy || locked,
                    oninput: move |event| message_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-collection-revise-reason", "Revision reason" }
                textarea { id: "fin-collection-revise-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| reason_in.set(event.value()) }
                if let Some(message) = &prep_error_now {
                    p { class: "fin-error", role: "alert", "{message}" }
                }
                div { class: "fin-void-actions",
                    button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare revision" }
                }
                if let Some(current) = &prepared_now {
                    p { class: "fin-muted", "Prepared under reference {current.key} for case {current.id}. Submitting saves a new draft revision; the previous version stays unchanged." }
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()), "Confirm and revise" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| reset_prepared.call(()), "Change" }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
                    }
                    if let Some((failed_key, error)) = &failed_now {
                        if failed_key == &current.key {
                            p { class: "fin-error", role: "alert", "{error_line(error)}" }
                            div { class: "fin-void-actions",
                                button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct PreparedCollectionDecideForm {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone)]
struct CollectionDecideReceipt {
    written: DecidedCollection,
    case: CollectionCase,
}

fn held_collection_decide_uncertain(
    held: Option<&PreparedCollectionDecideForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

#[allow(non_snake_case)]
fn CollectionDecideForm(
    port: Arc<dyn FinancePort>,
    case: CollectionCase,
    access: Access,
    viewer_id: Option<String>,
    done: Callback<()>,
) -> Element {
    let mut action_in = use_signal(|| "approve".to_owned());
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedCollectionDecideForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PreparedCollectionDecideForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<CollectionDecideReceipt>);
    let decide_port = port.clone();
    let case_for_effect = case.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_collection(&a.id, &a.action, a.expected_version, &a.reason, &a.key).await,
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
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(written) => {
                latched_uncertain.set(false);
                receipt.set(Some(CollectionDecideReceipt {
                    written,
                    case: case_for_effect.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_collection_workspace(None, None, None).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let case_now = case.clone();
    let access_decide = access.clone();
    let viewer_now = viewer_id.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_collection_decide_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_collection_line(&held_item.key)));
            }
            return;
        }
        let action_now = action_in.read().clone();
        match build_collection_decide(
            &case_now,
            &access_decide,
            viewer_now.as_deref(),
            &action_now,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok((_action, decided_case)) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| collection_decision_key(&action_now, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedCollectionDecideForm {
                            id: decided_case.id.clone(),
                            action: action_now.clone(),
                            expected_version: decided_case.version,
                            reason: reason_in.read().clone(),
                            key,
                        }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(current));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let action_now = action_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_collection_decide_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let any_action = ["approve", "test-deliver", "cancel"]
        .iter()
        .any(|action| can_decide_collection(&case, &access, viewer_id.as_deref(), action));
    let decided_case = CollectionCase {
        version: case.version + 1,
        ..case.clone()
    };
    rsx! {
        section { class: "fin-card", aria_label: "Decide collection case",
            h3 { class: "fin-h2", "Decide case" }
            if !any_action {
                p { class: "fin-muted", "No collection decision is available for your role on this case." }
            } else if let Some(current_receipt) = &receipt_now {
                match (*receipt_res.read()).as_ref() {
                    None => rsx! { p { class: "fin-muted", role: "status", "Confirming…" } },
                    Some(None) => rsx! {},
                    Some(Some(Err(error))) => rsx! {
                        div {
                            p { class: "fin-error", role: "alert", "The decision was saved, but the workspace could not be re-read ({error_line(error)}). Refresh before doing anything else with it." }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                        }
                    },
                    Some(Some(Ok(ws))) => match collection_decide_receipt_notice(&current_receipt.written, &current_receipt.case, ws) {
                        Ok(line) => rsx! { p { class: "fin-muted", "{line}" } },
                        Err(line) => rsx! { p { class: "fin-error", role: "alert", "{line}" } },
                    },
                }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
            } else {
                label { class: "fin-label", r#for: "fin-collection-action", "Decision" }
                select { id: "fin-collection-action", class: "fin-select", value: "{action_now}", disabled: busy || locked,
                    onchange: move |event| action_in.set(event.value()),
                    if can_decide_collection(&case, &access, viewer_id.as_deref(), "approve") {
                        option { value: "approve", "Approve" }
                    }
                    if can_decide_collection(&case, &access, viewer_id.as_deref(), "test-deliver") {
                        option { value: "test-deliver", "Test-deliver" }
                    }
                    if can_decide_collection(&case, &access, viewer_id.as_deref(), "cancel") {
                        option { value: "cancel", "Cancel" }
                    }
                }
                label { class: "fin-label", r#for: "fin-collection-decide-reason", "Decision reason" }
                textarea { id: "fin-collection-decide-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| reason_in.set(event.value()) }
                if let Some(message) = &prep_error_now {
                    p { class: "fin-error", role: "alert", "{message}" }
                }
                div { class: "fin-void-actions",
                    button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare decision" }
                }
                if let Some(current) = &prepared_now {
                    p { class: "fin-muted", "Prepared {current.action} for case {current.id} at version {current.expected_version} under reference {current.key}." }
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()), "Confirm decision" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| reset_prepared.call(()), "Change" }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
                    }
                    if let Some((failed_key, error)) = &failed_now {
                        if failed_key == &current.key {
                            p { class: "fin-error", role: "alert", "{error_line(error)}" }
                            div { class: "fin-void-actions",
                                button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                            }
                        }
                    }
                    if current.action == "approve" || current.action == "cancel" {
                        p { class: "fin-muted", "After {current.action}, this case is expected at version {decided_case.version}." }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn CollectionCaseView(
    port: Arc<dyn FinancePort>,
    case: CollectionCase,
    access: Access,
    viewer_id: Option<String>,
    done: Callback<()>,
) -> Element {
    let parent_line = case.parent_case_id.as_ref().map(|parent| {
        format!(
            "Revises {} · revision {}",
            parent,
            case.revision_number.unwrap_or(0)
        )
    });
    rsx! {
        section { class: "fin-card", aria_label: "Collection case",
            h3 { class: "fin-h2", "Case {case.id}" }
            p { class: "fin-muted", "Invoice {case.invoice_id} · stage {case.stage} · {case.status} · version {case.version}" }
            p { class: "fin-muted", "Amount {money(case.amount_minor, &case.currency)} · as of {case.as_of_date} · invoice version {case.invoice_version} of {case.current_invoice_version}" }
            p { class: "fin-muted", "Message: {case.message}" }
            p { class: "fin-muted", "Prepared by {case.prepared_by}" }
            if let Some(reviewer) = &case.reviewed_by {
                p { class: "fin-muted", "Reviewed by {reviewer}" }
            }
            if let Some(reason) = &case.review_reason {
                p { class: "fin-muted", "Review reason: {reason}" }
            }
            if let Some(line) = &parent_line {
                p { class: "fin-muted", "{line}" }
            }
            if let Some(reason) = &case.revision_reason {
                p { class: "fin-muted", "Revision reason: {reason}" }
            }
            if !case.is_current {
                p { class: "fin-muted", "A later revision superseded this case." }
            }
            { CollectionReviseForm(port.clone(), case.clone(), access.clone(), done) }
            { CollectionDecideForm(port.clone(), case.clone(), access.clone(), viewer_id.clone(), done) }
        }
    }
}

#[allow(non_snake_case)]
pub fn Collections(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            CollectionsBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn CollectionsBodyView(port: AppPort, holding_slug: String) -> Element {
    CollectionsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn CollectionsBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let mut as_of_in = use_signal(String::new);
    let mut invoice_cursor = use_signal(|| None::<String>);
    let mut case_cursor = use_signal(|| None::<String>);
    let mut picked_invoice = use_signal(|| None::<String>);
    let mut picked_case = use_signal(|| None::<String>);
    let mut picked_month = use_signal(|| None::<String>);
    let mut chart_sel = use_signal(String::new);
    let as_of_sig = as_of_in;
    let inv_cur_sig = invoice_cursor;
    let case_cur_sig = case_cursor;
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move {
            let as_of = as_of_sig.read().clone();
            p.get_collection_workspace(
                if as_of.trim().is_empty() { None } else { Some(as_of.trim()) },
                inv_cur_sig.read().as_deref(),
                case_cur_sig.read().as_deref(),
            )
            .await
        }
    });
    let second = port.clone();
    let charts_res = use_resource(move || {
        let p = second.clone();
        async move { p.list_charts().await }
    });
    use_effect(move || {
        if !chart_sel.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first_chart) = charts.first() {
                let id = first_chart.id.clone();
                chart_sel.set(id);
            }
        }
    });
    let chart_sig = chart_sel;
    let third = port.clone();
    let forecast_res = use_resource(move || {
        let p = third.clone();
        async move {
            let chart = chart_sig.read().clone();
            if chart.is_empty() {
                Ok(None)
            } else {
                p.get_cash_forecast(&chart, None).await.map(Some)
            }
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
        let mut f = forecast_res;
        f.restart();
    });
    let load_cb = Callback::new(move |_: ()| {
        invoice_cursor.set(None);
        case_cursor.set(None);
        let mut r = workspace_res;
        r.restart();
    });
    let retry_forecast = Callback::new(move |_: ()| {
        let mut f = forecast_res;
        f.restart();
    });
    let got = workspace_res.read();
    let (data, error) = match view((*got).as_ref()) {
        View::Ready(ws) => (Some(ws.clone()), None),
        View::Fail(err) => (None, Some(err.clone())),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let charts_got = charts_res.read();
    let charts_now = match view((*charts_got).as_ref()) {
        View::Ready(list) => list.clone(),
        _ => Vec::new(),
    };
    let forecast_got = forecast_res.read();
    let (forecast, forecast_error): (Option<CashForecast>, Option<FinanceError>) =
        match view((*forecast_got).as_ref()) {
            View::Ready(maybe) => (maybe.clone(), None),
            View::Fail(err) => (None, Some(err.clone())),
            View::Wait => (None, None),
        };
    let as_of_now = as_of_in.read().clone();
    let chart_now = chart_sel.read().clone();
    let picked_invoice_now = picked_invoice.read().clone();
    let picked_case_now = picked_case.read().clone();
    let picked_month_now =
        live_forecast_pick(&picked_month.read().clone(), forecast.as_ref());
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            { head("Collections", &holding_slug) }
            section { class: "fin-card", aria_label: "Collections scope",
                h2 { class: "fin-h2", "Collections" }
                if let Some(ws) = &data {
                    p { class: "fin-muted", "{held_collection_line(ws)} · as of {ws.as_of}" }
                }
                label { class: "fin-label", r#for: "fin-collections-asof", "As-of date (YYYY-MM-DD, blank for today)" }
                input { id: "fin-collections-asof", class: "fin-input", value: "{as_of_now}", oninput: move |event| as_of_in.set(event.value()) }
                div { class: "fin-void-actions",
                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| load_cb.call(()), "Load collections" }
                }
            }
            if waiting {
                p { class: "fin-muted", "Loading…" }
            }
            if let Some(error) = &error {
                { fail_block(error, retry) }
            }
            if let Some(ws) = &data {
                section { class: "fin-card", aria_label: "Overdue invoices",
                    h2 { class: "fin-h2", "Overdue invoices" }
                    if ws.invoices.is_empty() {
                        p { class: "fin-muted", "No overdue invoices." }
                    }
                    div { class: "fin-rows",
                        for invoice in ws.invoices.clone() {
                            button {
                                key: "{invoice.id}",
                                class: "fin-row",
                                aria_pressed: if picked_invoice_now.as_deref() == Some(invoice.id.as_str()) { "true" } else { "false" },
                                onclick: move |_| picked_invoice.set(Some(invoice.id.clone())),
                                span { class: "fin-row-title", "{collection_invoice_row(&invoice, picked_invoice_now.as_deref() == Some(invoice.id.as_str()))}" }
                            }
                        }
                    }
                    div { class: "fin-void-actions",
                        if let Some(previous) = &ws.invoice_page.previous_cursor {
                            button { class: "fin-btn fin-btn-ghost", onclick: {
                                let previous = previous.clone();
                                move |_| { invoice_cursor.set(Some(previous.clone())); let mut r = workspace_res; r.restart(); }
                            }, "Earlier invoices" }
                        }
                        if let Some(next) = &ws.invoice_page.next_cursor {
                            button { class: "fin-btn fin-btn-ghost", onclick: {
                                let next = next.clone();
                                move |_| { invoice_cursor.set(Some(next.clone())); let mut r = workspace_res; r.restart(); }
                            }, "More overdue invoices" }
                        }
                    }
                }
                if let Some(want) = &picked_invoice_now {
                    if let Some(invoice) = ws.invoices.iter().find(|invoice| &invoice.id == want) {
                        { CollectionPrepareForm(port.clone(), invoice.clone(), ws.as_of.clone(), ws.access.clone(), done) }
                    }
                }
                section { class: "fin-card", aria_label: "Collection cases",
                    h2 { class: "fin-h2", "Cases" }
                    if ws.cases.is_empty() {
                        p { class: "fin-muted", "No collection cases on this page." }
                    }
                    div { class: "fin-rows",
                        for case in ws.cases.clone() {
                            button {
                                key: "{case.id}",
                                class: "fin-row",
                                aria_pressed: if picked_case_now.as_deref() == Some(case.id.as_str()) { "true" } else { "false" },
                                onclick: move |_| picked_case.set(Some(case.id.clone())),
                                span { class: "fin-row-title", "{case.id} · {case.status} · {money(case.amount_minor, &case.currency)} · v{case.version}" }
                            }
                        }
                    }
                    div { class: "fin-void-actions",
                        if let Some(previous) = &ws.case_page.previous_cursor {
                            button { class: "fin-btn fin-btn-ghost", onclick: {
                                let previous = previous.clone();
                                move |_| { case_cursor.set(Some(previous.clone())); let mut r = workspace_res; r.restart(); }
                            }, "Earlier cases" }
                        }
                        if let Some(next) = &ws.case_page.next_cursor {
                            button { class: "fin-btn fin-btn-ghost", onclick: {
                                let next = next.clone();
                                move |_| { case_cursor.set(Some(next.clone())); let mut r = workspace_res; r.restart(); }
                            }, "More cases" }
                        }
                    }
                }
                if let Some(want) = &picked_case_now {
                    if let Some(case) = ws.cases.iter().find(|case| &case.id == want) {
                        { CollectionCaseView(port.clone(), case.clone(), ws.access.clone(), ws.viewer_id.clone(), done) }
                    }
                }
                section { class: "fin-card", aria_label: "Cash forecast",
                    h2 { class: "fin-h2", "Cash forecast" }
                    label { class: "fin-label", r#for: "fin-forecast-chart", "Statutory chart" }
                    select { id: "fin-forecast-chart", class: "fin-select", value: "{chart_now}",
                        onchange: move |event| {
                            chart_sel.set(event.value());
                            picked_month.set(None);
                            let mut f = forecast_res;
                            f.restart();
                        },
                        for chart in charts_now.clone() {
                            option { key: "{chart.id}", value: "{chart.id}", "{chart.id}" }
                        }
                    }
                    if let Some(error) = &forecast_error {
                        { fail_block(error, retry_forecast) }
                    }
                    if let Some(forecast) = &forecast {
                        p { class: "fin-muted", "Opening {forecast.opening} {forecast.currency} · {forecast.basis}" }
                        div { class: "fin-rows",
                            for month in forecast.months.clone() {
                                button {
                                    key: "{month.month}",
                                    class: "fin-row",
                                    aria_pressed: if picked_month_now.as_deref() == Some(month.month.as_str()) { "true" } else { "false" },
                                    onclick: move |_| picked_month.set(Some(month.month.clone())),
                                    span { class: "fin-row-title", "{forecast_month_row(&month, picked_month_now.as_deref() == Some(month.month.as_str()))}" }
                                }
                            }
                        }
                        if let Some(want) = &picked_month_now {
                            if let Some(month) = forecast.months.iter().find(|month| &month.month == want) {
                                p { class: "fin-muted", "{forecast_month_row(&month, false)}" }
                                for invoice_id in month.invoice_ids.clone() {
                                    p { class: "fin-muted", key: "{invoice_id}", "{forecast_invoice_label(&invoice_id, &ws.invoices)}" }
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
pub fn CollectionCaseRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            CollectionCaseRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn CollectionCaseRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    CollectionCaseRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn CollectionCaseRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_collection_workspace(None, None, None).await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let got = workspace_res.read();
    match view((*got).as_ref()) {
        View::Ready(ws) => match ws.cases.iter().find(|case| case.id == id) {
            Some(case) => rsx! {
                div { class: "fin-root",
                    style { "{CSS}" }
                    { head("Collection case", &holding_slug) }
                    { CollectionCaseView(port.clone(), case.clone(), ws.access.clone(), ws.viewer_id.clone(), done) }
                }
            },
            None => not_found("Collection case"),
        },
        View::Fail(error) => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Collection case", &holding_slug) }
                { fail_block(error, retry) }
            }
        },
        View::Wait => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Collection case", &holding_slug) }
                p { class: "fin-muted", "Loading…" }
            }
        },
    }
}

pub fn forecast_source_ids(forecast: &CashForecast, id: &str) -> Option<Vec<String>> {
    if !forecast.months.iter().any(|month| month.month == id) {
        return None;
    }
    Some(
        forecast
            .months
            .iter()
            .filter(|month| month.month.as_str() <= id)
            .flat_map(|month| month.invoice_ids.iter().cloned())
            .collect(),
    )
}

pub fn forecast_source_page(ids: &[String], page: usize) -> (Vec<String>, usize, bool) {
    let page = page.max(1);
    let page_ids = ids
        .iter()
        .skip(page.saturating_sub(1).saturating_mul(30))
        .take(30)
        .cloned()
        .collect();
    let has_next = ids.len() > page.saturating_mul(30);
    (page_ids, page, has_next)
}

pub fn forecast_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this cash forecast.".to_owned())
    }
}

pub fn forecast_invoice_row(id: &str, detail: Option<&InvoiceDetail>) -> String {
    match detail {
        Some(detail)
            if invoice_is(detail, id) && invoice_denied_note(&detail.access).is_none() =>
        {
            let row = invoice_row(&detail.invoice);
            format!("{} · {} · {}", row.title, row.sub, row.amount)
        }
        _ => id.to_string(),
    }
}

pub const FORECAST_MONTH_HEADING: &str = "Invoices through this month";

pub const FORECAST_MONTH_EMPTY: &str = "No invoices fall through this month.";

pub async fn forecast_invoice_details(
    port: &dyn FinancePort,
    chart_id: &str,
    as_of: Option<&str>,
    month_id: &str,
    page: usize,
    require_read: bool,
) -> Result<Vec<(String, Option<InvoiceDetail>)>, FinanceError> {
    let chart_id = chart_id.trim();
    if chart_id.is_empty() {
        return Ok(Vec::new());
    }
    let as_of = match as_of {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                return Ok(Vec::new());
            }
            Some(value)
        }
        None => None,
    };
    let forecast = port.get_cash_forecast(chart_id, as_of).await?;
    if require_read && !forecast.access.read {
        return Ok(Vec::new());
    }
    let Some(ids) = forecast_source_ids(&forecast, month_id) else {
        return Ok(Vec::new());
    };
    let (page_ids, _, _) = forecast_source_page(&ids, page);
    let mut out = Vec::new();
    for invoice_id in &page_ids {
        let detail = port.get_invoice_detail(invoice_id).await.ok().flatten();
        out.push((invoice_id.clone(), detail));
    }
    Ok(out)
}

#[allow(non_snake_case)]
pub fn CashForecastRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            CashForecastRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn CashForecastRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    CashForecastRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn CashForecastRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut chart_sel = use_signal(String::new);
    let mut page_in = use_signal(|| 1usize);
    let first = port.clone();
    let charts_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_charts().await }
    });
    use_effect(move || {
        if !chart_sel.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first_chart) = charts.first() {
                let chart_id = first_chart.id.clone();
                chart_sel.set(chart_id);
            }
        }
    });
    let chart_sig = chart_sel;
    let page_sig = page_in;
    let detail_month = id.clone();
    let second = port.clone();
    let forecast_res = use_resource(move || {
        let p = second.clone();
        async move {
            let chart = chart_sig.read().clone();
            if chart.is_empty() {
                Ok(None)
            } else {
                p.get_cash_forecast(&chart, None).await.map(Some)
            }
        }
    });
    let third = port.clone();
    let details_res = use_resource(move || {
        let p = third.clone();
        let detail_month = detail_month.clone();
        async move {
            let page = page_sig.read().clone();
            let chart = chart_sig.read().clone();
            forecast_invoice_details(&*p, &chart, None, &detail_month, page, false).await
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut f = forecast_res;
        f.restart();
        let mut c = charts_res;
        c.restart();
        let mut d = details_res;
        d.restart();
    });
    let forecast_got = forecast_res.read();
    match view((*forecast_got).as_ref()) {
        View::Ready(maybe) => match maybe.clone() {
            Some(forecast) => match forecast.months.iter().find(|month| month.month == id) {
                Some(month) => {
                    let source_ids = forecast_source_ids(&forecast, &month.month).unwrap_or_default();
                    let (page_ids, page_now, has_next) =
                        forecast_source_page(&source_ids, page_in.read().clone());
                    let details_got = details_res.read();
                    match forecast_denied_note(&forecast.access) {
                        Some(note) => rsx! {
                        div { class: "fin-root",
                            style { "{CSS}" }
                            { head("Cash forecast", &holding_slug) }
                            section { class: "fin-card", aria_label: "Forecast month",
                                h2 { class: "fin-h2", "{month.month}" }
                                p { class: "fin-error", role: "alert", "{note}" }
                            }
                        }
                        },
                        None => rsx! {
                    div { class: "fin-root",
                        style { "{CSS}" }
                        { head("Cash forecast", &holding_slug) }
                        section { class: "fin-card", aria_label: "Forecast month",
                            h2 { class: "fin-h2", "{month.month}" }
                            p { class: "fin-muted", "Movement {month.movement} · closing {month.closing} {forecast.currency}" }
                            p { class: "fin-muted", "Chart {forecast.chart_id} · as of {forecast.as_of} · opening {forecast.opening} · {forecast.basis}" }
                            h3 { class: "fin-h2", "{FORECAST_MONTH_HEADING}" }
                            if source_ids.is_empty() {
                                p { class: "fin-muted", "{FORECAST_MONTH_EMPTY}" }
                            }
                            if !source_ids.is_empty() {
                                p { class: "fin-muted", "Page {page_now}" }
                            }
                            match view((*details_got).as_ref()) {
                                View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                                View::Fail(_) => rsx! {
                                    for invoice_id in &page_ids {
                                        p { class: "fin-muted", key: "{invoice_id}", "{invoice_id}" }
                                    }
                                },
                                View::Ready(rows) => rsx! {
                                    for row in rows.clone() {
                                        p { class: "fin-muted", key: "{row.0}", "{forecast_invoice_row(&row.0, row.1.as_ref())}" }
                                    }
                                },
                            }
                            div { class: "fin-void-actions",
                                if page_now > 1 {
                                    button {
                                        class: "fin-btn fin-btn-ghost",
                                        onclick: move |_| { page_in.set(page_now.saturating_sub(1)); let mut d = details_res; d.restart(); },
                                        "Earlier invoices"
                                    }
                                }
                                if has_next {
                                    button {
                                        class: "fin-btn fin-btn-ghost",
                                        onclick: move |_| { page_in.set(page_now.saturating_add(1)); let mut d = details_res; d.restart(); },
                                        "More invoices"
                                    }
                                }
                            }
                        }
                    }
                        },
                    }
                },
                None => not_found("Cash forecast month"),
            },
            None => not_found("Cash forecast month"),
        },
        View::Fail(error) => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Cash forecast", &holding_slug) }
                { fail_block(error, retry) }
            }
        },
        View::Wait => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Cash forecast", &holding_slug) }
                p { class: "fin-muted", "Loading…" }
            }
        },
    }
}

#[allow(non_snake_case)]
pub fn CashForecastRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Cash forecast", &holding_slug)}
                section { class: "fin-card", aria_label: "Cash forecast record",
                    {not_found("Cash forecast month")}
                }
            }
        }
    } else {
        CashForecastRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn CashForecastRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    CashForecastRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn CashForecastRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Cash forecast", &holding_slug)}
                section { class: "fin-card", aria_label: "Cash forecast record",
                    {not_found("Cash forecast month")}
                }
            }
        }
    } else {
        CashForecastRecordPane(port, holding_slug, id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ForecastLink {
    Records,
    Linked(String, String),
    Invalid,
}

fn forecast_link(chart_id: &Option<String>, as_of: &Option<String>) -> ForecastLink {
    match (chart_id, as_of) {
        (None, None) => ForecastLink::Records,
        (Some(chart), Some(as_of)) => {
            let chart = chart.trim();
            let as_of = as_of.trim();
            if chart.is_empty() || as_of.is_empty() {
                ForecastLink::Invalid
            } else {
                ForecastLink::Linked(chart.to_owned(), as_of.to_owned())
            }
        }
        _ => ForecastLink::Invalid,
    }
}

#[allow(non_snake_case)]
pub fn CashForecastLinkedRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    chart_id: Option<String>,
    as_of: Option<String>,
) -> Element {
    match forecast_link(&chart_id, &as_of) {
        ForecastLink::Records => CashForecastRecord(port, holding_slug, id),
        ForecastLink::Invalid => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Cash forecast", &holding_slug)}
                section { class: "fin-card", aria_label: "Cash forecast",
                    h2 { class: "fin-h2", "Cash forecast" }
                    p { class: "fin-muted", "This forecast link is unavailable." }
                }
            }
        },
        ForecastLink::Linked(chart_id, as_of) => {
            let key = format!("{}\u{1f}{}\u{1f}{}", id, chart_id, as_of);
            let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &key);
            rsx! {
                div { key: "{scope}",
                    CashForecastLinkedRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id, chart_id: chart_id, as_of: as_of }
                }
            }
        }
    }
}

#[component]
fn CashForecastLinkedRecordBodyView(
    port: AppPort,
    holding_slug: String,
    id: String,
    chart_id: String,
    as_of: String,
) -> Element {
    CashForecastLinkedRecordBody(port.0, holding_slug, id, chart_id, as_of)
}

#[allow(non_snake_case)]
fn CashForecastLinkedRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    chart_id: String,
    as_of: String,
) -> Element {
    let mut page_in = use_signal(|| 1usize);
    let first = port.clone();
    let chart_src = chart_id.clone();
    let as_of_src = as_of.clone();
    let forecast_res = use_resource(move || {
        let p = first.clone();
        let chart_id = chart_src.clone();
        let as_of = as_of_src.clone();
        async move { p.get_cash_forecast(&chart_id, Some(&as_of)).await }
    });
    let second = port.clone();
    let chart_det = chart_id.clone();
    let as_of_det = as_of.clone();
    let detail_month = id.clone();
    let page_sig = page_in;
    let details_res = use_resource(move || {
        let p = second.clone();
        let chart_id = chart_det.clone();
        let as_of = as_of_det.clone();
        let detail_month = detail_month.clone();
        async move {
            let page = page_sig.read().clone();
            forecast_invoice_details(&*p, &chart_id, Some(&as_of), &detail_month, page, true).await
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut f = forecast_res;
        f.restart();
        let mut d = details_res;
        d.restart();
    });
    let forecast_got = forecast_res.read();
    match view((*forecast_got).as_ref()) {
        View::Ready(forecast) => match forecast.months.iter().find(|month| month.month == id) {
            Some(month) => {
                let source_ids = forecast_source_ids(forecast, &month.month).unwrap_or_default();
                let (page_ids, page_now, has_next) =
                    forecast_source_page(&source_ids, page_in.read().clone());
                let details_got = details_res.read();
                match forecast_denied_note(&forecast.access) {
                    Some(note) => rsx! {
                        div { class: "fin-root",
                            style { "{CSS}" }
                            { head("Cash forecast", &holding_slug) }
                            section { class: "fin-card", aria_label: "Forecast month",
                                h2 { class: "fin-h2", "{month.month}" }
                                p { class: "fin-error", role: "alert", "{note}" }
                            }
                        }
                    },
                    None => rsx! {
                        div { class: "fin-root",
                            style { "{CSS}" }
                            { head("Cash forecast", &holding_slug) }
                            section { class: "fin-card", aria_label: "Forecast month",
                                h2 { class: "fin-h2", "{month.month}" }
                                p { class: "fin-muted", "Movement {month.movement} · closing {month.closing} {forecast.currency}" }
                                p { class: "fin-muted", "Chart {forecast.chart_id} · as of {forecast.as_of} · opening {forecast.opening} · {forecast.basis}" }
                                h3 { class: "fin-h2", "{FORECAST_MONTH_HEADING}" }
                                if source_ids.is_empty() {
                                    p { class: "fin-muted", "{FORECAST_MONTH_EMPTY}" }
                                }
                                if !source_ids.is_empty() {
                                    p { class: "fin-muted", "Page {page_now}" }
                                }
                                match view((*details_got).as_ref()) {
                                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                                    View::Fail(_) => rsx! {
                                        for invoice_id in &page_ids {
                                            p { class: "fin-muted", key: "{invoice_id}", "{invoice_id}" }
                                        }
                                    },
                                    View::Ready(rows) => rsx! {
                                        for row in rows.clone() {
                                            p { class: "fin-muted", key: "{row.0}", "{forecast_invoice_row(&row.0, row.1.as_ref())}" }
                                        }
                                    },
                                }
                                div { class: "fin-void-actions",
                                    if page_now > 1 {
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| { page_in.set(page_now.saturating_sub(1)); let mut d = details_res; d.restart(); },
                                            "Earlier invoices"
                                        }
                                    }
                                    if has_next {
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| { page_in.set(page_now.saturating_add(1)); let mut d = details_res; d.restart(); },
                                            "More invoices"
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
            None => not_found("Cash forecast month"),
        },
        View::Fail(error) => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Cash forecast", &holding_slug) }
                { fail_block(error, retry) }
            }
        },
        View::Wait => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Cash forecast", &holding_slug) }
                p { class: "fin-muted", "Loading…" }
            }
        },
    }
}

#[allow(non_snake_case)]
pub fn CashForecastLinkedRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    chart_id: Option<String>,
    as_of: Option<String>,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Cash forecast", &holding_slug)}
                section { class: "fin-card", aria_label: "Cash forecast record",
                    {not_found("Cash forecast month")}
                }
            }
        }
    } else {
        CashForecastLinkedRecord(port, holding_slug, id, chart_id, as_of)
    }
}

#[allow(non_snake_case)]
pub fn CashForecastLinkedRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    chart_id: Option<String>,
    as_of: Option<String>,
) -> Element {
    CashForecastLinkedRecord(port, holding_slug, id, chart_id, as_of)
}

#[allow(non_snake_case)]
pub fn CashForecastLinkedRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    chart_id: Option<String>,
    as_of: Option<String>,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Cash forecast", &holding_slug)}
                section { class: "fin-card", aria_label: "Cash forecast record",
                    {not_found("Cash forecast month")}
                }
            }
        }
    } else {
        CashForecastLinkedRecordPane(port, holding_slug, id, chart_id, as_of)
    }
}

pub fn collection_prepare_receipt_notice(
    written: &PreparedCollection,
    workspace: &CollectionWorkspace,
) -> Result<String, String> {
    let draft = workspace.cases.iter().find(|case| case.id == written.id);
    match draft {
        Some(draft) if confirm_collection_prepare(written, draft, workspace) => Ok(format!(
            "Case {} saved as a draft. Refresh the workspace to see it.",
            written.id
        )),
        _ => Err("The case was prepared, but the workspace could not confirm it. Refresh before doing anything else with it.".to_owned()),
    }
}

pub fn collection_revise_receipt_notice(
    written: &RevisedCollection,
    workspace: &CollectionWorkspace,
) -> Result<String, String> {
    let draft = workspace.cases.iter().find(|case| case.id == written.id);
    match draft {
        Some(draft) if confirm_collection_revise(written, draft, workspace) => Ok(format!(
            "Case {} saved as a new draft revision {}. Refresh the workspace to see it.",
            written.id, written.revision
        )),
        _ => Err("The revision was saved, but the workspace could not confirm it. Refresh before doing anything else with it.".to_owned()),
    }
}

pub fn collection_decide_receipt_notice(
    decided: &DecidedCollection,
    case: &CollectionCase,
    workspace: &CollectionWorkspace,
) -> Result<String, String> {
    if confirm_collection_decide(decided, case, workspace) {
        Ok(format!(
            "Case {} is now {} (version {}). Refresh the workspace to see it.",
            decided.id, decided.status, decided.version
        ))
    } else {
        Err("The decision was saved, but the workspace could not confirm it. Refresh before doing anything else with it.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{CollectionPage, Invoice, InvoicePage, Journal, JournalPage};
    use crate::screens::{FinanceTab, finance_tab};

    #[test]
    fn forecast_source_ids_are_cumulative_through_the_selected_month() {
        let forecast = CashForecast {
            chart_id: "chart-1".to_owned(),
            as_of: "2026-03-31".to_owned(),
            currency: "THB".to_owned(),
            opening: "0.00".to_owned(),
            basis: "100-day".to_owned(),
            months: vec![
                CashForecastMonth {
                    month: "2026-01".to_owned(),
                    movement: "1.00".to_owned(),
                    closing: "1.00".to_owned(),
                    invoice_ids: vec!["inv-1".to_owned()],
                },
                CashForecastMonth {
                    month: "2026-02".to_owned(),
                    movement: "2.00".to_owned(),
                    closing: "3.00".to_owned(),
                    invoice_ids: vec!["inv-2".to_owned(), "inv-3".to_owned()],
                },
                CashForecastMonth {
                    month: "2026-03".to_owned(),
                    movement: "4.00".to_owned(),
                    closing: "7.00".to_owned(),
                    invoice_ids: vec!["inv-4".to_owned()],
                },
            ],
            access: Access::none(),
        };
        assert_eq!(
            forecast_source_ids(&forecast, "2026-01").as_deref(),
            Some(["inv-1".to_owned()].as_slice())
        );
        assert_eq!(
            forecast_source_ids(&forecast, "2026-02").as_deref(),
            Some(["inv-1".to_owned(), "inv-2".to_owned(), "inv-3".to_owned()].as_slice())
        );
        assert_eq!(
            forecast_source_ids(&forecast, "2026-03").as_deref(),
            Some(["inv-1".to_owned(), "inv-2".to_owned(), "inv-3".to_owned(), "inv-4".to_owned()].as_slice())
        );
        assert_eq!(forecast_source_ids(&forecast, "2026-04"), None);
        assert_eq!(forecast_source_ids(&forecast, ""), None);
    }

    #[test]
    fn forecast_source_page_slices_thirty_after_cumulative_ids() {
        let ids: Vec<String> = (0..31).map(|index| format!("inv-{index}")).collect();
        let (first, page, has_next) = forecast_source_page(&ids, 1);
        assert_eq!(first.len(), 30);
        assert_eq!(first[0], "inv-0");
        assert_eq!(first[29], "inv-29");
        assert_eq!(page, 1);
        assert!(has_next);
        let (second, page, has_next) = forecast_source_page(&ids, 2);
        assert_eq!(second.as_slice(), ["inv-30"]);
        assert_eq!(page, 2);
        assert!(!has_next);
        let (clamped, page, _) = forecast_source_page(&ids, 0);
        assert_eq!(clamped.len(), 30);
        assert_eq!(page, 1);
        let (empty, page, has_next) = forecast_source_page(&[], 3);
        assert!(empty.is_empty());
        assert_eq!(page, 3);
        assert!(!has_next);
    }

    #[test]
    fn forecast_link_requires_both_chart_and_as_of_or_neither() {
        assert_eq!(forecast_link(&None, &None), ForecastLink::Records);
        assert_eq!(
            forecast_link(
                &Some("chart-1".to_owned()),
                &Some("2026-10-01".to_owned())
            ),
            ForecastLink::Linked("chart-1".to_owned(), "2026-10-01".to_owned())
        );
        assert_eq!(
            forecast_link(
                &Some(" chart-1 ".to_owned()),
                &Some("2026-10-01".to_owned())
            ),
            ForecastLink::Linked("chart-1".to_owned(), "2026-10-01".to_owned())
        );
        assert_eq!(
            forecast_link(
                &Some("chart-1".to_owned()),
                &Some(" 2026-10-01 ".to_owned())
            ),
            ForecastLink::Linked("chart-1".to_owned(), "2026-10-01".to_owned())
        );
        assert_eq!(
            forecast_link(&Some("chart-1".to_owned()), &None),
            ForecastLink::Invalid
        );
        assert_eq!(
            forecast_link(&None, &Some("2026-10-01".to_owned())),
            ForecastLink::Invalid
        );
        assert_eq!(
            forecast_link(
                &Some("  ".to_owned()),
                &Some("2026-10-01".to_owned())
            ),
            ForecastLink::Invalid
        );
        assert_eq!(
            forecast_link(
                &Some("chart-1".to_owned()),
                &Some(" ".to_owned())
            ),
            ForecastLink::Invalid
        );
    }

    #[test]
    fn forecast_row_and_denial_match_invoice_identity_and_read_access() {
        let mut denied = Access::none();
        assert_eq!(
            forecast_denied_note(&denied).as_deref(),
            Some("Your role cannot view this cash forecast.")
        );
        denied.read = true;
        assert_eq!(forecast_denied_note(&denied), None);
        let detail = InvoiceDetail {
            invoice: Invoice {
                id: "inv-1".to_owned(),
                number: "INV-1".to_owned(),
                counterparty: "Acme Co".to_owned(),
                total_minor: 1070_00,
                currency: "THB".to_owned(),
                state: "posted".to_owned(),
                due_date: None,
                outstanding_minor: None,
            },
            version: 2,
            kind: "receivable".to_owned(),
            source_type: "standalone".to_owned(),
            access: denied.clone(),
        };
        assert_eq!(
            forecast_invoice_row("inv-1", Some(&detail)),
            "INV-1 · Acme Co · posted · 1,070.00 THB"
        );
        assert_eq!(forecast_invoice_row("inv-2", Some(&detail)), "inv-2");
        assert_eq!(forecast_invoice_row("inv-1", None), "inv-1");
        let mut hidden = detail.clone();
        hidden.access = Access::none();
        assert_eq!(forecast_invoice_row("inv-1", Some(&hidden)), "inv-1");
    }

    struct ForecastDetailsFake {
        forecast: Result<CashForecast, FinanceError>,
    }

    impl FinancePort for ForecastDetailsFake {
        fn list_invoices<'a>(
            &'a self,
            _cursor: Option<&'a str>,
        ) -> crate::port::Fut<'a, InvoicePage> {
            Box::pin(async move {
                Ok(InvoicePage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_invoice<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Invoice>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_journals<'a>(
            &'a self,
            _cursor: Option<&'a str>,
        ) -> crate::port::Fut<'a, JournalPage> {
            Box::pin(async move {
                Ok(JournalPage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_journal<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Journal>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_cash_forecast<'a>(
            &'a self,
            _chart_id: &'a str,
            _as_of: Option<&'a str>,
        ) -> crate::port::Fut<'a, CashForecast> {
            let forecast = self.forecast.clone();
            Box::pin(async move { forecast })
        }

        fn get_invoice_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<InvoiceDetail>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn forecast_details_fixture(access: Access) -> CashForecast {
        CashForecast {
            chart_id: "chart-1".to_owned(),
            as_of: "2026-02-28".to_owned(),
            currency: "THB".to_owned(),
            opening: "0.00".to_owned(),
            basis: "100-day".to_owned(),
            months: vec![
                CashForecastMonth {
                    month: "2026-01".to_owned(),
                    movement: "1.00".to_owned(),
                    closing: "1.00".to_owned(),
                    invoice_ids: vec!["inv-1".to_owned()],
                },
                CashForecastMonth {
                    month: "2026-02".to_owned(),
                    movement: "2.00".to_owned(),
                    closing: "3.00".to_owned(),
                    invoice_ids: vec!["inv-2".to_owned()],
                },
            ],
            access,
        }
    }

    #[test]
    fn forecast_details_propagate_forecast_failure() {
        let fake = ForecastDetailsFake {
            forecast: Err(FinanceError::Unavailable("forecast down".to_owned())),
        };
        for require_read in [false, true] {
            let failed = run(forecast_invoice_details(
                &fake,
                "chart-1",
                None,
                "2026-02",
                1,
                require_read,
            ));
            assert_eq!(
                failed.unwrap_err(),
                FinanceError::Unavailable("forecast down".to_owned())
            );
        }
        let guarded = run(forecast_invoice_details(
            &fake,
            "  ",
            Some("2026-02-10"),
            "2026-02",
            1,
            true,
        ));
        assert_eq!(guarded, Ok(Vec::new()));
        let unlinked = run(forecast_invoice_details(
            &fake,
            "chart-1",
            Some("  "),
            "2026-02",
            1,
            true,
        ));
        assert_eq!(unlinked, Ok(Vec::new()));
    }

    #[test]
    fn forecast_details_keep_access_and_month_guards() {
        let fake = ForecastDetailsFake {
            forecast: Ok(forecast_details_fixture(Access::none())),
        };
        let denied = run(forecast_invoice_details(
            &fake,
            "chart-1",
            Some("2026-02-10"),
            "2026-02",
            1,
            true,
        ));
        assert_eq!(denied, Ok(Vec::new()));
        let rows = run(forecast_invoice_details(
            &fake,
            "chart-1",
            None,
            "2026-02",
            1,
            false,
        ))
        .expect("forecast details");
        assert_eq!(
            rows,
            vec![
                ("inv-1".to_owned(), None),
                ("inv-2".to_owned(), None),
            ]
        );
        let unknown = run(forecast_invoice_details(
            &fake,
            "chart-1",
            None,
            "2026-03",
            1,
            false,
        ));
        assert_eq!(unknown, Ok(Vec::new()));
        assert_eq!(FORECAST_MONTH_HEADING, "Invoices through this month");
        assert_eq!(FORECAST_MONTH_EMPTY, "No invoices fall through this month.");
    }

    fn access(write: bool, approve: bool) -> Access {
        Access {
            read: true,
            write,
            approve,
            pay: false,
            role: None,
        }
    }

    fn invoice() -> CollectionInvoice {
        CollectionInvoice {
            id: "inv-1".to_owned(),
            invoice_number: "INV-100".to_owned(),
            due_date: "2026-01-15".to_owned(),
            currency: "THB".to_owned(),
            outstanding_minor: 150_00,
            version: 3,
            party_name: "Acme Co".to_owned(),
        }
    }

    fn case() -> CollectionCase {
        CollectionCase {
            id: "case-1".to_owned(),
            invoice_id: "inv-1".to_owned(),
            invoice_version: 3,
            current_invoice_version: 3,
            as_of_date: "2026-02-10".to_owned(),
            stage: "reminder".to_owned(),
            amount_minor: 150_00,
            currency: "THB".to_owned(),
            message: "Please pay".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            prepared_by: "preparer-1".to_owned(),
            reviewed_by: None,
            review_reason: None,
            parent_case_id: None,
            revision_number: None,
            revision_reason: None,
            is_current: true,
        }
    }

    fn workspace(cases: Vec<CollectionCase>) -> CollectionWorkspace {
        CollectionWorkspace {
            as_of: "2026-02-10".to_owned(),
            invoices: vec![invoice()],
            cases,
            invoice_page: CollectionPage {
                next_cursor: Some("inv-next".to_owned()),
                previous_cursor: None,
            },
            case_page: CollectionPage {
                next_cursor: None,
                previous_cursor: Some("case-prev".to_owned()),
            },
            access: access(true, true),
            viewer_id: Some("reviewer-1".to_owned()),
        }
    }

    #[test]
    fn collection_invoice_row_shows_balance_and_due() {
        let row = collection_invoice_row(&invoice(), true);
        assert!(row.contains("INV-100"), "{row}");
        assert!(row.contains("Acme Co"), "{row}");
        assert!(row.contains("2026-01-15"), "{row}");
        assert!(row.starts_with("selected"), "{row}");
    }

    #[test]
    fn collection_prepare_builds_and_validates() {
        let input = build_collection_prepare(&access(true, false), &invoice(), "2026-02-10", "  ").unwrap();
        assert_eq!(input.invoice_id, "inv-1");
        assert_eq!(input.expected_version, 3);
        assert_eq!(input.message, None);
        let input = build_collection_prepare(&access(true, false), &invoice(), "2026-02-10", "Please pay soon").unwrap();
        assert_eq!(input.message.as_deref(), Some("Please pay soon"));
        assert!(build_collection_prepare(&access(true, false), &invoice(), "2026-02-10", "ab").is_err());
        assert!(build_collection_prepare(&access(false, false), &invoice(), "2026-02-10", "").is_err());
        assert!(build_collection_prepare(&access(true, false), &invoice(), "not-a-date", "").is_err());
    }

    #[test]
    fn collection_prepare_confirm_matches_workspace() {
        let prepared = PreparedCollection {
            id: "case-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            message: String::new(),
            stage: "reminder".to_owned(),
        };
        let ws = workspace(vec![case()]);
        assert!(confirm_collection_prepare(&prepared, &case(), &ws));
        let other = PreparedCollection { id: "case-9".to_owned(), ..prepared };
        assert!(!confirm_collection_prepare(&other, &case(), &ws));
    }

    #[test]
    fn collection_revise_requires_current_case() {
        let mut stale = case();
        stale.is_current = false;
        assert!(!can_revise_collection(&stale, &access(true, false)));
        assert!(can_revise_collection(&case(), &access(true, false)));
        assert!(!can_revise_collection(&case(), &access(false, true)));
        let input = build_collection_revise(&case(), &access(true, false), "", "", "Invoice paid in part").unwrap();
        assert_eq!(input.expected_version, 1);
        assert_eq!(input.expected_invoice_version, 3);
        assert_eq!(input.as_of, "2026-02-10");
        assert!(build_collection_revise(&case(), &access(true, false), "", "", "ab").is_err());
    }

    #[test]
    fn collection_revise_confirm_links_parent() {
        let mut revised = case();
        revised.id = "case-2".to_owned();
        revised.parent_case_id = Some("case-1".to_owned());
        revised.revision_number = Some(2);
        let prepared = RevisedCollection {
            id: "case-2".to_owned(),
            root_id: "case-1".to_owned(),
            parent_id: "case-1".to_owned(),
            revision: 2,
            version: 1,
            status: "draft".to_owned(),
            message: String::new(),
            stage: "reminder".to_owned(),
        };
        let ws = workspace(vec![case(), revised.clone()]);
        assert!(confirm_collection_revise(&prepared, &revised, &ws));
        assert!(!confirm_collection_revise(&prepared, &case(), &ws));
    }

    #[test]
    fn collection_decide_gating_matches_server() {
        let draft = case();
        assert!(can_decide_collection(&draft, &access(false, true), Some("reviewer-1"), "approve"));
        assert!(!can_decide_collection(&draft, &access(false, true), Some("preparer-1"), "approve"));
        assert!(!can_decide_collection(&draft, &access(true, false), Some("reviewer-1"), "approve"));
        assert!(!can_decide_collection(&draft, &access(true, false), Some("reviewer-1"), "test-deliver"));
        assert!(can_decide_collection(&draft, &access(true, false), Some("reviewer-1"), "cancel"));
        let mut approved = case();
        approved.status = "approved".to_owned();
        approved.version = 2;
        assert!(can_decide_collection(&approved, &access(true, false), Some("reviewer-1"), "test-deliver"));
        let built = build_collection_decide(&draft, &access(false, true), Some("reviewer-1"), "approve", "Evidence checked").unwrap();
        assert_eq!(built.0, "approve");
        assert!(build_collection_decide(&draft, &access(false, true), Some("reviewer-1"), "approve", "ab").is_err());
    }

    #[test]
    fn collection_decide_confirm_needs_workspace_version() {
        let decided = DecidedCollection {
            id: "case-1".to_owned(),
            status: "approved".to_owned(),
            version: 2,
            adapter: None,
        };
        let mut ws_case = case();
        ws_case.status = "approved".to_owned();
        ws_case.version = 2;
        let ws = workspace(vec![ws_case]);
        assert!(confirm_collection_decide(&decided, &case(), &ws));
        let ws = workspace(vec![case()]);
        assert!(!confirm_collection_decide(&decided, &case(), &ws));
    }

    #[test]
    fn collection_lines_and_forecast_labels() {
        let ws = workspace(vec![case()]);
        let line = held_collection_line(&ws);
        assert!(line.contains("1 overdue invoices"), "{line}");
        assert!(line.contains("1 open cases"), "{line}");
        assert!(uncertain_collection_line("key-9").contains("key-9"));
        assert_eq!(forecast_invoice_label("inv-1", &ws.invoices), "INV-100 (Acme Co)");
        assert_eq!(forecast_invoice_label("inv-9", &ws.invoices), "inv-9");
        let month = CashForecastMonth {
            month: "2026-03".to_owned(),
            movement: "1,000.00".to_owned(),
            closing: "2,000.00".to_owned(),
            invoice_ids: vec!["inv-1".to_owned()],
        };
        let row = forecast_month_row(&month, false);
        assert!(row.contains("2026-03"), "{row}");
        assert!(row.contains("2,000.00"), "{row}");
    }

    #[test]
    fn forecast_pick_drops_when_forecast_missing_or_month_absent() {
        let forecast = CashForecast {
            chart_id: "chart-1".to_owned(),
            as_of: "2026-02-10".to_owned(),
            currency: "THB".to_owned(),
            opening: "0.00".to_owned(),
            basis: "basis".to_owned(),
            months: vec![CashForecastMonth {
                month: "2026-03".to_owned(),
                movement: "1,000.00".to_owned(),
                closing: "2,000.00".to_owned(),
                invoice_ids: Vec::new(),
            }],
            access: access(false, false),
        };
        let picked = Some("2026-03".to_owned());
        assert_eq!(
            live_forecast_pick(&picked, Some(&forecast)).as_deref(),
            Some("2026-03")
        );
        assert_eq!(live_forecast_pick(&picked, None), None);
        let other = Some("2026-04".to_owned());
        assert_eq!(live_forecast_pick(&other, Some(&forecast)), None);
        assert_eq!(live_forecast_pick(&None, Some(&forecast)), None);
    }

    #[test]
    fn collections_tab_round_trips() {
        assert_eq!(finance_tab("collections"), Some(FinanceTab::Collections));
        assert_eq!(FinanceTab::Collections.id(), "collections");
        assert_eq!(FinanceTab::Collections.label(), "Collections");
    }
}
