use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, ChartRef, DecidedYearClosing, FinanceError, FinancePort, PeriodRef,
    PreparedYearClosing, YearClosing, YearClosingAccount, YearClosingPrepareInput,
    YearClosingWorkspace, validate_year_closing_decision, validate_year_closing_prepare,
    year_action, year_closing_decision_key, year_closing_prepare_key,
};

use super::{
    AppPort, CSS, Row, View, accrual_different_user, accrual_same_user, accrual_version,
    ctx_scope, error_line, fail_block, head, join_bits, money, not_found, view,
};

pub fn year_row(closing: &YearClosing, currency: &str) -> Row {
    Row {
        id: closing.id.clone(),
        title: format!("{} to {}", closing.start_date, closing.end_date),
        sub: join_bits(&[&closing.status, &closing.reason]),
        amount: money(closing.profit_minor, currency),
    }
}

pub fn year_rows(workspace: &YearClosingWorkspace, currency: &str) -> Vec<Row> {
    workspace
        .closings
        .iter()
        .map(|item| year_row(item, currency))
        .collect()
}

pub fn year_summary(workspace: &YearClosingWorkspace) -> String {
    join_bits(&[
        &format!("{} closings", workspace.closings.len()),
        &format!(
            "{} draft",
            workspace
                .closings
                .iter()
                .filter(|item| item.status == "draft")
                .count()
        ),
        &format!(
            "{} posted",
            workspace
                .closings
                .iter()
                .filter(|item| item.status == "posted")
                .count()
        ),
    ])
}

pub fn year_account_label(workspace: &YearClosingWorkspace, account_id: &str) -> String {
    workspace
        .accounts
        .iter()
        .find(|account| account.id == account_id)
        .map(|account| join_bits(&[&account.code, &account.name]))
        .unwrap_or_else(|| account_id.to_owned())
}

pub fn year_retained_accounts<'a>(
    workspace: &'a YearClosingWorkspace,
) -> Vec<&'a YearClosingAccount> {
    workspace
        .accounts
        .iter()
        .filter(|account| account.category == "equity" && account.status == "active")
        .collect()
}

pub fn year_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view fiscal closings but cannot prepare one. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn year_decide_basis(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    action: &str,
) -> Option<i64> {
    let action = year_action(action)?;
    if closing.status != "draft" {
        return None;
    }
    let current = workspace.current_user_id.as_deref();
    let permitted = match action {
        "post" | "reject" => {
            workspace.access.approve && accrual_different_user(current, &closing.prepared_by)
        }
        _ => {
            workspace.access.write
                && (accrual_same_user(current, &closing.prepared_by) || workspace.access.approve)
        }
    };
    if !permitted {
        return None;
    }
    accrual_version(closing.version)
}

pub fn can_decide_year(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    action: &str,
) -> bool {
    year_decide_basis(closing, workspace, action).is_some()
}

