use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, AccountingProfile, AccountingProfilePrepareInput, AccountingProfileWorkspace,
    ChartRef, DecidedAccountingProfile, FinanceError, FinancePort, PreparedAccountingProfile,
    profile_action, profile_decision_key, profile_prepare_key, validate_profile_decision,
    validate_profile_prepare,
};

use super::{
    AppPort, CSS, Row, View, accrual_different_user, accrual_same_user, accrual_version,
    ctx_scope, error_line, fail_block, head, join_bits, not_found, view,
};

pub fn profile_row(profile: &AccountingProfile) -> Row {
    Row {
        id: profile.id.clone(),
        title: profile.chart_name.clone(),
        sub: join_bits(&[
            &profile.status,
            &profile.standard,
            &profile.effective_date,
        ]),
        amount: profile.base_currency.clone(),
    }
}

pub fn profile_rows(workspace: &AccountingProfileWorkspace) -> Vec<Row> {
    workspace
        .profiles
        .iter()
        .map(profile_row)
        .collect()
}

pub fn profile_summary(workspace: &AccountingProfileWorkspace) -> String {
    join_bits(&[
        &format!("{} profiles", workspace.profiles.len()),
        &format!(
            "{} draft",
            workspace
                .profiles
                .iter()
                .filter(|item| item.status == "draft")
                .count()
        ),
        &format!(
            "{} approved",
            workspace
                .profiles
                .iter()
                .filter(|item| item.status == "approved")
                .count()
        ),
    ])
}

pub fn profile_chart_candidates<'a>(
    workspace: &'a AccountingProfileWorkspace,
) -> Vec<&'a ChartRef> {
    workspace
        .charts
        .iter()
        .filter(|chart| chart.base_currency == "THB")
        .collect()
}

pub fn profile_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view accounting profiles but cannot prepare one. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn profile_prepare_shown(workspace: &AccountingProfileWorkspace) -> bool {
    !workspace
        .profiles
        .iter()
        .any(|profile| profile.status == "approved")
}

pub fn profile_can_prepare(workspace: &AccountingProfileWorkspace) -> bool {
    workspace.access.can_write() && profile_prepare_shown(workspace)
}

pub fn profile_decide_basis(
    profile: &AccountingProfile,
    workspace: &AccountingProfileWorkspace,
    action: &str,
) -> Option<i64> {
    profile_action(action)?;
    if profile.status != "draft" {
        return None;
    }
    if !workspace.access.write || !workspace.access.approve {
        return None;
    }
    if !accrual_different_user(workspace.current_user_id.as_deref(), &profile.prepared_by) {
        return None;
    }
    accrual_version(profile.version)
}

pub fn can_decide_profile(
    profile: &AccountingProfile,
    workspace: &AccountingProfileWorkspace,
    action: &str,
) -> bool {
    profile_decide_basis(profile, workspace, action).is_some()
}

