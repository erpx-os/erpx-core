use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, DecidedDueDraft, DueDraft, DueDraftPage, DueDraftScheduleInput, FinanceError,
    FinancePort, ScheduledDueDraft, due_decision_key, due_schedule_key, validate_due_decision,
    validate_due_schedule,
};

use super::{
    AppPort, CSS, Row, View, ctx_scope, error_line, fail_block, head, join_bits, not_found, view,
};

pub const DUE_KINDS: [(&str, &str); 4] = [
    ("billing", "Billing"),
    ("recognition", "Recognition"),
    ("asset_depreciation", "Asset depreciation"),
    ("instrument_payment", "Instrument payment"),
];

pub fn due_kind_label(kind: &str) -> String {
    DUE_KINDS
        .iter()
        .find(|(value, _)| *value == kind)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| kind.to_owned())
}

pub fn due_row(draft: &DueDraft) -> Row {
    Row {
        id: draft.id.clone(),
        title: due_kind_label(&draft.kind),
        sub: join_bits(&[&draft.run_on, &draft.status]),
        amount: draft.source_id.clone(),
    }
}

pub fn due_rows(page: &DueDraftPage) -> Vec<Row> {
    page.items.iter().map(due_row).collect()
}

pub fn due_summary(page: &DueDraftPage) -> String {
    join_bits(&[
        &format!("{} due drafts", page.items.len()),
        &format!(
            "{} scheduled",
            page.items
                .iter()
                .filter(|item| item.status == "scheduled")
                .count()
        ),
        &format!(
            "{} blocked",
            page.items
                .iter()
                .filter(|item| item.status == "blocked")
                .count()
        ),
    ])
}

