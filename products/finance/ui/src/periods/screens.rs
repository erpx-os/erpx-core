use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, CreatedPeriod, FinanceError, FinancePort, PeriodCloseResult, PeriodCloseWorkspace,
    PeriodCreateInput, PeriodPage, PeriodRef, period_action, period_create_key,
    period_decision_key, validate_period_cancel, validate_period_create, validate_period_proof,
};

use super::{
    AppPort, CSS, Row, View, accrual_different_user, accrual_same_user, accrual_version,
    ctx_scope, error_line, fail_block, head, join_bits, money, not_found, record_section, view,
};

pub fn period_row(period: &PeriodRef) -> Row {
    let range = format!("{} to {}", period.start_date, period.end_date);
    Row {
        id: period.id.clone(),
        title: if period.name.trim().is_empty() {
            period.id.clone()
        } else {
            period.name.clone()
        },
        sub: join_bits(&[&period.state, &range]),
        amount: range,
    }
}

pub fn period_rows(page: &PeriodPage) -> Vec<Row> {
    page.items.iter().map(period_row).collect()
}

pub fn period_summary(page: &PeriodPage) -> String {
    join_bits(&[
        &format!("{} periods", page.items.len()),
        &format!(
            "{} open",
            page.items.iter().filter(|item| item.state == "open").count()
        ),
        &format!(
            "{} closing",
            page.items
                .iter()
                .filter(|item| item.state == "closing")
                .count()
        ),
        &format!(
            "{} closed",
            page.items
                .iter()
                .filter(|item| item.state == "closed")
                .count()
        ),
    ])
}

pub fn period_write_note(access: &Access) -> Option<String> {
    if access.write {
        None
    } else {
        Some(
            "Your role can view periods but cannot create one or begin a close. That needs the finance.write permission."
                .to_owned(),
        )
    }
}

fn period_close_clear(workspace: &PeriodCloseWorkspace) -> bool {
    workspace.blockers == 0
        && workspace.supplier_bills == 0
        && workspace.supplier_bank == 0
        && workspace.refunds == 0
        && workspace.vat_ready != Some(false)
}

pub fn period_blocker_line(workspace: &PeriodCloseWorkspace) -> String {
    if period_close_clear(workspace) {
        return "Clear — no close blockers in this snapshot. The server re-checks before beginning or closing.".to_owned();
    }
    let mut parts: Vec<String> = Vec::new();
    let readiness = &workspace.readiness;
    if readiness.draft_journals > 0 {
        parts.push(format!("{} draft journals", readiness.draft_journals));
    }
    if readiness.draft_invoices > 0 {
        parts.push(format!("{} draft invoices", readiness.draft_invoices));
    }
    if readiness.unmatched_bank > 0 {
        parts.push(format!("{} unmatched bank rows", readiness.unmatched_bank));
    }
    if readiness.open_manufacturing > 0 {
        parts.push(format!(
            "{} open manufacturing orders",
            readiness.open_manufacturing
        ));
    }
    if readiness.pending_calculations > 0 {
        parts.push(format!(
            "{} pending calculation runs",
            readiness.pending_calculations
        ));
    }
    if workspace.pending_tax > 0 {
        parts.push(format!("{} pending tax reviews", workspace.pending_tax));
    }
    if workspace.pending_source_tasks > 0 {
        parts.push(format!(
            "{} pending source tasks",
            workspace.pending_source_tasks
        ));
    }
    if workspace.supplier_bills > 0 {
        parts.push(format!("{} supplier bills", workspace.supplier_bills));
    }
    if workspace.supplier_bank > 0 {
        parts.push(format!(
            "{} supplier bank instructions",
            workspace.supplier_bank
        ));
    }
    if workspace.refunds > 0 {
        parts.push(format!("{} refunds", workspace.refunds));
    }
    if !workspace.reconciliation_ready {
        parts.push("control reconciliations are not ready".to_owned());
    }
    if workspace.vat_ready == Some(false) {
        parts.push("statutory VAT evidence is not ready".to_owned());
    }
    format!("Blocked by {}.", parts.join(", "))
}

pub fn can_begin_period_close(workspace: &PeriodCloseWorkspace) -> bool {
    workspace.period.state == "open"
        && workspace.access.write
        && period_close_clear(workspace)
}