pub fn profile_decide_note(
    profile: &AccountingProfile,
    workspace: &AccountingProfileWorkspace,
    action: &str,
) -> Option<String> {
    if can_decide_profile(profile, workspace, action) {
        return None;
    }
    if profile.status == "approved" {
        return Some("This accounting profile is already approved.".to_owned());
    }
    if profile.status == "rejected" {
        return Some("This accounting profile was rejected and is closed.".to_owned());
    }
    if profile.status != "draft" {
        return Some("Only a draft accounting profile can be decided here.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    if current.is_none_or(|user| user.trim().is_empty()) {
        return Some(
            "Your reviewer identity was not returned, so this profile cannot be decided here. Refresh the profiles, then decide it again."
                .to_owned(),
        );
    }
    if accrual_same_user(current, &profile.prepared_by) {
        return Some(
            "Only a reviewer other than the preparer can approve or reject this accounting profile. The server refuses self-approval."
                .to_owned(),
        );
    }
    if !workspace.access.write || !workspace.access.approve {
        return Some(
            "Your role can view this accounting profile but cannot decide it. Approving or rejecting needs the finance.write and finance.approve permissions."
                .to_owned(),
        );
    }
    Some(
        "Only a draft accounting profile with a recorded version can be decided here. Refresh the profiles, then decide it again."
            .to_owned(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileDecisionDraft {
    pub profile_id: String,
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
    pub chart_name: String,
    pub effective_date: String,
}

pub fn build_profile_decision(
    profile: &AccountingProfile,
    workspace: &AccountingProfileWorkspace,
    action: &str,
    reason: &str,
) -> Result<ProfileDecisionDraft, String> {
    let action = profile_action(action)
        .ok_or_else(|| "Refresh the accounting profile, then decide it again.".to_owned())?;
    if !can_decide_profile(profile, workspace, action) {
        return Err(profile_decide_note(profile, workspace, action)
            .unwrap_or_else(|| "Refresh the accounting profile, then decide it again.".to_owned()));
    }
    let version = profile_decide_basis(profile, workspace, action)
        .ok_or_else(|| "Refresh the accounting profile, then decide it again.".to_owned())?;
    validate_profile_decision(version, reason)?;
    Ok(ProfileDecisionDraft {
        profile_id: profile.id.clone(),
        expected_version: version,
        action: action.to_owned(),
        reason: reason.trim().to_owned(),
        chart_name: profile.chart_name.clone(),
        effective_date: profile.effective_date.clone(),
    })
}

pub fn profile_decision_notice(decided: &DecidedAccountingProfile, draft: &ProfileDecisionDraft) -> String {
    format!(
        "Accounting profile for {} effective {} {} — server confirms status {} (version {}).",
        draft.chart_name, draft.effective_date, draft.action, decided.status, decided.version
    )
}

pub fn confirm_profile_decision(
    decided: &DecidedAccountingProfile,
    draft: &ProfileDecisionDraft,
    found: &AccountingProfileWorkspace,
) -> Result<(), String> {
    if decided.id != draft.profile_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different accounting profile."
                .into(),
        );
    }
    let Some(item) = found
        .profiles
        .iter()
        .find(|item| item.id == draft.profile_id)
    else {
        return Err("Confirmation mismatch: the accounting profile was not found on re-read.".into());
    };
    if item.status != decided.status
        || item.version != decided.version
        || item.effective_date != draft.effective_date
        || item.chart_name != draft.chart_name
    {
        return Err("Confirmation mismatch: the accounting profile differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfilePrepareDraft {
    pub input: AccountingProfilePrepareInput,
}

pub fn build_profile_prepare(
    workspace: &AccountingProfileWorkspace,
    chart_id: &str,
    fiscal_start_month: &str,
    effective_date: &str,
    eligibility_evidence: &str,
    policy_evidence: &str,
) -> Result<ProfilePrepareDraft, String> {
    if let Some(note) = profile_write_note(&workspace.access) {
        return Err(note);
    }
    let chart_id = chart_id.trim();
    if chart_id.is_empty() {
        return Err("Choose the statutory chart.".into());
    }
    if !profile_chart_candidates(workspace)
        .iter()
        .any(|chart| chart.id == chart_id)
    {
        return Err("Choose an active THB chart as the statutory ledger.".into());
    }
    let month: i64 = fiscal_start_month
        .trim()
        .parse()
        .map_err(|_| "Choose a fiscal start month from 1 to 12.".to_owned())?;
    let input = AccountingProfilePrepareInput {
        statutory_chart_id: chart_id.to_owned(),
        fiscal_start_month: month,
        effective_date: effective_date.trim().to_owned(),
        eligibility_evidence: eligibility_evidence.trim().to_owned(),
        policy_evidence: policy_evidence.trim().to_owned(),
    };
    validate_profile_prepare(&input)?;
    Ok(ProfilePrepareDraft { input })
}

pub fn profile_prepare_notice(prepared: &PreparedAccountingProfile, draft: &ProfilePrepareDraft) -> String {
    format!(
        "Accounting profile effective {} prepared — server confirms status {} (version {}).",
        draft.input.effective_date, prepared.status, prepared.version
    )
}

pub fn confirm_profile_prepare(
    prepared: &PreparedAccountingProfile,
    draft: &ProfilePrepareDraft,
    found: &AccountingProfileWorkspace,
) -> Result<(), String> {
    let Some(item) = found.profiles.iter().find(|item| item.id == prepared.id) else {
        return Err("Confirmation mismatch: the accounting profile was not found on re-read.".into());
    };
    if item.status != prepared.status
        || item.version != prepared.version
        || item.statutory_chart_id != draft.input.statutory_chart_id.trim()
        || item.fiscal_start_month != draft.input.fiscal_start_month
        || item.effective_date != draft.input.effective_date.trim()
        || item.eligibility_evidence != draft.input.eligibility_evidence.trim()
        || item.policy_evidence != draft.input.policy_evidence.trim()
    {
        return Err("Confirmation mismatch: the accounting profile differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedProfilePrepare {
    input: ProfilePrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfilePrepareAttempt {
    key: String,
    input: ProfilePrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfilePrepareReceipt {
    prepared: PreparedAccountingProfile,
    input: ProfilePrepareDraft,
}

fn held_profile_prepare_uncertain(
    held: Option<&PreparedProfilePrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_profile_prepare_line(held: &PreparedProfilePrepare) -> String {
    format!(
        "Result unknown: this accounting profile (effective {}) may already have been prepared. Try again resends exactly this profile under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the profiles list, or reload, to see whether it landed before changing anything.",
        held.input.input.effective_date
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedProfileDecision {
    input: ProfileDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileDecisionAttempt {
    key: String,
    input: ProfileDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileDecisionReceipt {
    decided: DecidedAccountingProfile,
    input: ProfileDecisionDraft,
}

fn held_profile_decision_uncertain(
    held: Option<&PreparedProfileDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_profile_decision_line(held: &PreparedProfileDecision) -> String {
    format!(
        "Result unknown: this accounting profile decision ({}) may already have been recorded. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the profiles list, or reload, to see whether it landed before changing anything.",
        held.input.action
    )
}

pub(super) fn profile_detail(profile: &AccountingProfile) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Statutory chart" } dd { "{profile.chart_name} ({profile.base_currency})" } }
            div { class: "fin-field", dt { "Standard" } dd { "{profile.standard}" } }
            div { class: "fin-field", dt { "Fiscal start month" } dd { "{profile.fiscal_start_month}" } }
            div { class: "fin-field", dt { "Effective date" } dd { "{profile.effective_date}" } }
            div { class: "fin-field", dt { "Tax basis" } dd { "{profile.tax_basis}" } }
            div { class: "fin-field", dt { "Inventory policy" } dd { "{profile.inventory_policy}" } }
            div { class: "fin-field", dt { "Depreciation policy" } dd { "{profile.depreciation_policy}" } }
            div { class: "fin-field", dt { "Status" } dd { "{profile.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{profile.version}" } }
            div { class: "fin-field", dt { "Prepared by" } dd { "{profile.prepared_by}" } }
            div { class: "fin-field", dt { "Reviewed by" } dd { "{profile.reviewed_by.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Review reason" } dd { "{profile.review_reason.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Eligibility evidence" } dd { "{profile.eligibility_evidence}" } }
            div { class: "fin-field", dt { "Policy evidence" } dd { "{profile.policy_evidence}" } }
        }
    }
}

pub(super) fn ProfilePrepareView(
    port: Arc<dyn FinancePort>,
    workspace: AccountingProfileWorkspace,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        ProfilePrepareForm(port, workspace, done)
    } else {
        match profile_write_note(&workspace.access) {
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
fn ProfilePrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: AccountingProfileWorkspace,
    done: Callback<()>,
) -> Element {
    let candidates = profile_chart_candidates(&workspace)
        .iter()
        .map(|chart| (*chart).clone())
        .collect::<Vec<ChartRef>>();
    let mut chart_in = use_signal(String::new);
    let mut month_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut eligibility_in = use_signal(String::new);
    let mut policy_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedProfilePrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<ProfilePrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<ProfilePrepareReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_accounting_profile(&a.input.input, &a.key).await,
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
                receipt.set(Some(ProfilePrepareReceipt {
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
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_accounting_profile_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_profile_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_profile_prepare_line(held_item)));
            }
            return;
        }
        match build_profile_prepare(
            &workspace_prepare,
            &chart_in.read().clone(),
            &month_in.read().clone(),
            &date_in.read().clone(),
            &eligibility_in.read().clone(),
            &policy_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| profile_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedProfilePrepare { input, key }));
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
        attempt.set(Some(ProfilePrepareAttempt {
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
    let chart_now = chart_in.read().clone();
    let month_now = month_in.read().clone();
    let date_now = date_in.read().clone();
    let eligibility_now = eligibility_in.read().clone();
    let policy_now = policy_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_profile_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare a statutory accounting profile" }
            p { class: "fin-muted", "Preparing drafts a TFRS for NPAEs profile on an active THB statutory chart. It requires finance.write — the server re-checks the chart, eligibility and policy evidence. A different reviewer approves it afterwards; a Company can hold only one approved profile." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This accounting profile was prepared below. It appears in the list above as a draft." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-profile-chart", "Statutory chart (THB)" }
                select { id: "fin-profile-chart", class: "fin-select", value: "{chart_now}", disabled: busy || locked,
                    onchange: move |event| { chart_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose a THB chart" }
                    for chart in candidates.clone() {
                        option { key: "profile-chart-{chart.id}", value: "{chart.id}", "{chart.name} ({chart.base_currency})" }
                    }
                }
                label { class: "fin-label", r#for: "fin-profile-month", "Fiscal start month" }
                input { id: "fin-profile-month", class: "fin-input", value: "{month_now}", placeholder: "1", disabled: busy || locked,
                    oninput: move |event| { month_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-profile-date", "Effective date" }
                input { id: "fin-profile-date", class: "fin-input", value: "{date_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { date_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-profile-eligibility", "Eligibility evidence" }
                input { id: "fin-profile-eligibility", class: "fin-input", value: "{eligibility_now}", disabled: busy || locked,
                    oninput: move |event| { eligibility_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-profile-policy", "Policy evidence" }
                input { id: "fin-profile-policy", class: "fin-input", value: "{policy_now}", disabled: busy || locked,
                    oninput: move |event| { policy_in.set(event.value()); reset_prepared.call(()); } }
                if candidates.is_empty() {
                    p { class: "fin-muted", "No active THB chart is available, so no statutory profile can be prepared yet." }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare profile" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending accounting profile…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared accounting profile" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Effective date" } dd { "{current.input.input.effective_date}" } }
                            div { class: "fin-field", dt { "Fiscal start month" } dd { "{current.input.input.fiscal_start_month}" } }
                            div { class: "fin-field", dt { "Eligibility evidence" } dd { "{current.input.input.eligibility_evidence}" } }
                            div { class: "fin-field", dt { "Policy evidence" } dd { "{current.input.input.policy_evidence}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this profile. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare accounting profile" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh profiles" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_profile_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this profile, so none was prepared. Try again resends exactly this profile under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh profiles" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Accounting profile prepared" }
                    p { class: "fin-balance-ok", role: "status", "{profile_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.prepared.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the profiles list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The profile was confirmed, but the profiles could not be re-read ({error_line(error)}). Reopen the profiles list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_profile_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the prepared draft appears in the profiles list with these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the profiles list before doing anything else with it." }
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

pub(super) fn ProfileDecisionView(
    port: Arc<dyn FinancePort>,
    profile: AccountingProfile,
    workspace: AccountingProfileWorkspace,
    done: Callback<()>,
) -> Element {
    if can_decide_profile(&profile, &workspace, "approve")
        || can_decide_profile(&profile, &workspace, "reject")
    {
        ProfileDecisionForm(port, profile, workspace, done)
    } else {
        match profile_decide_note(&profile, &workspace, "approve") {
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
fn ProfileDecisionForm(
    port: Arc<dyn FinancePort>,
    profile: AccountingProfile,
    workspace: AccountingProfileWorkspace,
    done: Callback<()>,
) -> Element {
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedProfileDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<ProfileDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<ProfileDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_accounting_profile(
                        &a.input.profile_id,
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
                receipt.set(Some(ProfileDecisionReceipt {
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
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_accounting_profile_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let profile_prepare = profile.clone();
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |action: String| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_profile_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_profile_decision_line(held_item)));
            }
            return;
        }
        match build_profile_decision(
            &profile_prepare,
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
                    .and_then(|nonce| profile_decision_key(&input.action, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedProfileDecision { input, key }));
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
        attempt.set(Some(ProfileDecisionAttempt {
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
        || held_profile_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let approve_ok = can_decide_profile(&profile, &workspace, "approve");
    let reject_ok = can_decide_profile(&profile, &workspace, "reject");
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this accounting profile" }
            p { class: "fin-muted", "Approving or rejecting needs finance.write and finance.approve by a reviewer other than the preparer. The server re-checks this, the active THB chart and that no other profile is approved, and refuses a profile that changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This profile was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-profile-decision-reason-{profile.id}", "Decision reason" }
                input { id: "fin-profile-decision-reason-{profile.id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if approve_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("approve".to_owned()), "Prepare approval" }
                        }
                        if reject_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("reject".to_owned()), "Prepare rejection" }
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
                            div { class: "fin-field", dt { "Decision" } dd { "{current.input.action}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else { "Decide accounting profile" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh profiles" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_profile_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the profile is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh profiles" }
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
                    p { class: "fin-balance-ok", role: "status", "{profile_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the profiles list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the profiles could not be re-read ({error_line(error)}). Reopen the profiles list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_profile_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the profile record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this profile before doing anything else with it." }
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

#[allow(non_snake_case)]
pub fn AccountingProfiles(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            AccountingProfilesBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn AccountingProfilesBodyView(port: AppPort, holding_slug: String) -> Element {
    AccountingProfilesBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn AccountingProfilesBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let main_port = port.clone();
    let workspace_res = use_resource(move || {
        let p = main_port.clone();
        async move { p.get_accounting_profile_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = workspace_res.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (profile_rows(page), Some(page.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Accounting profiles", &holding_slug)}
            section { class: "fin-card", aria_label: "Accounting profiles",
                h2 { class: "fin-h2", "Accounting profiles" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{profile_summary(page)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No accounting profiles yet" }
                        p { class: "fin-muted", "Prepare the Company's statutory TFRS for NPAEs profile below; a reviewer approves it afterwards." }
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
                section { class: "fin-card", aria_label: "Accounting profile",
                    match &data {
                        Some(page) => {
                            let found = page.profiles.iter().find(|item| &item.id == id);
                            rsx! {
                                match found {
                                    Some(item) => {
                                        rsx! {
                                            h2 { class: "fin-h2", "Accounting profile — {item.chart_name}" }
                                            div { {profile_detail(item)} }
                                            {ProfileDecisionView(port.clone(), item.clone(), page.clone(), done)}
                                        }
                                    },
                                    None => not_found("Accounting profile not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if error.is_none() && !waiting {
                                {not_found("Accounting profile not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                if profile_prepare_shown(page) {
                    section { class: "fin-card", aria_label: "New accounting profile",
                        h2 { class: "fin-h2", "New accounting profile" }
                        {ProfilePrepareView(port.clone(), page.clone(), done)}
                    }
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

    fn accounting_profile(status: &str, version: i64, prepared_by: &str) -> AccountingProfile {
        AccountingProfile {
            id: "profile-1".to_owned(),
            statutory_chart_id: "chart-1".to_owned(),
            chart_name: "Main ledger".to_owned(),
            base_currency: "THB".to_owned(),
            standard: "TFRS for NPAEs".to_owned(),
            fiscal_start_month: 1,
            effective_date: "2026-01-01".to_owned(),
            eligibility_evidence: "Thai NPAEs eligibility confirmed".to_owned(),
            policy_evidence: "Company accounting policies approved.".to_owned(),
            tax_basis: "current_tax".to_owned(),
            inventory_policy: "moving_average".to_owned(),
            depreciation_policy: "straight_line".to_owned(),
            status: status.to_owned(),
            version,
            prepared_by: prepared_by.to_owned(),
            reviewed_by: None,
            review_reason: None,
        }
    }

    fn accounting_workspace(
        profile: AccountingProfile,
        access: Access,
        current: Option<&str>,
    ) -> AccountingProfileWorkspace {
        AccountingProfileWorkspace {
            profiles: vec![profile],
            charts: vec![
                ChartRef {
                    id: "chart-1".to_owned(),
                    name: "Main ledger".to_owned(),
                    base_currency: "THB".to_owned(),
                    status: "active".to_owned(),
                },
                ChartRef {
                    id: "chart-2".to_owned(),
                    name: "Dollar ledger".to_owned(),
                    base_currency: "USD".to_owned(),
                    status: "active".to_owned(),
                },
            ],
            access,
            current_user_id: current.map(str::to_owned),
        }
    }

    #[test]
    fn profile_rows_summary_candidates_and_tab() {
        let profile = accounting_profile("draft", 1, "user-1");
        let workspace = accounting_workspace(profile.clone(), full_access(), Some("user-2"));
        let row = profile_row(&profile);
        assert_eq!(row.title, "Main ledger");
        assert_eq!(row.amount, "THB");
        assert!(row.sub.contains("draft"));
        assert!(row.sub.contains("2026-01-01"));
        assert_eq!(profile_rows(&workspace).len(), 1);
        let summary = profile_summary(&workspace);
        assert!(summary.contains("1 profiles"), "{summary}");
        assert!(summary.contains("1 draft"), "{summary}");
        assert!(summary.contains("0 approved"), "{summary}");
        let candidates = profile_chart_candidates(&workspace);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].id, "chart-1");
        assert_eq!(finance_tab("accounting-profiles"), Some(FinanceTab::AccountingProfiles));
        assert_eq!(FinanceTab::AccountingProfiles.id(), "accounting-profiles");
        assert_eq!(FinanceTab::AccountingProfiles.label(), "Accounting profiles");
        assert!(FinanceTab::ALL.contains(&FinanceTab::AccountingProfiles));
    }

    #[test]
    fn profile_decide_gating_matches_server_permissions() {
        let profile = accounting_profile("draft", 1, "user-1");
        let reviewer = accounting_workspace(profile.clone(), full_access(), Some("user-2"));
        assert!(can_decide_profile(&profile, &reviewer, "approve"));
        assert!(can_decide_profile(&profile, &reviewer, "reject"));
        assert!(!can_decide_profile(&profile, &reviewer, "post"));
        assert_eq!(profile_decide_note(&profile, &reviewer, "approve"), None);
        let preparer = accounting_workspace(profile.clone(), full_access(), Some("user-1"));
        assert!(!can_decide_profile(&profile, &preparer, "approve"));
        assert!(profile_decide_note(&profile, &preparer, "approve")
            .expect("note")
            .contains("other than the preparer"));
        let viewer = accounting_workspace(profile.clone(), viewer_access(), Some("user-2"));
        assert!(!can_decide_profile(&profile, &viewer, "approve"));
        assert!(profile_decide_note(&profile, &viewer, "approve")
            .expect("note")
            .contains("finance.write"));
        let approver_only = Access {
            read: true,
            write: false,
            approve: true,
            pay: false,
            role: Some("reviewer".to_owned()),
        };
        let approve_only_ws = accounting_workspace(profile.clone(), approver_only, Some("user-2"));
        assert!(!can_decide_profile(&profile, &approve_only_ws, "approve"));
        let unknown = accounting_workspace(profile.clone(), full_access(), None);
        assert!(!can_decide_profile(&profile, &unknown, "approve"));
        assert!(profile_decide_note(&profile, &unknown, "approve")
            .expect("note")
            .contains("identity was not returned"));
        let approved = accounting_profile("approved", 2, "user-1");
        let approved_ws = accounting_workspace(approved.clone(), full_access(), Some("user-2"));
        assert!(!can_decide_profile(&approved, &approved_ws, "approve"));
        assert!(profile_decide_note(&approved, &approved_ws, "approve")
            .expect("note")
            .contains("already approved"));
    }

    #[test]
    fn profile_decision_build_notice_and_confirm() {
        let profile = accounting_profile("draft", 1, "user-1");
        let workspace = accounting_workspace(profile.clone(), full_access(), Some("user-2"));
        let draft = build_profile_decision(&profile, &workspace, "approve", "  Reviewed eligibility evidence.  ")
            .expect("draft");
        assert_eq!(draft.action, "approve");
        assert_eq!(draft.reason, "Reviewed eligibility evidence.");
        assert_eq!(draft.expected_version, 1);
        assert!(build_profile_decision(&profile, &workspace, "approve", "Short").is_err());
        assert!(build_profile_decision(&profile, &workspace, "post", "Reviewed eligibility evidence.").is_err());
        let decided = DecidedAccountingProfile {
            id: "profile-1".to_owned(),
            status: "approved".to_owned(),
            version: 2,
        };
        assert!(profile_decision_notice(&decided, &draft).contains("status approved"));
        let mut found = workspace.clone();
        found.profiles[0].status = "approved".to_owned();
        found.profiles[0].version = 2;
        assert!(confirm_profile_decision(&decided, &draft, &found).is_ok());
        assert!(confirm_profile_decision(&decided, &draft, &workspace).is_err());
    }

    #[test]
    fn profile_prepare_build_notice_and_confirm() {
        let profile = accounting_profile("draft", 1, "user-1");
        let workspace = accounting_workspace(profile, full_access(), Some("user-1"));
        let draft = build_profile_prepare(
            &workspace,
            "chart-1",
            "1",
            "2026-01-01",
            "Thai NPAEs eligibility confirmed",
            "Company accounting policies approved.",
        )
        .expect("draft");
        assert_eq!(draft.input.statutory_chart_id, "chart-1");
        assert_eq!(draft.input.fiscal_start_month, 1);
        assert!(build_profile_prepare(
            &workspace,
            "chart-2",
            "1",
            "2026-01-01",
            "Thai NPAEs eligibility confirmed",
            "Company accounting policies approved.",
        )
        .is_err());
        assert!(build_profile_prepare(
            &workspace,
            "chart-1",
            "13",
            "2026-01-01",
            "Thai NPAEs eligibility confirmed",
            "Company accounting policies approved.",
        )
        .is_err());
        assert!(build_profile_prepare(
            &workspace,
            "chart-1",
            "1",
            "2026-02-30",
            "Thai NPAEs eligibility confirmed",
            "Company accounting policies approved.",
        )
        .is_err());
        assert!(build_profile_prepare(
            &workspace,
            "chart-1",
            "1",
            "2026-01-01",
            "Short",
            "Company accounting policies approved.",
        )
        .is_err());
        let viewer = accounting_workspace(
            accounting_profile("draft", 1, "user-1"),
            viewer_access(),
            Some("user-1"),
        );
        assert!(build_profile_prepare(
            &viewer,
            "chart-1",
            "1",
            "2026-01-01",
            "Thai NPAEs eligibility confirmed",
            "Company accounting policies approved.",
        )
        .is_err());
        assert!(profile_write_note(&viewer.access)
            .expect("note")
            .contains("finance.write"));
        let prepared = PreparedAccountingProfile {
            id: "profile-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
        };
        assert!(profile_prepare_notice(&prepared, &draft).contains("status draft"));
        assert!(confirm_profile_prepare(&prepared, &draft, &workspace).is_ok());
        let mut changed = workspace.clone();
        changed.profiles[0].fiscal_start_month = 4;
        assert!(confirm_profile_prepare(&prepared, &draft, &changed).is_err());
    }

    #[test]
    fn profile_prepare_denied_for_viewer_and_hidden_after_approval() {
        let viewer = accounting_workspace(
            accounting_profile("draft", 1, "user-1"),
            viewer_access(),
            Some("user-2"),
        );
        assert!(profile_prepare_shown(&viewer));
        assert!(!profile_can_prepare(&viewer));
        assert!(profile_write_note(&viewer.access).is_some());
        assert!(build_profile_prepare(
            &viewer,
            "chart-1",
            "1",
            "2026-01-01",
            "Thai NPAEs eligibility confirmed",
            "Company accounting policies approved.",
        )
        .is_err());
        assert!(!can_decide_profile(
            &accounting_profile("draft", 1, "user-1"),
            &viewer,
            "approve"
        ));
        let approved_profile = accounting_profile("approved", 2, "user-1");
        let approved = accounting_workspace(
            approved_profile.clone(),
            full_access(),
            Some("user-2"),
        );
        assert!(!profile_prepare_shown(&approved));
        assert!(!profile_can_prepare(&approved));
        assert!(!can_decide_profile(&approved_profile, &approved, "approve"));
        let ready = accounting_workspace(
            accounting_profile("draft", 1, "user-1"),
            full_access(),
            Some("user-1"),
        );
        assert!(profile_prepare_shown(&ready));
        assert!(profile_can_prepare(&ready));
    }
}