pub fn year_decide_note(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    action: &str,
) -> Option<String> {
    if can_decide_year(closing, workspace, action) {
        return None;
    }
    let label = match year_action(action) {
        Some("post") => "post",
        Some("reject") => "reject",
        _ => "cancel",
    };
    if closing.status == "posted" {
        return Some("This fiscal closing is already posted.".to_owned());
    }
    if closing.status == "rejected" {
        return Some("This fiscal closing was rejected and is closed.".to_owned());
    }
    if closing.status == "cancelled" {
        return Some("This fiscal closing was cancelled and is closed.".to_owned());
    }
    if closing.status != "draft" {
        return Some("Only a draft fiscal closing can be decided here.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    if label != "cancel" && accrual_same_user(current, &closing.prepared_by) {
        return Some(
            "Only a reviewer other than the preparer can post or reject this fiscal closing. The server refuses self-approval."
                .to_owned(),
        );
    }
    if label == "cancel"
        && !accrual_same_user(current, &closing.prepared_by)
        && !workspace.access.approve
    {
        return Some(
            "Your role can view this fiscal closing but cannot cancel it. Cancelling another preparer's closing needs the finance.write and finance.approve permissions."
                .to_owned(),
        );
    }
    if label != "cancel" && !workspace.access.approve {
        return Some(
            "Your role can view this fiscal closing but cannot decide it. Posting or rejecting needs the finance.approve permission."
                .to_owned(),
        );
    }
    if label == "cancel" && !workspace.access.write {
        return Some(
            "Your role can view this fiscal closing but cannot cancel it. Cancelling needs the finance.write permission."
                .to_owned(),
        );
    }
    Some(
        "Only a draft fiscal closing with a recorded version can be decided here. Refresh the closings, then decide it again."
            .to_owned(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearDecisionDraft {
    pub closing_id: String,
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
    pub start_date: String,
    pub end_date: String,
    pub profit_minor: i64,
}

pub fn build_year_decision(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    action: &str,
    reason: &str,
) -> Result<YearDecisionDraft, String> {
    let action = year_action(action)
        .ok_or_else(|| "Refresh the fiscal closing, then decide it again.".to_owned())?;
    if !can_decide_year(closing, workspace, action) {
        return Err(year_decide_note(closing, workspace, action)
            .unwrap_or_else(|| "Refresh the fiscal closing, then decide it again.".to_owned()));
    }
    let version = year_decide_basis(closing, workspace, action)
        .ok_or_else(|| "Refresh the fiscal closing, then decide it again.".to_owned())?;
    validate_year_closing_decision(version, reason)?;
    Ok(YearDecisionDraft {
        closing_id: closing.id.clone(),
        expected_version: version,
        action: action.to_owned(),
        reason: reason.trim().to_owned(),
        start_date: closing.start_date.clone(),
        end_date: closing.end_date.clone(),
        profit_minor: closing.profit_minor,
    })
}

pub fn year_decision_notice(decided: &DecidedYearClosing, draft: &YearDecisionDraft) -> String {
    format!(
        "Fiscal closing {} to {} {} — server confirms status {} (version {}).",
        draft.start_date, draft.end_date, draft.action, decided.status, decided.version
    )
}

pub fn confirm_year_decision(
    decided: &DecidedYearClosing,
    draft: &YearDecisionDraft,
    found: &YearClosingWorkspace,
) -> Result<(), String> {
    if decided.id != draft.closing_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different fiscal closing."
                .into(),
        );
    }
    let Some(item) = found
        .closings
        .iter()
        .find(|item| item.id == draft.closing_id)
    else {
        return Err("Confirmation mismatch: the fiscal closing was not found on re-read.".into());
    };
    if item.status != decided.status
        || item.version != decided.version
        || item.journal_id != decided.journal_id
        || item.profit_minor != decided.profit_minor
        || item.start_date != draft.start_date
        || item.end_date != draft.end_date
    {
        return Err("Confirmation mismatch: the fiscal closing differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearPrepareDraft {
    pub input: YearClosingPrepareInput,
}

pub fn build_year_prepare(
    workspace: &YearClosingWorkspace,
    chart_id: &str,
    period_id: &str,
    retained_earnings_account_id: &str,
    start_date: &str,
    end_date: &str,
    reason: &str,
) -> Result<YearPrepareDraft, String> {
    if let Some(note) = year_write_note(&workspace.access) {
        return Err(note);
    }
    if chart_id.trim().is_empty() {
        return Err("Choose the chart.".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose the period.".into());
    }
    let account_id = retained_earnings_account_id.trim();
    if account_id.is_empty() {
        return Err("Choose the retained earnings account.".into());
    }
    if !year_retained_accounts(workspace)
        .iter()
        .any(|account| account.id == account_id)
    {
        return Err("Choose an active equity account from this chart as retained earnings.".into());
    }
    let input = YearClosingPrepareInput {
        chart_id: chart_id.trim().to_owned(),
        start_date: start_date.trim().to_owned(),
        end_date: end_date.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        retained_earnings_account_id: account_id.to_owned(),
        reason: reason.trim().to_owned(),
    };
    validate_year_closing_prepare(&input)?;
    Ok(YearPrepareDraft { input })
}

pub fn year_prepare_notice(prepared: &PreparedYearClosing, draft: &YearPrepareDraft) -> String {
    format!(
        "Fiscal closing {} to {} prepared — server confirms status {} (version {}), profit {}.",
        draft.input.start_date,
        draft.input.end_date,
        prepared.status,
        prepared.version,
        money(prepared.profit_minor, "")
    )
}

pub fn confirm_year_prepare(
    prepared: &PreparedYearClosing,
    draft: &YearPrepareDraft,
    found: &YearClosingWorkspace,
) -> Result<(), String> {
    let Some(item) = found.closings.iter().find(|item| item.id == prepared.id) else {
        return Err("Confirmation mismatch: the fiscal closing was not found on re-read.".into());
    };
    if item.status != prepared.status
        || item.version != prepared.version
        || item.profit_minor != prepared.profit_minor
        || item.chart_id != draft.input.chart_id.trim()
        || item.start_date != draft.input.start_date.trim()
        || item.end_date != draft.input.end_date.trim()
        || item.period_id != draft.input.period_id.trim()
        || item.retained_earnings_account_id != draft.input.retained_earnings_account_id.trim()
    {
        return Err("Confirmation mismatch: the fiscal closing differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedYearPrepare {
    input: YearPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct YearPrepareAttempt {
    key: String,
    input: YearPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct YearPrepareReceipt {
    prepared: PreparedYearClosing,
    input: YearPrepareDraft,
}

fn held_year_prepare_uncertain(
    held: Option<&PreparedYearPrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_year_prepare_line(held: &PreparedYearPrepare) -> String {
    format!(
        "Result unknown: this fiscal closing ({} to {}) may already have been prepared. Try again resends exactly this closing under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the closings list, or reload, to see whether it landed before changing anything.",
        held.input.input.start_date, held.input.input.end_date
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedYearDecision {
    input: YearDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct YearDecisionAttempt {
    key: String,
    input: YearDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct YearDecisionReceipt {
    decided: DecidedYearClosing,
    input: YearDecisionDraft,
}

fn held_year_decision_uncertain(
    held: Option<&PreparedYearDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_year_decision_line(held: &PreparedYearDecision) -> String {
    format!(
        "Result unknown: this fiscal closing decision ({}) may already have applied. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the closings list, or reload, to see whether it landed before changing anything.",
        held.input.action
    )
}


pub(super) fn YearPrepareView(
    port: Arc<dyn FinancePort>,
    workspace: YearClosingWorkspace,
    chart_id: String,
    periods: Vec<PeriodRef>,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        YearPrepareForm(port, workspace, chart_id, periods, done)
    } else {
        match year_write_note(&workspace.access) {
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
fn YearPrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: YearClosingWorkspace,
    chart_id: String,
    periods: Vec<PeriodRef>,
    done: Callback<()>,
) -> Element {
    let retained = year_retained_accounts(&workspace)
        .iter()
        .map(|account| (*account).clone())
        .collect::<Vec<YearClosingAccount>>();
    let mut period_in = use_signal(String::new);
    let mut account_in = use_signal(String::new);
    let mut start_in = use_signal(String::new);
    let mut end_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedYearPrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<YearPrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<YearPrepareReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_year_closing(&a.input.input, &a.key).await,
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
            Ok(prepared_item) => {
                latched_uncertain.set(false);
                receipt.set(Some(YearPrepareReceipt {
                    prepared: prepared_item,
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
    let receipt_chart = chart_id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let chart = receipt_chart.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_year_closing_workspace(&chart).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let chart_prepare = chart_id.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_year_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_year_prepare_line(held_item)));
            }
            return;
        }
        match build_year_prepare(
            &workspace_prepare,
            &chart_prepare,
            &period_in.read().clone(),
            &account_in.read().clone(),
            &start_in.read().clone(),
            &end_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| year_closing_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedYearPrepare { input, key }));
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
        attempt.set(Some(YearPrepareAttempt {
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
    let period_now = period_in.read().clone();
    let account_now = account_in.read().clone();
    let start_now = start_in.read().clone();
    let end_now = end_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_year_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare a fiscal closing" }
            p { class: "fin-muted", "Preparing snapshots this chart's profit for the chosen period range as a draft. It requires finance.write — the server re-checks the chart, period, retained earnings account and range. A different reviewer posts it afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This fiscal closing was prepared below. It appears in the list above as a draft." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-year-period", "Period" }
                select { id: "fin-year-period", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                    onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose a period" }
                    for period in periods.clone() {
                        option { key: "period-{period.id}", value: "{period.id}", "{period.start_date} to {period.end_date}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-year-account", "Retained earnings account" }
                select { id: "fin-year-account", class: "fin-select", value: "{account_now}", disabled: busy || locked,
                    onchange: move |event| { account_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose an equity account" }
                    for account in retained.clone() {
                        option { key: "retained-{account.id}", value: "{account.id}", "{account.code} · {account.name}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-year-start", "Start date" }
                input { id: "fin-year-start", class: "fin-input", value: "{start_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { start_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-year-end", "End date" }
                input { id: "fin-year-end", class: "fin-input", value: "{end_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { end_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-year-reason", "Reason" }
                input { id: "fin-year-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if retained.is_empty() {
                    p { class: "fin-muted", "No active equity account is available on this chart, so no closing can be prepared yet." }
                }
                if periods.is_empty() {
                    p { class: "fin-muted", "No periods are available, so no closing can be prepared yet." }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare closing" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending fiscal closing…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared fiscal closing" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Period range" } dd { "{current.input.input.start_date} to {current.input.input.end_date}" } }
                            div { class: "fin-field", dt { "Retained earnings" } dd { "{year_account_label(&workspace, &current.input.input.retained_earnings_account_id)}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this closing. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare fiscal closing" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh closings" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_year_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this closing, so none was prepared. Try again resends exactly this closing under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh closings" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Fiscal closing prepared" }
                    p { class: "fin-balance-ok", role: "status", "{year_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.prepared.version}" } }
                        div { class: "fin-field", dt { "Profit" } dd { "{money(current_receipt.prepared.profit_minor, \"\")}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the closings list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The closing was confirmed, but the closings could not be re-read ({error_line(error)}). Reopen the closings list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_year_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the prepared draft appears in the closings list with these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the closings list before doing anything else with it." }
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

pub(super) fn YearDecisionView(
    port: Arc<dyn FinancePort>,
    closing: YearClosing,
    workspace: YearClosingWorkspace,
    chart_id: String,
    done: Callback<()>,
) -> Element {
    if can_decide_year(&closing, &workspace, "post")
        || can_decide_year(&closing, &workspace, "reject")
        || can_decide_year(&closing, &workspace, "cancel")
    {
        YearDecisionForm(port, closing, workspace, chart_id, done)
    } else {
        let note = year_decide_note(&closing, &workspace, "post")
            .or_else(|| year_decide_note(&closing, &workspace, "cancel"));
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
fn YearDecisionForm(
    port: Arc<dyn FinancePort>,
    closing: YearClosing,
    workspace: YearClosingWorkspace,
    chart_id: String,
    done: Callback<()>,
) -> Element {
    let closing_range = format!("{} to {}", closing.start_date, closing.end_date);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedYearDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<YearDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<YearDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_year_closing(
                        &a.input.closing_id,
                        &a.input.action,
                        a.input.expected_version,
                        &a.input.reason,
                        &a.key,
                    )
                    .await,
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
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(YearDecisionReceipt {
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
    let receipt_chart = chart_id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let chart = receipt_chart.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_year_closing_workspace(&chart).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let closing_prepare = closing.clone();
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |action: String| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_year_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_year_decision_line(held_item)));
            }
            return;
        }
        match build_year_decision(
            &closing_prepare,
            &workspace_prepare,
            &action,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| year_closing_decision_key(&input.action, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedYearDecision { input, key }));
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
        attempt.set(Some(YearDecisionAttempt {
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
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_year_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let post_ok = can_decide_year(&closing, &workspace, "post");
    let reject_ok = can_decide_year(&closing, &workspace, "reject");
    let cancel_ok = can_decide_year(&closing, &workspace, "cancel");
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this fiscal closing" }
            p { class: "fin-muted", "Posting or rejecting needs finance.approve by a reviewer other than the preparer; cancelling needs finance.write by the preparer, or finance.write plus finance.approve otherwise. The server re-checks this and refuses a closing that changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This closing was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-year-decision-reason", "Decision reason" }
                input { id: "fin-year-decision-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if post_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("post".to_owned()), "Prepare post" }
                        }
                        if reject_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("reject".to_owned()), "Prepare reject" }
                        }
                        if cancel_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("cancel".to_owned()), "Prepare cancel" }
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
                            div { class: "fin-field", dt { "Closing" } dd { "{closing_range}" } }
                            div { class: "fin-field", dt { "Decision" } dd { "{current.input.action}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else { "Decide fiscal closing" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh closings" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_year_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the closing is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh closings" }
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
                    p { class: "fin-balance-ok", role: "status", "{year_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Journal" } dd { "{current_receipt.decided.journal_id.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the closings list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the closings could not be re-read ({error_line(error)}). Reopen the closings list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_year_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the closing record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this closing before doing anything else with it." }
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

pub(super) fn year_closing_detail(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    currency: &str,
) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Period range" } dd { "{closing.start_date} to {closing.end_date}" } }
            div { class: "fin-field", dt { "Profit" } dd { "{money(closing.profit_minor, currency)}" } }
            div { class: "fin-field", dt { "Retained earnings" } dd { "{year_account_label(workspace, &closing.retained_earnings_account_id)}" } }
            div { class: "fin-field", dt { "Status" } dd { "{closing.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{closing.version}" } }
            div { class: "fin-field", dt { "Prepared by" } dd { "{closing.prepared_by}" } }
            div { class: "fin-field", dt { "Reviewed by" } dd { "{closing.reviewed_by.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Journal" } dd { "{closing.journal_id.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Reason" } dd { "{closing.reason}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn YearClosings(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            YearClosingsBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn YearClosingsBodyView(port: AppPort, holding_slug: String) -> Element {
    YearClosingsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn YearClosingsBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let refs_port = port.clone();
    let refs_res = use_resource(move || {
        let p = refs_port.clone();
        async move {
            let charts = p.list_charts().await?;
            let periods = p.list_periods().await?;
            Ok::<(Vec<ChartRef>, Vec<PeriodRef>), FinanceError>((charts, periods))
        }
    });
    let mut chart_in = use_signal(String::new);
    let mut picked = use_signal(|| None::<String>);
    let main_port = port.clone();
    let chart_sig = chart_in;
    let workspace_res = use_resource(move || {
        let p = main_port.clone();
        async move {
            let chart = chart_sig.read().clone();
            if chart.trim().is_empty() {
                return Ok::<Option<YearClosingWorkspace>, FinanceError>(None);
            }
            p.get_year_closing_workspace(chart.trim()).await.map(Some)
        }
    });
    let refs_got = refs_res.read();
    let (charts, periods, refs_error) = match view((*refs_got).as_ref()) {
        View::Ready((charts, periods)) => (charts.clone(), periods.clone(), None),
        View::Fail(err) => (Vec::new(), Vec::new(), Some(err.clone())),
        View::Wait => (Vec::new(), Vec::new(), None),
    };
    let refs_waiting = (*refs_got).is_none();
    let chart_now = chart_in.read().clone();
    let currency = charts
        .iter()
        .find(|chart| chart.id == chart_now)
        .map(|chart| chart.base_currency.clone())
        .unwrap_or_default();
    let got = workspace_res.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(Some(page)) => (year_rows(page, &currency), Some(page.clone()), None),
        View::Ready(None) => (Vec::new(), None, None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
        let mut refs = refs_res;
        refs.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let have_chart = !chart_now.trim().is_empty();
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Fiscal year closings", &holding_slug)}
            section { class: "fin-card", aria_label: "Fiscal closings",
                h2 { class: "fin-h2", "Fiscal year closings" }
                if refs_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &refs_error {
                    {fail_block(err, retry)}
                }
                if !refs_waiting && refs_error.is_none() && charts.is_empty() {
                    p { class: "fin-muted", "No charts are available, so no fiscal closing can be shown yet." }
                }
                if !charts.is_empty() {
                    label { class: "fin-label", r#for: "fin-year-chart", "Chart" }
                    select { id: "fin-year-chart", class: "fin-select", value: "{chart_now}",
                        onchange: move |event| { chart_in.set(event.value()); picked.set(None); },
                        option { value: "", "Choose a chart" }
                        for chart in charts.clone() {
                            option { key: "chart-{chart.id}", value: "{chart.id}", "{chart.name} ({chart.base_currency})" }
                        }
                    }
                }
                if have_chart && waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{year_summary(page)}" }
                }
                if have_chart && !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No fiscal closings yet" }
                        p { class: "fin-muted", "Prepared closings for this chart will appear here as soon as one is prepared." }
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
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Fiscal closing",
                    match &data {
                        Some(page) => {
                            let found = page.closings.iter().find(|item| &item.id == id);
                            rsx! {
                                match found {
                                    Some(item) => {
                                        rsx! {
                                            h2 { class: "fin-h2", "Fiscal closing {item.start_date} to {item.end_date}" }
                                            div { {year_closing_detail(item, page, &currency)} }
                                            {YearDecisionView(port.clone(), item.clone(), page.clone(), chart_now.clone(), done)}
                                        }
                                    },
                                    None => not_found("Fiscal closing not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if have_chart && error.is_none() && !waiting {
                                {not_found("Fiscal closing not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New fiscal closing",
                    h2 { class: "fin-h2", "New fiscal closing" }
                    {YearPrepareView(port.clone(), page.clone(), chart_now.clone(), periods.clone(), done)}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::{FinanceTab, finance_tab};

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

    fn year_closing(status: &str, version: i64, prepared_by: &str) -> YearClosing {
        YearClosing {
            id: "closing-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            start_date: "2026-04-01".to_owned(),
            end_date: "2027-03-31".to_owned(),
            period_id: "period-1".to_owned(),
            retained_earnings_account_id: "account-1".to_owned(),
            profit_minor: 12500,
            status: status.to_owned(),
            journal_id: None,
            reason: "Close the fiscal year now".to_owned(),
            prepared_by: prepared_by.to_owned(),
            reviewed_by: None,
            version,
        }
    }

    fn year_workspace(
        closing: YearClosing,
        access: Access,
        current: Option<&str>,
    ) -> YearClosingWorkspace {
        YearClosingWorkspace {
            closings: vec![closing],
            accounts: vec![
                YearClosingAccount {
                    id: "account-1".to_owned(),
                    code: "3200".to_owned(),
                    name: "Retained earnings".to_owned(),
                    category: "equity".to_owned(),
                    status: "active".to_owned(),
                },
                YearClosingAccount {
                    id: "account-2".to_owned(),
                    code: "4000".to_owned(),
                    name: "Revenue".to_owned(),
                    category: "revenue".to_owned(),
                    status: "active".to_owned(),
                },
                YearClosingAccount {
                    id: "account-3".to_owned(),
                    code: "3900".to_owned(),
                    name: "Old equity".to_owned(),
                    category: "equity".to_owned(),
                    status: "inactive".to_owned(),
                },
            ],
            access,
            current_user_id: current.map(str::to_owned),
        }
    }

    #[test]
    fn year_rows_summary_accounts_and_tab() {
        let closing = year_closing("draft", 1, "user-1");
        let workspace = year_workspace(closing.clone(), full_access(), Some("user-2"));
        let row = year_row(&closing, "THB");
        assert_eq!(row.title, "2026-04-01 to 2027-03-31");
        assert_eq!(row.amount, "125.00 THB");
        assert!(row.sub.contains("draft"));
        assert_eq!(year_rows(&workspace, "THB").len(), 1);
        let summary = year_summary(&workspace);
        assert!(summary.contains("1 closings"), "{summary}");
        assert!(summary.contains("1 draft"), "{summary}");
        assert!(summary.contains("0 posted"), "{summary}");
        assert_eq!(
            year_account_label(&workspace, "account-1"),
            "3200 · Retained earnings"
        );
        assert_eq!(year_retained_accounts(&workspace).len(), 1);
        assert_eq!(year_retained_accounts(&workspace)[0].id, "account-1");
        assert_eq!(finance_tab("year-closings"), Some(FinanceTab::YearClosings));
        assert_eq!(FinanceTab::YearClosings.id(), "year-closings");
        assert_eq!(FinanceTab::YearClosings.label(), "Fiscal closings");
    }

    #[test]
    fn year_decide_gating_matches_server_permissions() {
        let closing = year_closing("draft", 1, "user-1");
        let reviewer = year_workspace(closing.clone(), full_access(), Some("user-2"));
        assert!(can_decide_year(&closing, &reviewer, "post"));
        assert!(can_decide_year(&closing, &reviewer, "reject"));
        assert!(can_decide_year(&closing, &reviewer, "cancel"));
        assert_eq!(year_decide_note(&closing, &reviewer, "post"), None);
        let preparer = year_workspace(closing.clone(), full_access(), Some("user-1"));
        assert!(!can_decide_year(&closing, &preparer, "post"));
        assert!(!can_decide_year(&closing, &preparer, "reject"));
        assert!(can_decide_year(&closing, &preparer, "cancel"));
        assert!(
            year_decide_note(&closing, &preparer, "post")
                .expect("self note")
                .contains("other than the preparer")
        );
        let viewer = year_workspace(closing.clone(), viewer_access(), Some("user-2"));
        assert!(!can_decide_year(&closing, &viewer, "post"));
        assert!(!can_decide_year(&closing, &viewer, "cancel"));
        assert!(
            year_decide_note(&closing, &viewer, "post")
                .expect("approve note")
                .contains("finance.approve")
        );
        let approve_only = Access {
            read: true,
            write: false,
            approve: true,
            pay: false,
            role: Some("reviewer".to_owned()),
        };
        let approver_only = year_workspace(closing.clone(), approve_only, Some("user-2"));
        assert!(can_decide_year(&closing, &approver_only, "post"));
        assert!(!can_decide_year(&closing, &approver_only, "cancel"));
        let write_only = Access {
            read: true,
            write: true,
            approve: false,
            pay: false,
            role: Some("accountant".to_owned()),
        };
        let writer_other = year_workspace(closing.clone(), write_only.clone(), Some("user-2"));
        assert!(!can_decide_year(&closing, &writer_other, "cancel"));
        assert!(
            year_decide_note(&closing, &writer_other, "cancel")
                .expect("cancel note")
                .contains("finance.approve")
        );
        let writer_self = year_workspace(closing.clone(), write_only, Some("user-1"));
        assert!(can_decide_year(&closing, &writer_self, "cancel"));
        let mut posted = closing.clone();
        posted.status = "posted".to_owned();
        let posted_ws = year_workspace(posted.clone(), full_access(), Some("user-2"));
        assert!(!can_decide_year(&posted, &posted_ws, "post"));
        assert!(
            year_decide_note(&posted, &posted_ws, "post")
                .expect("posted note")
                .contains("already posted")
        );
        let unknown = year_workspace(closing.clone(), full_access(), None);
        assert!(!can_decide_year(&closing, &unknown, "post"));
        assert!(!can_decide_year(&closing, &reviewer, "bogus"));
    }

    #[test]
    fn year_decision_build_notice_and_confirm() {
        let closing = year_closing("draft", 1, "user-1");
        let workspace = year_workspace(closing.clone(), full_access(), Some("user-2"));
        let draft =
            build_year_decision(&closing, &workspace, "post", "Independent review complete")
                .expect("draft");
        assert_eq!(draft.expected_version, 1);
        assert_eq!(draft.action, "post");
        assert!(build_year_decision(&closing, &workspace, "post", "Short").is_err());
        assert!(
            build_year_decision(&closing, &workspace, "bogus", "Independent review complete")
                .is_err()
        );
        let viewer = year_workspace(closing.clone(), viewer_access(), Some("user-2"));
        assert!(
            build_year_decision(&closing, &viewer, "post", "Independent review complete").is_err()
        );
        let decided = DecidedYearClosing {
            id: "closing-1".to_owned(),
            status: "posted".to_owned(),
            version: 2,
            profit_minor: 12500,
            journal_id: Some("journal-1".to_owned()),
        };
        assert!(year_decision_notice(&decided, &draft).contains("status posted"));
        let mut found = workspace.clone();
        found.closings[0].status = "posted".to_owned();
        found.closings[0].version = 2;
        found.closings[0].journal_id = Some("journal-1".to_owned());
        assert!(confirm_year_decision(&decided, &draft, &found).is_ok());
        assert!(confirm_year_decision(&decided, &draft, &workspace).is_err());
        let mut wrong = decided.clone();
        wrong.id = "closing-2".to_owned();
        assert!(confirm_year_decision(&wrong, &draft, &found).is_err());
    }

    #[test]
    fn year_prepare_build_notice_and_confirm() {
        let closing = year_closing("draft", 1, "user-1");
        let workspace = year_workspace(closing, full_access(), Some("user-1"));
        let draft = build_year_prepare(
            &workspace,
            "chart-1",
            "period-1",
            "account-1",
            "2026-04-01",
            "2027-03-31",
            "Close the fiscal year now",
        )
        .expect("draft");
        assert_eq!(draft.input.chart_id, "chart-1");
        assert!(
            build_year_prepare(
                &workspace,
                "chart-1",
                "period-1",
                "account-2",
                "2026-04-01",
                "2027-03-31",
                "Close the fiscal year now",
            )
            .is_err()
        );
        assert!(
            build_year_prepare(
                &workspace,
                "chart-1",
                "period-1",
                "account-3",
                "2026-04-01",
                "2027-03-31",
                "Close the fiscal year now",
            )
            .is_err()
        );
        assert!(
            build_year_prepare(
                &workspace,
                "chart-1",
                "",
                "account-1",
                "2026-04-01",
                "2027-03-31",
                "Close the fiscal year now",
            )
            .is_err()
        );
        let viewer = year_workspace(
            year_closing("draft", 1, "user-1"),
            viewer_access(),
            Some("user-1"),
        );
        assert!(
            build_year_prepare(
                &viewer,
                "chart-1",
                "period-1",
                "account-1",
                "2026-04-01",
                "2027-03-31",
                "Close the fiscal year now",
            )
            .is_err()
        );
        assert!(
            year_write_note(&viewer.access)
                .expect("note")
                .contains("finance.write")
        );
        let prepared = PreparedYearClosing {
            id: "closing-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            profit_minor: 12500,
            source_fingerprint: "a".repeat(64),
        };
        assert!(year_prepare_notice(&prepared, &draft).contains("profit 125.00"));
        assert!(confirm_year_prepare(&prepared, &draft, &workspace).is_ok());
        let mut changed = workspace.clone();
        changed.closings[0].profit_minor = 1;
        assert!(confirm_year_prepare(&prepared, &draft, &changed).is_err());
    }
}
