use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, BookAdjustment, BookAdjustmentLineInput, BookAdjustmentPage,
    BookAdjustmentPrepareInput, DecidedBookAdjustment, FinanceError, FinancePort,
    PreparedBookAdjustment, ReversedBookAdjustment, adjustment_decision_key,
    adjustment_prepare_key, adjustment_reverse_key, parse_minor, valid_date,
    validate_adjustment_decision, validate_adjustment_reverse,
    validate_book_adjustment_prepare,
};

use super::{
    AppPort, CSS, LineForm, Row, View, ctx_scope, error_line, fail_block, form_totals, head,
    join_bits, money, not_found, view,
};

pub fn adjustment_row(adjustment: &BookAdjustment) -> Row {
    Row {
        id: adjustment.id.clone(),
        title: adjustment.primary_journal_id.clone(),
        sub: join_bits(&[&adjustment.chart_id, &adjustment.status]),
        amount: format!("v{}", adjustment.version),
    }
}

pub fn adjustment_rows(page: &BookAdjustmentPage) -> Vec<Row> {
    page.items.iter().map(adjustment_row).collect()
}

pub fn adjustment_summary(page: &BookAdjustmentPage) -> String {
    join_bits(&[
        &format!("{} book adjustments", page.items.len()),
        &format!(
            "{} draft",
            page.items
                .iter()
                .filter(|item| item.status == "draft")
                .count()
        ),
        &format!(
            "{} posted",
            page.items
                .iter()
                .filter(|item| item.status == "posted")
                .count()
        ),
    ])
}