pub fn period_begin_note(workspace: &PeriodCloseWorkspace) -> Option<String> {
    if can_begin_period_close(workspace) {
        return None;
    }
    if workspace.period.state != "open" {
        return Some("Only an open period can begin close.".to_owned());
    }
    if !workspace.access.write {
        return Some(
            "Your role can view this period but cannot begin its close. Beginning a close needs the finance.write permission."
                .to_owned(),
        );
    }
    Some(format!(
        "{} Resolve these before beginning close.",
        period_blocker_line(workspace)
    ))
}

fn period_close_version(workspace: &PeriodCloseWorkspace) -> Option<i64> {
    accrual_version(workspace.period.close_version)
}

pub fn period_cancel_basis(workspace: &PeriodCloseWorkspace) -> Option<i64> {
    if workspace.period.state != "closing" || !workspace.access.write {
        return None;
    }
    let current = workspace.current_user_id.as_deref();
    let started_by = workspace.period.close_started_by.as_deref().unwrap_or("");
    if !accrual_same_user(current, started_by) && !workspace.access.approve {
        return None;
    }
    period_close_version(workspace)
}

pub fn can_cancel_period_close(workspace: &PeriodCloseWorkspace) -> bool {
    period_cancel_basis(workspace).is_some()
}

pub fn period_cancel_note(workspace: &PeriodCloseWorkspace) -> Option<String> {
    if can_cancel_period_close(workspace) {
        return None;
    }
    if workspace.period.state == "open" {
        return Some("This period is open, so there is no prepared close to cancel.".to_owned());
    }
    if workspace.period.state == "closed" {
        return Some("This period is already closed.".to_owned());
    }
    if workspace.period.state != "closing" {
        return Some("Only a period in closing can have its preparation cancelled.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    let started_by = workspace.period.close_started_by.as_deref().unwrap_or("");
    if !accrual_same_user(current, started_by) && !workspace.access.approve {
        return Some(
            "Only the preparer, or a finance.write holder who also has finance.approve, can cancel this close preparation. The server refuses anyone else."
                .to_owned(),
        );
    }
    if !workspace.access.write {
        return Some(
            "Your role can view this period but cannot cancel its close preparation. Cancelling needs the finance.write permission."
                .to_owned(),
        );
    }
    Some(
        "Only a closing period with a recorded close version can be cancelled here. Refresh the period, then cancel it again."
            .to_owned(),
    )
}

pub fn period_close_basis(workspace: &PeriodCloseWorkspace) -> Option<i64> {
    if workspace.period.state != "closing"
        || !workspace.access.write
        || !workspace.access.approve
        || !period_close_clear(workspace)
    {
        return None;
    }
    let current = workspace.current_user_id.as_deref();
    let started_by = workspace.period.close_started_by.as_deref().unwrap_or("");
    if !accrual_different_user(current, started_by) {
        return None;
    }
    period_close_version(workspace)
}

pub fn can_close_period(workspace: &PeriodCloseWorkspace) -> bool {
    period_close_basis(workspace).is_some()
}

pub fn period_close_note(workspace: &PeriodCloseWorkspace) -> Option<String> {
    if can_close_period(workspace) {
        return None;
    }
    if workspace.period.state == "open" {
        return Some("Begin the close before approving it.".to_owned());
    }
    if workspace.period.state == "closed" {
        return Some("This period is already closed.".to_owned());
    }
    if workspace.period.state != "closing" {
        return Some("Only a period in closing can be closed here.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    let started_by = workspace.period.close_started_by.as_deref().unwrap_or("");
    if accrual_same_user(current, started_by) {
        return Some(
            "A different person than the preparer must approve this close. The server refuses self-approval."
                .to_owned(),
        );
    }
    if !workspace.access.approve {
        return Some(
            "Your role can view this period but cannot approve its close. Closing needs the finance.write and finance.approve permissions."
                .to_owned(),
        );
    }
    if !workspace.access.write {
        return Some(
            "Your role can view this period but cannot approve its close. Closing needs the finance.write permission."
                .to_owned(),
        );
    }
    if !period_close_clear(workspace) {
        return Some(format!(
            "{} Resolve these before approving the close.",
            period_blocker_line(workspace)
        ));
    }
    Some(
        "Only a closing period with a recorded close version can be closed here. Refresh the period, then close it again."
            .to_owned(),
    )
}

pub fn period_reopen_basis(workspace: &PeriodCloseWorkspace) -> Option<i64> {
    if workspace.period.state != "closed"
        || !workspace.access.write
        || !workspace.access.approve
    {
        return None;
    }
    let current = workspace.current_user_id.as_deref();
    let closed_by = workspace.period.closed_by.as_deref().unwrap_or("");
    if !accrual_different_user(current, closed_by) {
        return None;
    }
    period_close_version(workspace)
}

pub fn can_reopen_period(workspace: &PeriodCloseWorkspace) -> bool {
    period_reopen_basis(workspace).is_some()
}

pub fn period_reopen_note(workspace: &PeriodCloseWorkspace) -> Option<String> {
    if can_reopen_period(workspace) {
        return None;
    }
    if workspace.period.state == "open" {
        return Some("This period is open, so it cannot be reopened.".to_owned());
    }
    if workspace.period.state == "closing" {
        return Some("Cancel or close this preparation first; a closing period cannot be reopened.".to_owned());
    }
    if workspace.period.state != "closed" {
        return Some("Only a closed period can be reopened here.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    let closed_by = workspace.period.closed_by.as_deref().unwrap_or("");
    if accrual_same_user(current, closed_by) {
        return Some(
            "A different approver than the person who closed this period must reopen it. The server refuses self-reopening."
                .to_owned(),
        );
    }
    if !workspace.access.approve {
        return Some(
            "Your role can view this period but cannot reopen it. Reopening needs the finance.write and finance.approve permissions."
                .to_owned(),
        );
    }
    if !workspace.access.write {
        return Some(
            "Your role can view this period but cannot reopen it. Reopening needs the finance.write permission."
                .to_owned(),
        );
    }
    Some(
        "Only a closed period with a recorded close version can be reopened here. Refresh the period, then reopen it again."
            .to_owned(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodActionDraft {
    pub period_id: String,
    pub action: String,
    pub expected_version: Option<i64>,
    pub text: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

pub fn build_period_action(
    workspace: &PeriodCloseWorkspace,
    action: &str,
    text: &str,
) -> Result<PeriodActionDraft, String> {
    let action = period_action(action)
        .ok_or_else(|| "Refresh the period, then decide it again.".to_owned())?;
    let period = &workspace.period;
    let refresh = || "Refresh the period, then decide it again.".to_owned();
    let (expected_version, kept) = match action {
        "begin" => {
            if !can_begin_period_close(workspace) {
                return Err(period_begin_note(workspace).unwrap_or_else(refresh));
            }
            (None, String::new())
        }
        "cancel" => {
            let version = period_cancel_basis(workspace)
                .ok_or_else(|| period_cancel_note(workspace).unwrap_or_else(refresh))?;
            validate_period_cancel(version, text)?;
            (Some(version), text.trim().to_owned())
        }
        "close" => {
            let version = period_close_basis(workspace)
                .ok_or_else(|| period_close_note(workspace).unwrap_or_else(refresh))?;
            validate_period_proof(version, text)?;
            (Some(version), text.trim().to_owned())
        }
        _ => {
            let version = period_reopen_basis(workspace)
                .ok_or_else(|| period_reopen_note(workspace).unwrap_or_else(refresh))?;
            validate_period_proof(version, text)?;
            (Some(version), text.trim().to_owned())
        }
    };
    Ok(PeriodActionDraft {
        period_id: period.id.clone(),
        action: action.to_owned(),
        expected_version,
        text: kept,
        name: period.name.clone(),
        start_date: period.start_date.clone(),
        end_date: period.end_date.clone(),
    })
}

pub fn period_action_notice(result: &PeriodCloseResult, draft: &PeriodActionDraft) -> String {
    let verb = match draft.action.as_str() {
        "begin" => "close begun",
        "cancel" => "close preparation cancelled",
        "close" => "closed",
        _ => "reopened",
    };
    format!(
        "Period {} ({} to {}) {} — server confirms state {} (close version {}).",
        draft.name, draft.start_date, draft.end_date, verb, result.state, result.version
    )
}

pub fn confirm_period_action(
    result: &PeriodCloseResult,
    draft: &PeriodActionDraft,
    found: &PeriodCloseWorkspace,
) -> Result<(), String> {
    if result.id != draft.period_id || found.period.id != draft.period_id {
        return Err(
            "Confirmation mismatch: the confirmed action is for a different period.".into(),
        );
    }
    let hash_ok = if result.reconciliation_hash.is_empty() {
        found.period.reconciliation_hash.is_none()
    } else {
        found.period.reconciliation_hash.as_deref() == Some(result.reconciliation_hash.as_str())
    };
    if found.period.state != result.state
        || found.period.close_version != result.version
        || found.period.name != draft.name
        || found.period.start_date != draft.start_date
        || found.period.end_date != draft.end_date
        || !hash_ok
    {
        return Err("Confirmation mismatch: the period differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodCreateDraft {
    pub input: PeriodCreateInput,
}

pub fn build_period_create(
    access: &Access,
    name: &str,
    start_date: &str,
    end_date: &str,
) -> Result<PeriodCreateDraft, String> {
    if let Some(note) = period_write_note(access) {
        return Err(note);
    }
    let input = PeriodCreateInput {
        name: name.trim().to_owned(),
        start_date: start_date.trim().to_owned(),
        end_date: end_date.trim().to_owned(),
    };
    validate_period_create(&input)?;
    Ok(PeriodCreateDraft { input })
}

pub fn period_create_notice(created: &CreatedPeriod, draft: &PeriodCreateDraft) -> String {
    format!(
        "Period {} ({} to {}) created — server confirms state {}.",
        created.name, draft.input.start_date, draft.input.end_date, created.state
    )
}

pub fn confirm_period_create(
    created: &CreatedPeriod,
    draft: &PeriodCreateDraft,
    found: &[PeriodRef],
) -> Result<(), String> {
    let Some(item) = found.iter().find(|item| item.id == created.id) else {
        return Err("Confirmation mismatch: the period was not found on re-read.".into());
    };
    if item.name != created.name
        || item.start_date != created.start_date
        || item.end_date != created.end_date
        || item.state != created.state
        || created.name != draft.input.name.trim()
        || created.start_date != draft.input.start_date.trim()
        || created.end_date != draft.input.end_date.trim()
    {
        return Err("Confirmation mismatch: the period differs.".into());
    }
    Ok(())
}


fn held_period_create_uncertain(
    held: Option<&PreparedPeriodCreate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_period_create_line(held: &PreparedPeriodCreate) -> String {
    format!(
        "Result unknown: this period ({} to {}) may already have been created. Try again resends exactly this period under the same reference, so it cannot create twice. Terms are locked until this resolves — check the periods list, or reload, to see whether it landed before changing anything.",
        held.input.input.start_date, held.input.input.end_date
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedPeriodCreate {
    input: PeriodCreateDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PeriodCreateAttempt {
    key: String,
    input: PeriodCreateDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PeriodCreateReceipt {
    created: CreatedPeriod,
    input: PeriodCreateDraft,
}

#[allow(non_snake_case)]
fn PeriodCreateView(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    if access.write {
        PeriodCreateForm(port, access, done)
    } else {
        match period_write_note(&access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn PeriodCreateForm(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    let mut name_in = use_signal(String::new);
    let mut start_in = use_signal(String::new);
    let mut end_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedPeriodCreate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PeriodCreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PeriodCreateReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_period(&a.input.input, &a.key).await,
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
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(created) => {
                latched_uncertain.set(false);
                receipt.set(Some(PeriodCreateReceipt {
                    created,
                    input: current.input.clone(),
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
                Some(_) => Some(p.list_periods_all().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_period_create_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_period_create_line(held_item)));
            }
            return;
        }
        match build_period_create(
            &access_prepare,
            &name_in.read().clone(),
            &start_in.read().clone(),
            &end_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| period_create_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedPeriodCreate { input, key }));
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
        attempt.set(Some(PeriodCreateAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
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
    let name_now = name_in.read().clone();
    let start_now = start_in.read().clone();
    let end_now = end_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_period_create_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Create a period" }
            p { class: "fin-muted", "A new period starts open. Creating needs finance.write — the server re-checks the name and date range and refuses a duplicate range." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This period was created below. It appears in the periods list above." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-period-create-name", "Period name" }
                input { id: "fin-period-create-name", class: "fin-input", value: "{name_now}", disabled: busy || locked,
                    oninput: move |event| { name_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-period-create-start", "Start date" }
                input { id: "fin-period-create-start", class: "fin-input", value: "{start_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { start_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-period-create-end", "End date" }
                input { id: "fin-period-create-end", class: "fin-input", value: "{end_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { end_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare period" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending period…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared period" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Name" } dd { "{current.input.input.name}" } }
                            div { class: "fin-field", dt { "Range" } dd { "{current.input.input.start_date} to {current.input.input.end_date}" } }
                        }
                        p { class: "fin-muted", "Creating uses the secure reference held for this period. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Creating…" } else { "Create period" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh periods" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_period_create_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this period, so none was created. Try again resends exactly this period under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh periods" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Period created" }
                    p { class: "fin-balance-ok", role: "status", "{period_create_notice(&current_receipt.created, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Name" } dd { "{current_receipt.created.name}" } }
                        div { class: "fin-field", dt { "Range" } dd { "{current_receipt.created.start_date} to {current_receipt.created.end_date}" } }
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.created.state}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the periods list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The period was confirmed, but the periods could not be re-read ({error_line(error)}). Reopen the periods list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_period_create(&current_receipt.created, &current_receipt.input, &found.items) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the new open period appears in the periods list with these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the periods list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn held_period_action_uncertain(
    held: Option<&PreparedPeriodAction>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_period_action_line(held: &PreparedPeriodAction) -> String {
    format!(
        "Result unknown: this period close action ({}) may already have applied. Try again resends exactly this action under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the period, or reload, to see whether it landed before changing anything.",
        held.input.action
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedPeriodAction {
    input: PeriodActionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PeriodActionAttempt {
    key: String,
    input: PeriodActionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PeriodActionReceipt {
    decided: PeriodCloseResult,
    input: PeriodActionDraft,
}

#[allow(non_snake_case)]
fn PeriodActionView(
    port: Arc<dyn FinancePort>,
    workspace: PeriodCloseWorkspace,
    done: Callback<()>,
) -> Element {
    if can_begin_period_close(&workspace)
        || can_cancel_period_close(&workspace)
        || can_close_period(&workspace)
        || can_reopen_period(&workspace)
    {
        PeriodActionForm(port, workspace, done)
    } else {
        let note = period_begin_note(&workspace)
            .or_else(|| period_cancel_note(&workspace))
            .or_else(|| period_close_note(&workspace))
            .or_else(|| period_reopen_note(&workspace));
        match note {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn PeriodActionForm(
    port: Arc<dyn FinancePort>,
    workspace: PeriodCloseWorkspace,
    done: Callback<()>,
) -> Element {
    let period_name = workspace.period.name.clone();
    let period_range = format!(
        "{} to {}",
        workspace.period.start_date, workspace.period.end_date
    );
    let period_id = workspace.period.id.clone();
    let mut text_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedPeriodAction>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PeriodActionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PeriodActionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => {
                    let version = a.input.expected_version.unwrap_or(0);
                    let outcome = match a.input.action.as_str() {
                        "begin" => p.begin_period_close(&a.input.period_id, &a.key).await,
                        "cancel" => {
                            p.cancel_period_close(
                                &a.input.period_id,
                                version,
                                &a.input.text,
                                &a.key,
                            )
                            .await
                        }
                        "close" => {
                            p.close_period(&a.input.period_id, &a.input.text, version, &a.key)
                                .await
                        }
                        _ => {
                            p.reopen_period(&a.input.period_id, &a.input.text, version, &a.key)
                                .await
                        }
                    };
                    Some((a.key.clone(), outcome))
                }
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
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(PeriodActionReceipt {
                    decided,
                    input: current.input.clone(),
                }));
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
    let receipt_period = period_id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let period = receipt_period.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_period_close_workspace(&period).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |action: String| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_period_action_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_period_action_line(held_item)));
            }
            return;
        }
        match build_period_action(&workspace_prepare, &action, &text_in.read().clone()) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| period_decision_key(&input.action, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedPeriodAction { input, key }));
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
        attempt.set(Some(PeriodActionAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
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
    let text_now = text_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_period_action_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let begin_ok = can_begin_period_close(&workspace);
    let cancel_ok = can_cancel_period_close(&workspace);
    let close_ok = can_close_period(&workspace);
    let reopen_ok = can_reopen_period(&workspace);
    let needs_text = cancel_ok || close_ok || reopen_ok;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this period close" }
            p { class: "fin-muted", "Beginning needs finance.write on a clear open period. Cancelling needs finance.write by the preparer, or finance.write plus finance.approve otherwise. Closing and reopening need finance.write plus finance.approve by a different person than the preparer or closer, with review evidence. The server re-checks this and refuses a period that changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This period was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                if needs_text {
                    label { class: "fin-label", r#for: "fin-period-decision-text", "Reason or review evidence" }
                    input { id: "fin-period-decision-text", class: "fin-input", value: "{text_now}", disabled: busy || locked,
                        oninput: move |event| { text_in.set(event.value()); reset_prepared.call(()); } }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if begin_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("begin".to_owned()), "Prepare begin close" }
                        }
                        if cancel_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("cancel".to_owned()), "Prepare cancel" }
                        }
                        if close_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("close".to_owned()), "Prepare close" }
                        }
                        if reopen_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("reopen".to_owned()), "Prepare reopen" }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending decision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Period" } dd { "{period_name} ({period_range})" } }
                            div { class: "fin-field", dt { "Action" } dd { "{current.input.action}" } }
                            if !current.input.text.is_empty() {
                                div { class: "fin-field", dt { "Reason or evidence" } dd { "{current.input.text}" } }
                            }
                            if let Some(version) = current.input.expected_version {
                                div { class: "fin-field", dt { "Current close version" } dd { "{version}" } }
                            }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else { "Decide period close" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh period" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_period_action_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the period is unchanged. Try again resends exactly this decision under the same reference; editing the text discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh period" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{period_action_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.decided.state}" } }
                        div { class: "fin-field", dt { "Close version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Reconciliation hash" } dd { "{period_hash_label(&current_receipt.decided.reconciliation_hash)}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the period…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the period could not be re-read ({error_line(error)}). Reopen the period before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_period_action(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the period record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this period before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn period_hash_label(hash: &str) -> String {
    if hash.is_empty() {
        "—".to_owned()
    } else {
        hash.to_owned()
    }
}

fn period_close_detail(workspace: &PeriodCloseWorkspace) -> Element {
    let period = &workspace.period;
    let readiness = &workspace.readiness;
    let vat_label = match workspace.vat_ready {
        None => "No statutory VAT profile",
        Some(true) => "Ready",
        Some(false) => "Not ready",
    };
    let recon_label = if workspace.reconciliation_ready {
        "Ready"
    } else {
        "Not ready"
    };
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Name" } dd { "{period.name}" } }
            div { class: "fin-field", dt { "Range" } dd { "{period.start_date} to {period.end_date}" } }
            div { class: "fin-field", dt { "State" } dd { "{period.state}" } }
            div { class: "fin-field", dt { "Close version" } dd { "{period.close_version}" } }
            div { class: "fin-field", dt { "Close started by" } dd { "{period.close_started_by.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Closed by" } dd { "{period.closed_by.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Draft journals" } dd { "{readiness.draft_journals}" } }
            div { class: "fin-field", dt { "Draft invoices" } dd { "{readiness.draft_invoices}" } }
            div { class: "fin-field", dt { "Unmatched bank" } dd { "{readiness.unmatched_bank}" } }
            div { class: "fin-field", dt { "Open manufacturing" } dd { "{readiness.open_manufacturing}" } }
            div { class: "fin-field", dt { "Pending calculations" } dd { "{readiness.pending_calculations}" } }
            div { class: "fin-field", dt { "Pending tax" } dd { "{workspace.pending_tax}" } }
            div { class: "fin-field", dt { "Pending source tasks" } dd { "{workspace.pending_source_tasks}" } }
            div { class: "fin-field", dt { "Supplier bills" } dd { "{workspace.supplier_bills}" } }
            div { class: "fin-field", dt { "Supplier bank" } dd { "{workspace.supplier_bank}" } }
            div { class: "fin-field", dt { "Refunds pending" } dd { "{workspace.refunds}" } }
            div { class: "fin-field", dt { "Reconciliations" } dd { "{recon_label}" } }
            div { class: "fin-field", dt { "VAT evidence" } dd { "{vat_label}" } }
            div { class: "fin-field", dt { "Blockers" } dd { "{period_blocker_line(workspace)}" } }
        }
        if !workspace.reconciliations.is_empty() {
            div { class: "fin-rows",
                for item in workspace.reconciliations.clone() {
                    div { key: "recon-{item.account_id}-{item.kind}", class: "fin-row",
                        span {
                            span { class: "fin-row-title", "{item.kind} {item.account_code} · {item.account_name}" }
                            span { class: "fin-row-sub", "{item.chart_name}" }
                        }
                        span { class: "fin-row-amount", "{money(item.difference_minor, &item.currency)}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn Periods(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            PeriodsBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn PeriodsBodyView(port: AppPort, holding_slug: String) -> Element {
    PeriodsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PeriodsBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let list_port = port.clone();
    let list_res = use_resource(move || {
        let p = list_port.clone();
        async move { p.list_periods_all().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let picked_sig = picked;
    let main_port = port.clone();
    let workspace_res = use_resource(move || {
        let p = main_port.clone();
        async move {
            let id = picked_sig.read().clone();
            match id {
                Some(id) if !id.trim().is_empty() => {
                    Some(p.get_period_close_workspace(id.trim()).await)
                }
                _ => None,
            }
        }
    });
    let list_got = list_res.read();
    let (rows, page, list_error) = match view((*list_got).as_ref()) {
        View::Ready(found) => (period_rows(found), Some(found.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let list_waiting = (*list_got).is_none();
    let got = workspace_res.read();
    let (detail, workspace_error) = match (*got).as_ref() {
        Some(Some(Ok(found))) => (Some(found.clone()), None),
        Some(Some(Err(err))) => (None, Some(err.clone())),
        _ => (None, None),
    };
    let workspace_waiting = picked.read().is_some() && (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut list = list_res;
        list.restart();
        let mut work = workspace_res;
        work.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut list = list_res;
        list.restart();
        let mut work = workspace_res;
        work.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Periods", &holding_slug)}
            section { class: "fin-card", aria_label: "Periods",
                h2 { class: "fin-h2", "Periods" }
                if list_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &list_error {
                    {fail_block(err, retry)}
                }
                if let Some(found) = &page {
                    p { class: "fin-muted", "{period_summary(found)}" }
                }
                if !list_waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No periods yet" }
                        p { class: "fin-muted", "Create the first accounting period below; it starts open." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if want.is_some() {
                section { class: "fin-card", aria_label: "Period close",
                    if workspace_waiting {
                        p { class: "fin-muted", "Loading…" }
                    }
                    if let Some(err) = &workspace_error {
                        {fail_block(err, retry)}
                    }
                    if let Some(found) = &detail {
                        h2 { class: "fin-h2", "Period {found.period.name}" }
                        div { {period_close_detail(found)} }
                        {PeriodActionView(port.clone(), found.clone(), done)}
                    }
                    if !workspace_waiting && workspace_error.is_none() && detail.is_none() {
                        {not_found("Period not found")}
                    }
                }
            }
            if let Some(found) = &page {
                section { class: "fin-card", aria_label: "New period",
                    h2 { class: "fin-h2", "New period" }
                    {PeriodCreateView(port.clone(), found.access.clone(), done)}
                }
            }
        }
    }
}

pub fn period_close_record_workspace<'a>(
    workspace: &'a PeriodCloseWorkspace,
    id: &str,
) -> Option<&'a PeriodCloseWorkspace> {
    if workspace.access.read && workspace.period.id == id.trim() {
        Some(workspace)
    } else {
        None
    }
}

#[allow(non_snake_case)]
pub fn PeriodCloseRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, id.trim());
    rsx! {
        div { key: "{scope}",
            PeriodCloseRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn PeriodCloseRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    PeriodCloseRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn PeriodCloseRecordBody(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let trimmed = id.trim().to_owned();
    let first = port.clone();
    let want = trimmed.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_period_close_workspace(&want).await.map(Some)
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Period close", &holding_slug)}
            section { class: "fin-card", aria_label: "Period close record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(workspace)) => match period_close_record_workspace(workspace, &trimmed) {
                        Some(workspace) => rsx! {
                            div { key: "{workspace.period.id}",
                                h2 { class: "fin-h2", "Period {workspace.period.name}" }
                                div { {period_close_detail(workspace)} }
                                {PeriodActionView(port.clone(), workspace.clone(), refreshed)}
                            }
                        },
                        None => not_found("Period not found"),
                    },
                    View::Ready(None) => not_found("Period not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PeriodCloseRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Period close", &holding_slug)}
                section { class: "fin-card", aria_label: "Period close record",
                    {not_found("Period not found")}
                }
            }
        }
    } else {
        PeriodCloseRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn PeriodCloseRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    PeriodCloseRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn PeriodCloseRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Period close", &holding_slug)}
                section { class: "fin-card", aria_label: "Period close record",
                    {not_found("Period not found")}
                }
            }
        }
    } else {
        PeriodCloseRecordPane(port, holding_slug, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_access() -> Access {
        Access {
            read: true,
            write: true,
            approve: true,
            pay: true,
            role: Some("accountant".to_owned()),
        }
    }

    fn viewer_access() -> Access {
        Access {
            read: true,
            write: false,
            approve: false,
            pay: false,
            role: Some("viewer".to_owned()),
        }
    }

    fn period_workspace(
        state: &str,
        access: Access,
        current: Option<&str>,
        close_version: i64,
        started_by: Option<&str>,
        closed_by: Option<&str>,
    ) -> PeriodCloseWorkspace {
        PeriodCloseWorkspace {
            period: crate::port::PeriodClosePeriod {
                id: "period-1".to_owned(),
                name: "April 2026".to_owned(),
                start_date: "2026-04-01".to_owned(),
                end_date: "2026-04-30".to_owned(),
                state: state.to_owned(),
                close_version,
                close_started_by: started_by.map(str::to_owned),
                closed_by: closed_by.map(str::to_owned),
                reconciliation_hash: if state == "open" {
                    None
                } else {
                    Some("hash-1".to_owned())
                },
            },
            readiness: crate::port::PeriodCloseReadiness::default(),
            pending_tax: 0,
            pending_source_tasks: 0,
            supplier_bills: 0,
            supplier_bank: 0,
            refunds: 0,
            reconciliations: Vec::new(),
            vat_ready: None,
            reconciliation_ready: true,
            blockers: 0,
            access,
            current_user_id: current.map(str::to_owned),
        }
    }

    #[test]
    fn period_gates_mirror_server_predicates() {
        let open = period_workspace("open", full_access(), Some("user-1"), 0, None, None);
        assert!(can_begin_period_close(&open));
        assert!(period_begin_note(&open).is_none());
        let begin = build_period_action(&open, "begin", "").expect("begin draft");
        assert_eq!(begin.action, "begin");
        assert_eq!(begin.expected_version, None);
        let viewer_open =
            period_workspace("open", viewer_access(), Some("user-1"), 0, None, None);
        assert!(!can_begin_period_close(&viewer_open));
        assert!(
            period_begin_note(&viewer_open)
                .expect("note")
                .contains("finance.write")
        );
        let mut blocked = open.clone();
        blocked.readiness.draft_journals = 2;
        blocked.blockers = 2;
        assert!(!can_begin_period_close(&blocked));
        assert!(period_blocker_line(&blocked).contains("2 draft journals"));
        assert!(build_period_action(&blocked, "begin", "").is_err());

        let closing = period_workspace(
            "closing",
            full_access(),
            Some("preparer-1"),
            1,
            Some("preparer-1"),
            None,
        );
        assert!(can_cancel_period_close(&closing));
        assert!(!can_close_period(&closing));
        assert!(
            period_close_note(&closing)
                .expect("note")
                .contains("different person")
        );
        let cancel = build_period_action(&closing, "cancel", "  Preparation was premature  ")
            .expect("cancel draft");
        assert_eq!(cancel.expected_version, Some(1));
        assert_eq!(cancel.text, "Preparation was premature");
        assert!(build_period_action(&closing, "cancel", "ab").is_err());

        let approver = period_workspace(
            "closing",
            full_access(),
            Some("reviewer-1"),
            1,
            Some("preparer-1"),
            None,
        );
        assert!(can_close_period(&approver));
        assert!(can_cancel_period_close(&approver));
        let close = build_period_action(&approver, "close", "Reviewed ledgers now").expect("close");
        assert_eq!(close.expected_version, Some(1));
        assert!(build_period_action(&approver, "close", "   ").is_err());
        let write_only = Access {
            read: true,
            write: true,
            approve: false,
            pay: false,
            role: Some("accountant".to_owned()),
        };
        let writer = period_workspace(
            "closing",
            write_only.clone(),
            Some("reviewer-1"),
            1,
            Some("preparer-1"),
            None,
        );
        assert!(!can_close_period(&writer));
        assert!(!can_cancel_period_close(&writer));
        assert!(
            period_close_note(&writer)
                .expect("note")
                .contains("finance.approve")
        );

        let closed_self = period_workspace(
            "closed",
            full_access(),
            Some("closer-1"),
            2,
            Some("preparer-1"),
            Some("closer-1"),
        );
        assert!(!can_reopen_period(&closed_self));
        let closed_other = period_workspace(
            "closed",
            full_access(),
            Some("reviewer-1"),
            2,
            Some("preparer-1"),
            Some("closer-1"),
        );
        assert!(can_reopen_period(&closed_other));
        let reopen = build_period_action(&closed_other, "reopen", "Evidence changed now")
            .expect("reopen draft");
        assert_eq!(reopen.expected_version, Some(2));
    }

    #[test]
    fn period_close_record_requires_exact_authorized_match() {
        let open = period_workspace("open", viewer_access(), Some("user-1"), 0, None, None);
        assert!(period_close_record_workspace(&open, "period-1").is_some());
        assert!(period_close_record_workspace(&open, " period-1 ").is_some());
        assert!(period_close_record_workspace(&open, "period-2").is_none());
        assert!(period_close_record_workspace(&open, "PERIOD-1").is_none());
        assert!(period_close_record_workspace(&open, "").is_none());
        assert!(period_close_record_workspace(&open, "   ").is_none());
        let unauthorized =
            period_workspace("open", Access::none(), Some("user-1"), 0, None, None);
        assert!(period_close_record_workspace(&unauthorized, "period-1").is_none());
    }
}