pub fn due_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view due drafts but cannot schedule or decide them. Scheduling needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn due_decide_basis(draft: &DueDraft) -> Option<i64> {
    if !matches!(draft.status.as_str(), "scheduled" | "blocked") {
        return None;
    }
    let version = draft.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_decide_due(draft: &DueDraft, access: &Access) -> bool {
    due_decide_basis(draft).is_some() && access.can_write()
}

pub fn due_decide_note(draft: &DueDraft, access: &Access) -> Option<String> {
    if can_decide_due(draft, access) {
        None
    } else if draft.status == "cancelled" {
        Some("This due draft was cancelled and is closed.".to_owned())
    } else if matches!(draft.status.as_str(), "scheduled" | "blocked") && !access.can_write() {
        Some(
            "Your role can view this due draft but cannot decide it. Deciding needs the finance.write permission."
                .to_owned(),
        )
    } else if matches!(draft.status.as_str(), "scheduled" | "blocked") {
        Some(
            "Only a scheduled or blocked due draft with a recorded version can be decided here."
                .to_owned(),
        )
    } else {
        Some("Only scheduled or blocked due drafts can be retried or cancelled here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueDecisionDraft {
    pub draft_id: String,
    pub expected_version: i64,
    pub retry: bool,
    pub reason: String,
    pub kind_label: String,
    pub run_on: String,
}

pub fn build_due_decision(
    draft: &DueDraft,
    access: &Access,
    retry: bool,
    reason: &str,
) -> Result<DueDecisionDraft, String> {
    if !can_decide_due(draft, access) {
        return Err(due_decide_note(draft, access)
            .unwrap_or_else(|| "Refresh the due draft, then decide it again.".to_owned()));
    }
    let version = due_decide_basis(draft)
        .ok_or_else(|| "Refresh the due draft, then decide it again.".to_owned())?;
    validate_due_decision(version, reason)?;
    Ok(DueDecisionDraft {
        draft_id: draft.id.clone(),
        expected_version: version,
        retry,
        reason: reason.trim().to_owned(),
        kind_label: due_kind_label(&draft.kind),
        run_on: draft.run_on.clone(),
    })
}

pub fn due_decision_notice(decided: &DecidedDueDraft, draft: &DueDecisionDraft) -> String {
    format!(
        "Due draft {} (run {}) {} — server confirms status {} (version {}).",
        draft.kind_label,
        draft.run_on,
        if draft.retry { "retried" } else { "cancelled" },
        decided.status,
        decided.version
    )
}

pub fn confirm_due_decision(
    decided: &DecidedDueDraft,
    draft: &DueDecisionDraft,
    found: &DueDraftPage,
) -> Result<(), String> {
    if decided.id != draft.draft_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different due draft.".into(),
        );
    }
    let Some(item) = found.items.iter().find(|item| item.id == draft.draft_id) else {
        return Err("Confirmation mismatch: the due draft was not found on re-read.".into());
    };
    if item.status != decided.status {
        return Err("Confirmation mismatch: the due draft status differs.".into());
    }
    if item.version != decided.version {
        return Err("Confirmation mismatch: the due draft version differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueScheduleDraft {
    pub input: DueDraftScheduleInput,
    pub kind_label: String,
}

pub fn build_due_schedule(
    access: &Access,
    kind: &str,
    source_id: &str,
    run_on: &str,
    input_json: &str,
    reason: &str,
) -> Result<DueScheduleDraft, String> {
    if let Some(note) = due_write_note(access) {
        return Err(note);
    }
    let input = DueDraftScheduleInput {
        kind: kind.to_owned(),
        source_id: source_id.trim().to_owned(),
        run_on: run_on.to_owned(),
        input_json: input_json.to_owned(),
        reason: reason.trim().to_owned(),
    };
    validate_due_schedule(&input)?;
    Ok(DueScheduleDraft {
        kind_label: due_kind_label(&input.kind),
        input,
    })
}

pub fn due_schedule_notice(scheduled: &ScheduledDueDraft, _draft: &DueScheduleDraft) -> String {
    format!(
        "Due draft scheduled — server confirms status {} (version {}), id {}.",
        scheduled.status, scheduled.version, scheduled.id
    )
}

pub fn confirm_due_schedule(
    scheduled: &ScheduledDueDraft,
    draft: &DueScheduleDraft,
    found: &DueDraftPage,
) -> Result<(), String> {
    let Some(item) = found.items.iter().find(|item| item.id == scheduled.id) else {
        return Err("Confirmation mismatch: the due draft was not found on re-read.".into());
    };
    if item.status != scheduled.status {
        return Err("Confirmation mismatch: the due draft status differs.".into());
    }
    if item.version != scheduled.version {
        return Err("Confirmation mismatch: the due draft version differs.".into());
    }
    if item.kind != draft.input.kind
        || item.source_id != draft.input.source_id
        || item.run_on != draft.input.run_on
    {
        return Err("Confirmation mismatch: the due draft source or run date differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedDueSchedule {
    input: DueScheduleDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueScheduleAttempt {
    key: String,
    input: DueScheduleDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueScheduleReceipt {
    scheduled: ScheduledDueDraft,
    input: DueScheduleDraft,
}

fn held_due_schedule_uncertain(
    held: Option<&PreparedDueSchedule>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_due_schedule_line(held: &PreparedDueSchedule) -> String {
    format!(
        "Result unknown: this due draft may already have been scheduled ({} run {}). Try again resends exactly this schedule under the same reference, so it cannot schedule twice. Terms are locked until this resolves — check the due drafts list, or reload, to see whether it landed before changing anything.",
        held.input.kind_label, held.input.input.run_on
    )
}

#[allow(non_snake_case)]
fn DueScheduleView(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    if access.can_write() {
        DueScheduleForm(port, access, done)
    } else {
        match due_write_note(&access) {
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
fn DueScheduleForm(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    let mut kind_sel = use_signal(|| "billing".to_owned());
    let mut source_in = use_signal(String::new);
    let mut run_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut input_in = use_signal(|| "{}".to_owned());
    let mut prepared = use_signal(|| None::<PreparedDueSchedule>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<DueScheduleAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<DueScheduleReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.schedule_due_draft(&a.input.input, &a.key).await,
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
            Ok(scheduled) => {
                latched_uncertain.set(false);
                receipt.set(Some(DueScheduleReceipt {
                    scheduled,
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
                Some(_) => Some(p.list_due_drafts().await),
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
        if held_due_schedule_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_due_schedule_line(held_item)));
            }
            return;
        }
        match build_due_schedule(
            &access_prepare,
            &kind_sel.read().clone(),
            &source_in.read().clone(),
            &run_in.read().clone(),
            &input_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| due_schedule_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedDueSchedule { input, key }));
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
        attempt.set(Some(DueScheduleAttempt {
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
    let kind_now = kind_sel.read().clone();
    let source_now = source_in.read().clone();
    let run_now = run_in.read().clone();
    let reason_now = reason_in.read().clone();
    let input_now = input_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_due_schedule_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Schedule a due draft" }
            p { class: "fin-muted", "Scheduling plans one Company draft from the current active source edition. It requires finance.write — the server re-checks it and refuses changed or inactive sources. A reviewer decides retry or cancel on the pending draft afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This due draft was scheduled below. It appears in the list above as scheduled." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-due-kind", "Draft workflow" }
                select {
                    id: "fin-due-kind",
                    class: "fin-select",
                    value: "{kind_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        kind_sel.set(event.value());
                        reset_prepared.call(());
                    },
                    for (value, label) in DUE_KINDS {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-due-source", "Source edition id" }
                input {
                    id: "fin-due-source",
                    class: "fin-input",
                    value: "{source_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        source_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-due-run", "Run date" }
                input {
                    id: "fin-due-run",
                    class: "fin-input",
                    value: "{run_now}",
                    placeholder: "YYYY-MM-DD",
                    disabled: busy || locked,
                    oninput: move |event| {
                        run_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-due-reason", "Reason" }
                input {
                    id: "fin-due-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-due-input", "Draft input (JSON object)" }
                input {
                    id: "fin-due-input",
                    class: "fin-input",
                    value: "{input_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        input_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare due draft"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending due draft schedule…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared due draft" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Draft workflow" } dd { "{current.input.kind_label}" } }
                            div { class: "fin-field", dt { "Source" } dd { "{current.input.input.source_id}" } }
                            div { class: "fin-field", dt { "Run date" } dd { "{current.input.input.run_on}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                            div { class: "fin-field", dt { "Draft input" } dd { "{current.input.input.input_json}" } }
                        }
                        p { class: "fin-muted", "Scheduling uses the secure reference held for this draft. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Scheduling…" } else { "Schedule due draft" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh due drafts"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_due_schedule_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this schedule, so no due draft was created. Try again resends exactly this schedule under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh due drafts"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Due draft scheduled" }
                    p { class: "fin-balance-ok", role: "status", "{due_schedule_notice(&current_receipt.scheduled, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Draft workflow" } dd { "{current_receipt.input.kind_label}" } }
                        div { class: "fin-field", dt { "Source" } dd { "{current_receipt.input.input.source_id}" } }
                        div { class: "fin-field", dt { "Run date" } dd { "{current_receipt.input.input.run_on}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.scheduled.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.scheduled.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the due drafts record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The due draft was confirmed, but the due drafts could not be re-read ({error_line(error)}). Reopen the due drafts list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_due_schedule(&current_receipt.scheduled, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the scheduled due draft appears in the due drafts list with this source and run date." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the due drafts list before doing anything else with it." }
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedDueDecision {
    input: DueDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueDecisionAttempt {
    key: String,
    input: DueDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueDecisionReceipt {
    decided: DecidedDueDraft,
    input: DueDecisionDraft,
}

fn held_due_decision_uncertain(
    held: Option<&PreparedDueDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_due_decision_line(held: &PreparedDueDecision) -> String {
    format!(
        "Result unknown: this due draft {} may already have applied. Try again resends exactly this {} under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the due drafts list, or reload, to see whether it landed before changing anything.",
        if held.input.retry {
            "retry"
        } else {
            "cancellation"
        },
        if held.input.retry {
            "retry"
        } else {
            "cancellation"
        },
    )
}

#[allow(non_snake_case)]
fn DueDecisionView(
    port: Arc<dyn FinancePort>,
    draft: DueDraft,
    access: Access,
    done: Callback<()>,
) -> Element {
    if can_decide_due(&draft, &access) {
        DueDecisionForm(port, draft, access, done)
    } else {
        match due_decide_note(&draft, &access) {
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
fn DueDecisionForm(
    port: Arc<dyn FinancePort>,
    draft: DueDraft,
    access: Access,
    done: Callback<()>,
) -> Element {
    let draft_id = draft.id.clone();
    let heading = format!("{} run {}", due_kind_label(&draft.kind), draft.run_on);
    let version = draft.version;
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedDueDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<DueDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<DueDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    if a.input.retry {
                        p.retry_due_draft(
                            &a.input.draft_id,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                    } else {
                        p.cancel_due_draft(
                            &a.input.draft_id,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                    },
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
                receipt.set(Some(DueDecisionReceipt {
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
                Some(_) => Some(p.list_due_drafts().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let draft_prepare = draft.clone();
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |retry: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_due_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_due_decision_line(held_item)));
            }
            return;
        }
        match build_due_decision(
            &draft_prepare,
            &access_prepare,
            retry,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| due_decision_key(retry, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedDueDecision { input, key }));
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
        attempt.set(Some(DueDecisionAttempt {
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
        || held_due_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this due draft" }
            p { class: "fin-muted", "Deciding applies to due draft {heading} (version {version}). It requires finance.write — the server re-checks it and refuses if the draft changed since it was loaded. Retry reopens the draft as scheduled; cancel closes it." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This due draft was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-due-decision-reason", "Decision reason" }
                input {
                    id: "fin-due-decision-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(true),
                            "Prepare retry"
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(false),
                            "Prepare cancel"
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
                            div { class: "fin-field", dt { "Due draft" } dd { "{heading}" } }
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.retry { "Retry" } else { "Cancel" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else if current.input.retry { "Retry due draft" } else { "Cancel due draft" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh due draft"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_due_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the due draft is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh due draft"
                                        }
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
                    p { class: "fin-balance-ok", role: "status", "{due_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Due draft" } dd { "{heading}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Reason" } dd { "{current_receipt.input.reason}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the due drafts record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the due drafts could not be re-read ({error_line(error)}). Reopen this due draft before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_due_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the due draft record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this due draft before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                    p { class: "fin-muted", "Due draft {draft_id} decided." }
                }
            }
        }
    }
}

fn due_detail(draft: &DueDraft) -> Element {
    let reason = if draft.reason.is_empty() {
        "Not stated"
    } else {
        draft.reason.as_str()
    };
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Draft workflow" } dd { "{due_kind_label(&draft.kind)}" } }
            div { class: "fin-field", dt { "Source" } dd { "{draft.source_id}" } }
            div { class: "fin-field", dt { "Run date" } dd { "{draft.run_on}" } }
            div { class: "fin-field", dt { "Status" } dd { "{draft.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{draft.version}" } }
            div { class: "fin-field", dt { "Reason" } dd { "{reason}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn DueDrafts(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            DueDraftsBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn DueDraftsBodyView(port: AppPort, holding_slug: String) -> Element {
    DueDraftsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn DueDraftsBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let drafts = use_resource(move || {
        let p = first.clone();
        async move { p.list_due_drafts().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = drafts.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (due_rows(page), Some(page.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = drafts;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = drafts;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Due drafts", &holding_slug)}
            section { class: "fin-card", aria_label: "Due drafts",
                h2 { class: "fin-h2", "Due drafts" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{due_summary(page)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No due drafts yet" }
                        p { class: "fin-muted", "Scheduled Finance drafts will appear here as soon as they are planned." }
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
                section { class: "fin-card", aria_label: "Due draft",
                    match &data {
                        Some(page) => {
                            let draft = page.items.iter().find(|item| &item.id == id);
                            rsx! {
                                match draft {
                                    Some(found) => rsx! {
                                        h2 { class: "fin-h2", "Due draft {due_kind_label(&found.kind)} run {found.run_on}" }
                                        div { {due_detail(found)} }
                                        {DueDecisionView(port.clone(), found.clone(), page.access.clone(), done)}
                                    },
                                    None => not_found("Due draft not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if error.is_none() && !waiting {
                                {not_found("Due draft not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New due draft",
                    h2 { class: "fin-h2", "New due draft" }
                    {DueScheduleView(port.clone(), page.access.clone(), done)}
                }
            }
        }
    }
}