pub fn adjustment_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view book adjustments but cannot prepare one. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn adjustment_decide_basis(adjustment: &BookAdjustment) -> Option<i64> {
    if adjustment.status != "draft" {
        return None;
    }
    let version = adjustment.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_decide_adjustment(adjustment: &BookAdjustment, access: &Access) -> bool {
    adjustment_decide_basis(adjustment).is_some() && access.can_approve()
}

pub fn adjustment_decide_note(adjustment: &BookAdjustment, access: &Access) -> Option<String> {
    if can_decide_adjustment(adjustment, access) {
        None
    } else if adjustment.status == "posted" {
        Some("This book adjustment is posted. It can be reversed, not decided again.".to_owned())
    } else if adjustment.status == "rejected" {
        Some("This book adjustment was rejected and is closed.".to_owned())
    } else if adjustment.status == "reversed" {
        Some("This book adjustment was reversed and is closed.".to_owned())
    } else if adjustment.status == "draft" && !access.can_approve() {
        Some(
            "Your role can view this book adjustment but cannot decide it. Deciding needs the finance.approve permission."
                .to_owned(),
        )
    } else if adjustment.status == "draft" {
        Some("Only a draft book adjustment with a recorded version can be decided here.".to_owned())
    } else {
        Some("Only draft book adjustments can be posted or rejected here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdjustmentDecisionDraft {
    pub adjustment_id: String,
    pub expected_version: i64,
    pub post: bool,
    pub reason: String,
    pub primary_journal_id: String,
}

pub fn build_adjustment_decision(
    adjustment: &BookAdjustment,
    access: &Access,
    post: bool,
    reason: &str,
) -> Result<AdjustmentDecisionDraft, String> {
    if !can_decide_adjustment(adjustment, access) {
        return Err(adjustment_decide_note(adjustment, access)
            .unwrap_or_else(|| "Refresh the book adjustment, then decide it again.".to_owned()));
    }
    let version = adjustment_decide_basis(adjustment)
        .ok_or_else(|| "Refresh the book adjustment, then decide it again.".to_owned())?;
    validate_adjustment_decision(version, reason)?;
    Ok(AdjustmentDecisionDraft {
        adjustment_id: adjustment.id.clone(),
        expected_version: version,
        post,
        reason: reason.trim().to_owned(),
        primary_journal_id: adjustment.primary_journal_id.clone(),
    })
}

pub fn adjustment_decision_notice(
    decided: &DecidedBookAdjustment,
    draft: &AdjustmentDecisionDraft,
) -> String {
    format!(
        "Book adjustment for {} {} — server confirms status {} (version {}).",
        draft.primary_journal_id,
        if draft.post { "posted" } else { "rejected" },
        decided.status,
        decided.version
    )
}

pub fn confirm_adjustment_decision(
    decided: &DecidedBookAdjustment,
    draft: &AdjustmentDecisionDraft,
    found: &BookAdjustmentPage,
) -> Result<(), String> {
    if decided.id != draft.adjustment_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different book adjustment."
                .into(),
        );
    }
    let Some(item) = found
        .items
        .iter()
        .find(|item| item.id == draft.adjustment_id)
    else {
        return Err("Confirmation mismatch: the book adjustment was not found on re-read.".into());
    };
    if item.status != decided.status {
        return Err("Confirmation mismatch: the book adjustment status differs.".into());
    }
    if item.version != decided.version {
        return Err("Confirmation mismatch: the book adjustment version differs.".into());
    }
    if item.journal_id != decided.journal_id {
        return Err("Confirmation mismatch: the book adjustment journal differs.".into());
    }
    Ok(())
}

pub fn adjustment_reverse_basis(adjustment: &BookAdjustment) -> Option<i64> {
    if adjustment.status != "posted" {
        return None;
    }
    let version = adjustment.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_reverse_adjustment(adjustment: &BookAdjustment, access: &Access) -> bool {
    adjustment_reverse_basis(adjustment).is_some() && access.can_approve()
}

pub fn adjustment_reverse_note(adjustment: &BookAdjustment, access: &Access) -> Option<String> {
    if can_reverse_adjustment(adjustment, access) {
        None
    } else if adjustment.status == "draft" {
        Some("This book adjustment is still a draft. Post it before reversing it.".to_owned())
    } else if adjustment.status == "rejected" {
        Some("This book adjustment was rejected and cannot be reversed.".to_owned())
    } else if adjustment.status == "reversed" {
        Some("This book adjustment was already reversed and is closed.".to_owned())
    } else if adjustment.status == "posted" && !access.can_approve() {
        Some(
            "Your role can view this book adjustment but cannot reverse it. Reversing needs the finance.approve permission."
                .to_owned(),
        )
    } else if adjustment.status == "posted" {
        Some(
            "Only a posted book adjustment with a recorded version can be reversed here."
                .to_owned(),
        )
    } else {
        Some("Only posted book adjustments can be reversed here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdjustmentReverseDraft {
    pub adjustment_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
    pub primary_journal_id: String,
}

pub fn build_adjustment_reverse(
    adjustment: &BookAdjustment,
    access: &Access,
    reason: &str,
    period_id: &str,
    entry_date: &str,
) -> Result<AdjustmentReverseDraft, String> {
    if !can_reverse_adjustment(adjustment, access) {
        return Err(adjustment_reverse_note(adjustment, access)
            .unwrap_or_else(|| "Refresh the book adjustment, then reverse it again.".to_owned()));
    }
    let version = adjustment_reverse_basis(adjustment)
        .ok_or_else(|| "Refresh the book adjustment, then reverse it again.".to_owned())?;
    validate_adjustment_reverse(version, reason, period_id, entry_date)?;
    Ok(AdjustmentReverseDraft {
        adjustment_id: adjustment.id.clone(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        primary_journal_id: adjustment.primary_journal_id.clone(),
    })
}

pub fn adjustment_reverse_notice(
    reversed: &ReversedBookAdjustment,
    draft: &AdjustmentReverseDraft,
) -> String {
    format!(
        "Book adjustment for {} reversed — server confirms status {} (version {}), reversal journal {}.",
        draft.primary_journal_id, reversed.status, reversed.version, reversed.reversal_journal_id
    )
}

pub fn confirm_adjustment_reverse(
    reversed: &ReversedBookAdjustment,
    draft: &AdjustmentReverseDraft,
    found: &BookAdjustmentPage,
) -> Result<(), String> {
    if reversed.id != draft.adjustment_id {
        return Err(
            "Confirmation mismatch: the confirmed reversal is for a different book adjustment."
                .into(),
        );
    }
    let Some(item) = found
        .items
        .iter()
        .find(|item| item.id == draft.adjustment_id)
    else {
        return Err("Confirmation mismatch: the book adjustment was not found on re-read.".into());
    };
    if item.status != reversed.status {
        return Err("Confirmation mismatch: the book adjustment status differs.".into());
    }
    if item.version != reversed.version {
        return Err("Confirmation mismatch: the book adjustment version differs.".into());
    }
    if item.reversal_journal_id.as_deref() != Some(reversed.reversal_journal_id.as_str()) {
        return Err("Confirmation mismatch: the book adjustment reversal journal differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdjustmentPrepareDraft {
    pub input: BookAdjustmentPrepareInput,
}

pub fn build_adjustment_prepare(
    access: &Access,
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    primary_journal_id: &str,
    reason: &str,
    lines: &[LineForm],
) -> Result<AdjustmentPrepareDraft, String> {
    if let Some(note) = adjustment_write_note(access) {
        return Err(note);
    }
    if chart_id.trim().is_empty() {
        return Err("Choose a chart.".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose a period.".into());
    }
    if primary_journal_id.trim().is_empty() {
        return Err("Choose the primary journal to adjust.".into());
    }
    if !valid_date(entry_date.trim()) {
        return Err("Use a valid entry date (YYYY-MM-DD).".into());
    }
    if !(2..=500).contains(&lines.len()) {
        return Err("A book adjustment needs at least two lines.".into());
    }
    let mut draft_lines = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        if line.account_id.trim().is_empty() {
            return Err(format!("Line {}: choose an account.", index + 1));
        }
        if line.description.chars().count() > 500 {
            return Err(format!("Line {}: description is too long.", index + 1));
        }
        let debit = if line.debit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.debit).ok_or_else(|| {
                format!(
                    "Line {}: debit must use at most two decimal places.",
                    index + 1
                )
            })?
        };
        let credit = if line.credit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.credit).ok_or_else(|| {
                format!(
                    "Line {}: credit must use at most two decimal places.",
                    index + 1
                )
            })?
        };
        if (debit > 0) == (credit > 0) {
            return Err(format!(
                "Line {}: enter exactly one of debit or credit.",
                index + 1
            ));
        }
        let description = line.description.trim().to_owned();
        draft_lines.push(BookAdjustmentLineInput {
            account_id: line.account_id.trim().to_owned(),
            description: if description.is_empty() {
                None
            } else {
                Some(description)
            },
            debit_minor: debit,
            credit_minor: credit,
        });
    }
    let input = BookAdjustmentPrepareInput {
        chart_id: chart_id.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        lines: draft_lines,
        primary_journal_id: primary_journal_id.trim().to_owned(),
        reason: reason.trim().to_owned(),
    };
    validate_book_adjustment_prepare(&input)?;
    Ok(AdjustmentPrepareDraft { input })
}

pub fn adjustment_prepare_notice(
    prepared: &PreparedBookAdjustment,
    draft: &AdjustmentPrepareDraft,
) -> String {
    format!(
        "Book adjustment for {} prepared — server confirms status {} (version {}), {} lines.",
        draft.input.primary_journal_id,
        prepared.status,
        prepared.version,
        draft.input.lines.len()
    )
}

pub fn confirm_adjustment_prepare(
    prepared: &PreparedBookAdjustment,
    draft: &AdjustmentPrepareDraft,
    found: &BookAdjustmentPage,
) -> Result<(), String> {
    let Some(item) = found.items.iter().find(|item| item.id == prepared.id) else {
        return Err("Confirmation mismatch: the book adjustment was not found on re-read.".into());
    };
    if item.status != prepared.status {
        return Err("Confirmation mismatch: the book adjustment status differs.".into());
    }
    if item.version != prepared.version {
        return Err("Confirmation mismatch: the book adjustment version differs.".into());
    }
    if item.chart_id != draft.input.chart_id
        || item.primary_journal_id != draft.input.primary_journal_id
        || item.source_hash != prepared.source_hash
    {
        return Err("Confirmation mismatch: the book adjustment source differs.".into());
    }
    Ok(())
}

fn adjustment_detail(adjustment: &BookAdjustment) -> Element {
    let journal = adjustment.journal_id.as_deref().unwrap_or("Not posted");
    let reversal = adjustment
        .reversal_journal_id
        .as_deref()
        .unwrap_or("Not reversed");
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Primary journal" } dd { "{adjustment.primary_journal_id}" } }
            div { class: "fin-field", dt { "Chart" } dd { "{adjustment.chart_id}" } }
            div { class: "fin-field", dt { "Source version" } dd { "{adjustment.source_version}" } }
            div { class: "fin-field", dt { "Status" } dd { "{adjustment.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{adjustment.version}" } }
            div { class: "fin-field", dt { "Adjustment journal" } dd { "{journal}" } }
            div { class: "fin-field", dt { "Reversal journal" } dd { "{reversal}" } }
            div { class: "fin-field", dt { "Reason" } dd { "{adjustment.reason}" } }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAdjustmentPrepare {
    input: AdjustmentPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AdjustmentPrepareAttempt {
    key: String,
    input: AdjustmentPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AdjustmentPrepareReceipt {
    prepared: PreparedBookAdjustment,
    input: AdjustmentPrepareDraft,
}

fn held_adjustment_prepare_uncertain(
    held: Option<&PreparedAdjustmentPrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_adjustment_prepare_line(held: &PreparedAdjustmentPrepare) -> String {
    format!(
        "Result unknown: this book adjustment for {} may already have been prepared. Try again resends exactly this adjustment under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the book adjustments list, or reload, to see whether it landed before changing anything.",
        held.input.input.primary_journal_id
    )
}

fn AdjustmentPrepareView(
    port: Arc<dyn FinancePort>,
    access: Access,
    done: Callback<()>,
) -> Element {
    if access.can_write() {
        AdjustmentPrepareForm(port, access, done)
    } else {
        match adjustment_write_note(&access) {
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
fn AdjustmentPrepareForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    done: Callback<()>,
) -> Element {
    let mut chart_in = use_signal(String::new);
    let mut period_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut primary_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut lines_sig = use_signal(|| vec![LineForm::blank(), LineForm::blank()]);
    let mut prepared = use_signal(|| None::<PreparedAdjustmentPrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AdjustmentPrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AdjustmentPrepareReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_book_adjustment(&a.input.input, &a.key).await,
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
            Ok(prepared_adj) => {
                latched_uncertain.set(false);
                receipt.set(Some(AdjustmentPrepareReceipt {
                    prepared: prepared_adj,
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
                Some(_) => Some(p.list_book_adjustments().await),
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
        if held_adjustment_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_adjustment_prepare_line(held_item)));
            }
            return;
        }
        match build_adjustment_prepare(
            &access_prepare,
            &chart_in.read().clone(),
            &period_in.read().clone(),
            &date_in.read().clone(),
            &primary_in.read().clone(),
            &reason_in.read().clone(),
            &lines_sig.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| adjustment_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedAdjustmentPrepare { input, key }));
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
        attempt.set(Some(AdjustmentPrepareAttempt {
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
    let add_line = Callback::new(move |_: ()| {
        if attempt.read().is_some() || *latched_uncertain.read() {
            return;
        }
        let mut rows = lines_sig.write();
        if rows.len() < 500 {
            rows.push(LineForm::blank());
        }
        drop(rows);
        reset_prepared.call(());
    });
    let chart_now = chart_in.read().clone();
    let period_now = period_in.read().clone();
    let date_now = date_in.read().clone();
    let primary_now = primary_in.read().clone();
    let reason_now = reason_in.read().clone();
    let lines_now = lines_sig.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_adjustment_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let totals = form_totals(&lines_now);
    let balance_text = totals
        .map(|(debit, _)| format!("Debits and credits balance at {}.", money(debit, "")))
        .unwrap_or_default();
    let totals_text = totals
        .map(|(debit, credit)| {
            format!(
                "Debits {} · Credits {}",
                money(debit, ""),
                money(credit, "")
            )
        })
        .unwrap_or_default();
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare a book adjustment" }
            p { class: "fin-muted", "Preparing drafts secondary-book lines against one posted primary journal. It requires finance.write — the server re-checks the chart, period, source journal and accounts and refuses changed evidence. A reviewer posts or rejects the draft afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This book adjustment was prepared below. It appears in the list above as a draft." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-adj-chart", "Secondary chart id" }
                input {
                    id: "fin-adj-chart",
                    class: "fin-input",
                    value: "{chart_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        chart_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-adj-period", "Period id" }
                input {
                    id: "fin-adj-period",
                    class: "fin-input",
                    value: "{period_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        period_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-adj-date", "Entry date" }
                input {
                    id: "fin-adj-date",
                    class: "fin-input",
                    value: "{date_now}",
                    placeholder: "YYYY-MM-DD",
                    disabled: busy || locked,
                    oninput: move |event| {
                        date_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-adj-primary", "Primary journal id" }
                input {
                    id: "fin-adj-primary",
                    class: "fin-input",
                    value: "{primary_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        primary_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-adj-reason", "Reason" }
                input {
                    id: "fin-adj-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                for (index, line) in lines_now.clone().iter().enumerate() {
                    div { class: "fin-line", key: "{index}",
                        div { class: "fin-line-head",
                            span { class: "fin-line-title", "Line {index + 1}" }
                            button {
                                class: "fin-remove",
                                disabled: busy || locked || lines_now.len() <= 2,
                                aria_label: "Remove line {index + 1}",
                                onclick: move |_| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if index < rows.len() {
                                            rows.remove(index);
                                        }
                                    }
                                    reset_prepared.call(());
                                },
                                "Remove"
                            }
                        }
                        label { class: "fin-label", r#for: "fin-adj-line-account-{index}", "Account id" }
                        input {
                            id: "fin-adj-line-account-{index}",
                            class: "fin-input",
                            value: "{line.account_id}",
                            disabled: busy || locked,
                            oninput: move |event| {
                                {
                                    let mut rows = lines_sig.write();
                                    if let Some(row) = rows.get_mut(index) {
                                        row.account_id = event.value();
                                    }
                                }
                                reset_prepared.call(());
                            },
                        }
                        div { class: "fin-line-grid",
                            div {
                                label { class: "fin-label", r#for: "fin-adj-line-desc-{index}", "Description" }
                                input {
                                    id: "fin-adj-line-desc-{index}",
                                    class: "fin-input",
                                    value: "{line.description}",
                                    disabled: busy || locked,
                                    oninput: move |event| {
                                        {
                                            let mut rows = lines_sig.write();
                                            if let Some(row) = rows.get_mut(index) {
                                                row.description = event.value();
                                            }
                                        }
                                        reset_prepared.call(());
                                    },
                                }
                            }
                            div {
                                label { class: "fin-label", r#for: "fin-adj-line-debit-{index}", "Debit" }
                                input {
                                    id: "fin-adj-line-debit-{index}",
                                    class: "fin-input",
                                    inputmode: "decimal",
                                    value: "{line.debit}",
                                    placeholder: "0.00",
                                    disabled: busy || locked,
                                    oninput: move |event| {
                                        {
                                            let mut rows = lines_sig.write();
                                            if let Some(row) = rows.get_mut(index) {
                                                row.debit = event.value();
                                            }
                                        }
                                        reset_prepared.call(());
                                    },
                                }
                            }
                            div {
                                label { class: "fin-label", r#for: "fin-adj-line-credit-{index}", "Credit" }
                                input {
                                    id: "fin-adj-line-credit-{index}",
                                    class: "fin-input",
                                    inputmode: "decimal",
                                    value: "{line.credit}",
                                    placeholder: "0.00",
                                    disabled: busy || locked,
                                    oninput: move |event| {
                                        {
                                            let mut rows = lines_sig.write();
                                            if let Some(row) = rows.get_mut(index) {
                                                row.credit = event.value();
                                            }
                                        }
                                        reset_prepared.call(());
                                    },
                                }
                            }
                            div {}
                        }
                    }
                }
                button {
                    class: "fin-btn fin-btn-ghost",
                    disabled: busy || locked || lines_now.len() >= 500,
                    onclick: move |_| add_line.call(()),
                    "Add line"
                }
                if let Some((debit, credit)) = totals {
                    if debit > 0 && debit == credit {
                        p { class: "fin-balance-ok", role: "status", aria_live: "polite", "{balance_text}" }
                    } else {
                        p { class: "fin-totals", aria_live: "polite", "{totals_text}" }
                    }
                } else {
                    p { class: "fin-muted", "Amounts use at most two decimal places." }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare book adjustment"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending book adjustment…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared book adjustment" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Primary journal" } dd { "{current.input.input.primary_journal_id}" } }
                            div { class: "fin-field", dt { "Chart" } dd { "{current.input.input.chart_id}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Lines" } dd { "{current.input.input.lines.len()}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this adjustment. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare book adjustment" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh book adjustments"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_adjustment_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this adjustment, so no draft was created. Try again resends exactly this adjustment under the same reference; editing any field discards it." }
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
                                            "Refresh book adjustments"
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
                    p { class: "fin-void-title", "Book adjustment prepared" }
                    p { class: "fin-balance-ok", role: "status", "{adjustment_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Primary journal" } dd { "{current_receipt.input.input.primary_journal_id}" } }
                        div { class: "fin-field", dt { "Chart" } dd { "{current_receipt.input.input.chart_id}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.prepared.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the book adjustments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The book adjustment was prepared, but the book adjustments could not be re-read ({error_line(error)}). Reopen the book adjustments list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_adjustment_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the prepared book adjustment appears in the list with this source." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the book adjustments list before doing anything else with it." }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdjustmentActionKind {
    Post,
    Reject,
    Reverse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAdjustmentAction {
    kind: AdjustmentActionKind,
    decision: Option<AdjustmentDecisionDraft>,
    reverse: Option<AdjustmentReverseDraft>,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AdjustmentActionAttempt {
    key: String,
    prepared: PreparedAdjustmentAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AdjustmentActionResult {
    Decided(Result<DecidedBookAdjustment, FinanceError>),
    Reversed(Result<ReversedBookAdjustment, FinanceError>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AdjustmentActionReceipt {
    kind: AdjustmentActionKind,
    decided: Option<(DecidedBookAdjustment, AdjustmentDecisionDraft)>,
    reversed: Option<(ReversedBookAdjustment, AdjustmentReverseDraft)>,
}

fn adjustment_action_label(kind: AdjustmentActionKind) -> &'static str {
    match kind {
        AdjustmentActionKind::Post => "posting",
        AdjustmentActionKind::Reject => "rejection",
        AdjustmentActionKind::Reverse => "reversal",
    }
}

fn held_adjustment_action_uncertain(
    held: Option<&PreparedAdjustmentAction>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_adjustment_action_line(held: &PreparedAdjustmentAction) -> String {
    format!(
        "Result unknown: this book adjustment {} may already have applied. Try again resends exactly this {} under the same reference, so it cannot apply twice. Terms are locked until this resolves — check the book adjustments list, or reload, to see whether it landed before changing anything.",
        adjustment_action_label(held.kind),
        adjustment_action_label(held.kind)
    )
}

fn AdjustmentActionView(
    port: Arc<dyn FinancePort>,
    adjustment: BookAdjustment,
    access: Access,
    done: Callback<()>,
) -> Element {
    if can_decide_adjustment(&adjustment, &access) || can_reverse_adjustment(&adjustment, &access) {
        AdjustmentActionForm(port, adjustment, access, done)
    } else {
        let note = if adjustment.status == "posted" {
            adjustment_reverse_note(&adjustment, &access)
        } else {
            adjustment_decide_note(&adjustment, &access)
        };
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
fn AdjustmentActionForm(
    port: Arc<dyn FinancePort>,
    adjustment: BookAdjustment,
    access: Access,
    done: Callback<()>,
) -> Element {
    let adjustment_id = adjustment.id.clone();
    let heading = format!("for {}", adjustment.primary_journal_id);
    let version = adjustment.version;
    let is_draft = adjustment.status == "draft";
    let mut reason_in = use_signal(String::new);
    let mut period_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedAdjustmentAction>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AdjustmentActionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AdjustmentActionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => {
                    let key = a.key.clone();
                    let outcome = match a.prepared.kind {
                        AdjustmentActionKind::Post => {
                            let d = a.prepared.decision.clone().expect("post draft");
                            AdjustmentActionResult::Decided(
                                p.post_book_adjustment(
                                    &d.adjustment_id,
                                    d.expected_version,
                                    &d.reason,
                                    &key,
                                )
                                .await,
                            )
                        }
                        AdjustmentActionKind::Reject => {
                            let d = a.prepared.decision.clone().expect("reject draft");
                            AdjustmentActionResult::Decided(
                                p.reject_book_adjustment(
                                    &d.adjustment_id,
                                    d.expected_version,
                                    &d.reason,
                                    &key,
                                )
                                .await,
                            )
                        }
                        AdjustmentActionKind::Reverse => {
                            let r = a.prepared.reverse.clone().expect("reverse draft");
                            AdjustmentActionResult::Reversed(
                                p.reverse_book_adjustment(
                                    &r.adjustment_id,
                                    r.expected_version,
                                    &r.reason,
                                    &r.period_id,
                                    &r.entry_date,
                                    &key,
                                )
                                .await,
                            )
                        }
                    };
                    Some((key, outcome))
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
        let (receipt_value, error_value) = match result {
            AdjustmentActionResult::Decided(Ok(decided)) => (
                Some(AdjustmentActionReceipt {
                    kind: current.prepared.kind,
                    decided: Some((
                        decided,
                        current.prepared.decision.clone().expect("decision"),
                    )),
                    reversed: None,
                }),
                None,
            ),
            AdjustmentActionResult::Reversed(Ok(reversed)) => (
                Some(AdjustmentActionReceipt {
                    kind: current.prepared.kind,
                    decided: None,
                    reversed: Some((reversed, current.prepared.reverse.clone().expect("reverse"))),
                }),
                None,
            ),
            AdjustmentActionResult::Decided(Err(error)) => (None, Some(error)),
            AdjustmentActionResult::Reversed(Err(error)) => (None, Some(error)),
        };
        match (receipt_value, error_value) {
            (Some(value), None) => {
                latched_uncertain.set(false);
                receipt.set(Some(value));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            (None, Some(error)) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
            _ => {}
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.list_book_adjustments().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let adjustment_prepare = adjustment.clone();
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |kind: AdjustmentActionKind| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_adjustment_action_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_adjustment_action_line(held_item)));
            }
            return;
        }
        let reason_now = reason_in.read().clone();
        let built = match kind {
            AdjustmentActionKind::Post => {
                build_adjustment_decision(&adjustment_prepare, &access_prepare, true, &reason_now)
                    .map(|d| (Some(d), None))
            }
            AdjustmentActionKind::Reject => {
                build_adjustment_decision(&adjustment_prepare, &access_prepare, false, &reason_now)
                    .map(|d| (Some(d), None))
            }
            AdjustmentActionKind::Reverse => build_adjustment_reverse(
                &adjustment_prepare,
                &access_prepare,
                &reason_now,
                &period_in.read().clone(),
                &date_in.read().clone(),
            )
            .map(|d| (None, Some(d))),
        };
        match built {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok((decision, reverse)) => {
                let nonce_key = erpx_client::new_intent_nonce().and_then(|nonce| match kind {
                    AdjustmentActionKind::Post => adjustment_decision_key(true, &nonce),
                    AdjustmentActionKind::Reject => adjustment_decision_key(false, &nonce),
                    AdjustmentActionKind::Reverse => adjustment_reverse_key(&nonce),
                });
                match nonce_key {
                    Some(key) => {
                        prepared.set(Some(PreparedAdjustmentAction {
                            kind,
                            decision,
                            reverse,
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
        attempt.set(Some(AdjustmentActionAttempt {
            key: current.key.clone(),
            prepared: current,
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
    let period_now = period_in.read().clone();
    let date_now = date_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_adjustment_action_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let prepared_reason = prepared_now
        .as_ref()
        .and_then(|current| current.decision.as_ref().map(|d| d.reason.clone()))
        .or_else(|| {
            prepared_now
                .as_ref()
                .and_then(|current| current.reverse.as_ref().map(|d| d.reason.clone()))
        })
        .unwrap_or_default();
    let prepared_version = prepared_now
        .as_ref()
        .and_then(|current| current.decision.as_ref().map(|d| d.expected_version))
        .or_else(|| {
            prepared_now
                .as_ref()
                .and_then(|current| current.reverse.as_ref().map(|d| d.expected_version))
        })
        .unwrap_or(version);
    let prepared_period = prepared_now
        .as_ref()
        .and_then(|current| current.reverse.as_ref().map(|d| d.period_id.clone()))
        .unwrap_or_default();
    let prepared_date = prepared_now
        .as_ref()
        .and_then(|current| current.reverse.as_ref().map(|d| d.entry_date.clone()))
        .unwrap_or_default();
    let receipt_notice = receipt_now.as_ref().map(|current| match &current.reversed {
        Some((reversed, draft)) => adjustment_reverse_notice(reversed, draft),
        None => {
            let (decided, draft) = current.decided.as_ref().expect("decision receipt");
            adjustment_decision_notice(decided, draft)
        }
    });
    let receipt_confirm = receipt_now
        .as_ref()
        .and_then(|current| match (*receipt_got).as_ref() {
            Some(Some(Ok(found))) => Some(match &current.reversed {
                Some((reversed, draft)) => confirm_adjustment_reverse(reversed, draft, found),
                None => {
                    let (decided, draft) = current.decided.as_ref().expect("decision receipt");
                    confirm_adjustment_decision(decided, draft, found)
                }
            }),
            _ => None,
        });
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this book adjustment" }
            p { class: "fin-muted", "Acting applies to book adjustment {adjustment_id} {heading} (version {version}). It requires finance.approve — the server re-checks it and refuses if the adjustment changed since it was loaded. Posting writes the secondary-book journal; reversing a posted adjustment writes the owned reversal." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This book adjustment was acted on below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-adj-action-reason", "Decision reason" }
                input {
                    id: "fin-adj-action-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if !is_draft {
                    label { class: "fin-label", r#for: "fin-adj-action-period", "Reversal period id" }
                    input {
                        id: "fin-adj-action-period",
                        class: "fin-input",
                        value: "{period_now}",
                        disabled: busy || locked,
                        oninput: move |event| {
                            period_in.set(event.value());
                            reset_prepared.call(());
                        },
                    }
                    label { class: "fin-label", r#for: "fin-adj-action-date", "Reversal entry date" }
                    input {
                        id: "fin-adj-action-date",
                        class: "fin-input",
                        value: "{date_now}",
                        placeholder: "YYYY-MM-DD",
                        disabled: busy || locked,
                        oninput: move |event| {
                            date_in.set(event.value());
                            reset_prepared.call(());
                        },
                    }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if is_draft {
                            button {
                                class: "fin-btn",
                                disabled: busy || locked,
                                onclick: move |_| prepare_cb.call(AdjustmentActionKind::Post),
                                "Prepare post"
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy || locked,
                                onclick: move |_| prepare_cb.call(AdjustmentActionKind::Reject),
                                "Prepare reject"
                            }
                        } else {
                            button {
                                class: "fin-btn",
                                disabled: busy || locked,
                                onclick: move |_| prepare_cb.call(AdjustmentActionKind::Reverse),
                                "Prepare reversal"
                            }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared action" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Book adjustment" } dd { "{adjustment_id} {heading}" } }
                            div { class: "fin-field", dt { "Action" } dd { "{adjustment_action_label(current.kind)}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{prepared_reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{prepared_version}" } }
                            if current.kind == AdjustmentActionKind::Reverse {
                                div { class: "fin-field", dt { "Reversal period" } dd { "{prepared_period}" } }
                                div { class: "fin-field", dt { "Reversal date" } dd { "{prepared_date}" } }
                            }
                        }
                        p { class: "fin-muted", "Acting uses the secure reference held for this prepared action. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Sending…" } else { match current.kind {
                                    AdjustmentActionKind::Post => "Post book adjustment",
                                    AdjustmentActionKind::Reject => "Reject book adjustment",
                                    AdjustmentActionKind::Reverse => "Reverse book adjustment",
                                } }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh book adjustment"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_adjustment_action_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this action, so the book adjustment is unchanged. Try again resends exactly this action under the same reference; editing any field discards it." }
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
                                            "Refresh book adjustment"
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
                    p { class: "fin-void-title", "Book adjustment acted on" }
                    if let Some(notice) = &receipt_notice {
                        p { class: "fin-balance-ok", role: "status", "{notice}" }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the book adjustments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The book adjustment was acted on, but the book adjustments could not be re-read ({error_line(error)}). Reopen the book adjustments list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(_found))) => match &receipt_confirm {
                            Some(Ok(())) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the book adjustment appears in the list with this outcome." }
                            },
                            Some(Err(message)) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the book adjustments list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                            None => rsx! {},
                        },
                    }
                    p { class: "fin-muted", "Action {adjustment_action_label(current_receipt.kind)} confirmed for book adjustment {adjustment_id}." }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BookAdjustments(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            BookAdjustmentsBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn BookAdjustmentsBodyView(port: AppPort, holding_slug: String) -> Element {
    BookAdjustmentsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn BookAdjustmentsBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let adjustments = use_resource(move || {
        let p = first.clone();
        async move { p.list_book_adjustments().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = adjustments.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (adjustment_rows(page), Some(page.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = adjustments;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = adjustments;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Book adjustments", &holding_slug)}
            section { class: "fin-card", aria_label: "Book adjustments",
                h2 { class: "fin-h2", "Book adjustments" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{adjustment_summary(page)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No book adjustments yet" }
                        p { class: "fin-muted", "Secondary-book corrections will appear here as soon as they are prepared." }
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
                section { class: "fin-card", aria_label: "Book adjustment",
                    match &data {
                        Some(page) => {
                            let found = page.items.iter().find(|item| &item.id == id);
                            rsx! {
                                match found {
                                    Some(item) => rsx! {
                                        h2 { class: "fin-h2", "Book adjustment for {item.primary_journal_id}" }
                                        div { {adjustment_detail(item)} }
                                        {AdjustmentActionView(port.clone(), item.clone(), page.access.clone(), done)}
                                    },
                                    None => not_found("Book adjustment not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if error.is_none() && !waiting {
                                {not_found("Book adjustment not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New book adjustment",
                    h2 { class: "fin-h2", "New book adjustment" }
                    {AdjustmentPrepareView(port.clone(), page.access.clone(), done)}
                }
            }
        }
    }
}
