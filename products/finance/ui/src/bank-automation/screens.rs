use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, AccountRef, BankAutomationTxn, BankAutomationWorkspace, BankCashLine,
    BankCsvImportInput, BankCsvMappingInput, BankMatchGroup, BankMatchGroupInput,
    BankMatchSuggestion, BankStatementImportInput,
    BankStatementRowInput, ChartRef,
    CreatedBankCsvMapping, DecidedBankMatchGroup, FinanceError, FinancePort, ImportedBankCsv,
    ImportedBankStatement, ProposedBankMatchGroup, bank_csv_import_key, bank_csv_mapping_key,
    bank_match_decide_key, bank_match_propose_key, bank_statement_import_key,
    validate_bank_csv_import, validate_bank_csv_mapping, validate_bank_match_decision,
    validate_bank_match_group, validate_bank_statement_import,
};

use super::{
    AppPort, CSS, View, bank_automation_denied_note, bank_automation_scope_visible,
    ctx_scope, error_line, fail_block, fixed_same_user, head, money, not_found, view,
};

pub fn bank_txn_row(txn: &BankAutomationTxn, selected: bool) -> String {
    format!(
        "{} | {} | {} | {} | {}",
        if selected { "selected" } else { "bank movement" },
        txn.transaction_date,
        txn.external_id,
        txn.description,
        money(txn.amount_minor, &txn.currency)
    )
}

pub fn bank_cash_line_row(line: &BankCashLine, selected: bool) -> String {
    format!(
        "{} | {} | {} | net {} | journal {}",
        if selected { "selected" } else { "cash line" },
        line.entry_date,
        line.description,
        money(line.debit_minor - line.credit_minor, &line.currency),
        line.journal_number
    )
}

pub fn bank_suggestion_key(suggestion: &BankMatchSuggestion) -> String {
    suggestion.bank_transaction_ids.join(",")
}

pub fn bank_suggestion_label(suggestion: &BankMatchSuggestion) -> String {
    match suggestion.confidence.as_str() {
        "amount_date" => format!(
            "Exact amount and date match · {} · {} cash line(s)",
            suggestion.amount,
            suggestion.journal_line_ids.len()
        ),
        "same_day_total" => format!(
            "Same-day total match · {} · {} cash line(s)",
            suggestion.amount,
            suggestion.journal_line_ids.len()
        ),
        _ => format!(
            "Needs review · {} · no unique matching amount",
            suggestion.amount
        ),
    }
}

pub fn bank_group_row(group: &BankMatchGroup) -> String {
    format!(
        "{} · {} · {} · v{} · proposed by {}",
        group.id, group.currency, group.status, group.version, group.proposed_by
    )
}

pub fn can_create_bank_mapping(access: &Access) -> bool {
    access.write
}

pub fn can_import_bank_csv(access: &Access, workspace: &BankAutomationWorkspace) -> bool {
    access.write && !workspace.mappings.is_empty()
}

pub fn can_propose_bank_match(access: &Access) -> bool {
    access.write
}

pub fn can_decide_bank_match(
    group: &BankMatchGroup,
    access: &Access,
    viewer_id: Option<&str>,
    action: &str,
) -> bool {
    match action {
        "confirm" | "reject" => {
            access.approve
                && group.status == "proposed"
                && viewer_id.is_some()
                && !fixed_same_user(viewer_id, &group.proposed_by)
        }
        "reverse" => access.approve && group.status == "matched",
        _ => false,
    }
}

pub fn build_bank_csv_mapping(
    access: &Access,
    name: &str,
    external_id: &str,
    transaction_date: &str,
    description: &str,
    amount: &str,
    currency: &str,
    date_format: &str,
) -> Result<BankCsvMappingInput, String> {
    if !can_create_bank_mapping(access) {
        return Err("read-only access cannot save a bank CSV mapping".to_string());
    }
    let optional = |text: &str| {
        if text.trim().is_empty() {
            None
        } else {
            Some(text.trim().to_string())
        }
    };
    let input = BankCsvMappingInput {
        name: name.to_string(),
        external_id: external_id.to_string(),
        transaction_date: transaction_date.to_string(),
        description: optional(description),
        amount: amount.to_string(),
        currency: optional(currency),
        date_format: if date_format.trim().is_empty() {
            None
        } else {
            Some(date_format.trim().to_string())
        },
    };
    validate_bank_csv_mapping(&input)?;
    Ok(input)
}

pub fn build_bank_csv_import(
    access: &Access,
    workspace: &BankAutomationWorkspace,
    mapping_id: &str,
    bank_account_id: &str,
    statement_number: &str,
    statement_date: &str,
    opening: &str,
    closing: &str,
    csv: &str,
) -> Result<BankCsvImportInput, String> {
    if !can_import_bank_csv(access, workspace) {
        return Err("saving a CSV mapping with write access is needed before importing".to_string());
    }
    let input = BankCsvImportInput {
        mapping_id: mapping_id.to_string(),
        bank_account_id: bank_account_id.to_string(),
        statement_number: statement_number.to_string(),
        statement_date: statement_date.to_string(),
        opening: opening.to_string(),
        closing: closing.to_string(),
        csv: csv.to_string(),
    };
    validate_bank_csv_import(&input)?;
    Ok(input)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankStatementRowDraft {
    pub external_id: String,
    pub transaction_date: String,
    pub description: String,
    pub amount: String,
}

pub fn can_import_bank_statement(access: &Access) -> bool {
    access.can_write()
}

pub fn build_bank_statement_import(
    access: &Access,
    accounts: &[AccountRef],
    bank_account: &str,
    statement_number: &str,
    statement_date: &str,
    opening: &str,
    closing: &str,
    rows: &[BankStatementRowDraft],
) -> Result<BankStatementImportInput, String> {
    if !can_import_bank_statement(access) {
        return Err(
            "Your role can view bank data but cannot import statements. Importing needs finance write access."
                .to_string(),
        );
    }
    let account = accounts
        .iter()
        .find(|account| account.id == bank_account.trim())
        .ok_or_else(|| "Choose a bank ledger account.".to_string())?;
    let currency = account
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "The chosen bank account has no currency.".to_string())?
        .to_owned();
    let input = BankStatementImportInput {
        bank_account: bank_account.to_string(),
        statement_number: statement_number.to_string(),
        statement_date: statement_date.to_string(),
        opening: opening.to_string(),
        closing: closing.to_string(),
        rows: rows
            .iter()
            .map(|row| BankStatementRowInput {
                external_id: row.external_id.clone(),
                transaction_date: row.transaction_date.clone(),
                description: {
                    let text = row.description.trim();
                    if text.is_empty() {
                        None
                    } else {
                        Some(text.to_owned())
                    }
                },
                amount: row.amount.clone(),
                currency: currency.clone(),
            })
            .collect(),
    };
    validate_bank_statement_import(&input)?;
    Ok(input)
}

pub fn confirm_bank_statement_import(imported: &ImportedBankStatement) -> bool {
    !imported.id.trim().is_empty() && imported.status == "imported" && imported.imported >= 1
}

pub fn bank_statement_import_notice(imported: &ImportedBankStatement) -> String {
    format!(
        "Statement imported — {} movements.",
        imported.imported
    )
}

pub fn build_bank_match_propose(
    access: &Access,
    bank_transaction_ids: Vec<String>,
    journal_line_ids: Vec<String>,
    reason: &str,
) -> Result<BankMatchGroupInput, String> {
    if !can_propose_bank_match(access) {
        return Err("read-only access cannot prepare a bank match".to_string());
    }
    let input = BankMatchGroupInput {
        bank_transaction_ids,
        journal_line_ids,
        reason: reason.to_string(),
    };
    validate_bank_match_group(&input)?;
    Ok(input)
}

pub fn build_bank_match_decide(
    group: &BankMatchGroup,
    access: &Access,
    viewer_id: Option<&str>,
    action: &str,
    reason: &str,
) -> Result<String, String> {
    if !can_decide_bank_match(group, access, viewer_id, action) {
        return Err("this bank match review is not available for the current group".to_string());
    }
    validate_bank_match_decision(group.version, reason)?;
    Ok(action.to_string())
}

pub fn confirm_bank_csv_mapping(
    created: &CreatedBankCsvMapping,
    workspace: &BankAutomationWorkspace,
) -> bool {
    workspace.mappings.iter().any(|mapping| mapping.id == created.id)
}

pub fn confirm_bank_csv_import(
    imported: &ImportedBankCsv,
    _workspace: &BankAutomationWorkspace,
) -> bool {
    imported.id.trim().len() > 0 && imported.status == "imported"
}

pub fn confirm_bank_match_propose(
    proposed: &ProposedBankMatchGroup,
    workspace: &BankAutomationWorkspace,
) -> bool {
    workspace.groups.iter().any(|group| {
        group.id == proposed.id && group.status == "proposed" && group.version == proposed.version
    })
}

pub fn confirm_bank_match_decide(
    decided: &DecidedBankMatchGroup,
    group: &BankMatchGroup,
    workspace: &BankAutomationWorkspace,
) -> bool {
    decided.id == group.id
        && workspace.groups.iter().any(|item| {
            item.id == decided.id
                && item.version == decided.version
                && item.status == decided.status
        })
}

pub fn held_bank_automation_line(workspace: &BankAutomationWorkspace) -> String {
    format!(
        "{} saved mappings; {} unmatched bank movements; {} open cash lines; {} match groups",
        workspace.mappings.len(),
        workspace.rows.len(),
        workspace.targets.len(),
        workspace.groups.len()
    )
}

pub fn uncertain_bank_automation_line(key: &str) -> String {
    format!("Outcome unknown for key {}; re-read the workspace before resubmitting", key)
}

pub fn bank_csv_mapping_receipt_notice(
    created: &CreatedBankCsvMapping,
    workspace: &BankAutomationWorkspace,
) -> Result<String, String> {
    if confirm_bank_csv_mapping(created, workspace) {
        Ok(format!(
            "Mapping {} saved. Refresh the workspace to see it.",
            created.id
        ))
    } else {
        Err("The mapping was saved, but the workspace could not confirm it. Refresh before doing anything else with it.".to_owned())
    }
}

pub fn bank_csv_import_receipt_notice(
    imported: &ImportedBankCsv,
    workspace: &BankAutomationWorkspace,
) -> Result<String, String> {
    if confirm_bank_csv_import(imported, workspace) {
        Ok(format!(
            "Statement {} imported — {} of {} rows imported, opening {} · closing {}. Refresh the workspace to see the movements.",
            imported.id,
            imported.imported,
            imported.rows,
            money(imported.opening_minor, ""),
            money(imported.closing_minor, "")
        ))
    } else {
        Err("The statement was imported, but the workspace could not confirm it. Refresh before doing anything else with it.".to_owned())
    }
}

pub fn bank_match_propose_receipt_notice(
    proposed: &ProposedBankMatchGroup,
    workspace: &BankAutomationWorkspace,
) -> Result<String, String> {
    if confirm_bank_match_propose(proposed, workspace) {
        Ok(format!(
            "Match group {} proposed for independent review (version {}). Refresh the workspace to see it.",
            proposed.id, proposed.version
        ))
    } else {
        Err("The match group was proposed, but the workspace could not confirm it. Refresh before doing anything else with it.".to_owned())
    }
}

pub fn bank_match_decide_receipt_notice(
    decided: &DecidedBankMatchGroup,
    group: &BankMatchGroup,
    workspace: &BankAutomationWorkspace,
) -> Result<String, String> {
    if confirm_bank_match_decide(decided, group, workspace) {
        Ok(format!(
            "Match group {} is now {} (version {}). Refresh the workspace to see it.",
            decided.id, decided.status, decided.version
        ))
    } else {
        Err("The review was saved, but the workspace could not confirm it. Refresh before doing anything else with it.".to_owned())
    }
}

#[derive(Clone)]
pub struct PreparedBankCsvMappingForm {
    pub input: BankCsvMappingInput,
    pub key: String,
}

#[derive(Clone)]
struct BankCsvMappingReceipt {
    written: CreatedBankCsvMapping,
}

fn held_bank_csv_mapping_uncertain(
    held: Option<&PreparedBankCsvMappingForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

#[allow(non_snake_case)]
fn BankCsvMappingForm(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    let mut name_in = use_signal(String::new);
    let mut external_in = use_signal(String::new);
    let mut date_col_in = use_signal(String::new);
    let mut description_in = use_signal(String::new);
    let mut amount_in = use_signal(String::new);
    let mut currency_in = use_signal(String::new);
    let mut format_in = use_signal(|| "YYYY-MM-DD".to_owned());
    let mut prepared = use_signal(|| None::<PreparedBankCsvMappingForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PreparedBankCsvMappingForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<BankCsvMappingReceipt>);
    let write_port = port.clone();
    let write_res = use_resource(move || {
        let p = write_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((a.key.clone(), p.create_bank_csv_mapping(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*write_res.read()).clone().flatten();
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
                receipt.set(Some(BankCsvMappingReceipt { written }));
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
                Some(_) => Some(
                    p.get_bank_automation_workspace(None, None, None, None, None, None)
                        .await,
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_now = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_bank_csv_mapping_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_bank_automation_line(&held_item.key)));
            }
            return;
        }
        match build_bank_csv_mapping(
            &access_now,
            &name_in.read().clone(),
            &external_in.read().clone(),
            &date_col_in.read().clone(),
            &description_in.read().clone(),
            &amount_in.read().clone(),
            &currency_in.read().clone(),
            &format_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| bank_csv_mapping_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedBankCsvMappingForm { input, key }));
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
    let name_now = name_in.read().clone();
    let external_now = external_in.read().clone();
    let date_col_now = date_col_in.read().clone();
    let description_now = description_in.read().clone();
    let amount_now = amount_in.read().clone();
    let currency_now = currency_in.read().clone();
    let format_now = format_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_bank_csv_mapping_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        section { class: "fin-card", aria_label: "Save bank CSV mapping",
            h3 { class: "fin-h2", "Save CSV mapping" }
            if !can_create_bank_mapping(&access) {
                p { class: "fin-muted", "Your role can view bank movements but cannot save CSV mappings. Saving needs the finance.write permission." }
            } else if let Some(current_receipt) = &receipt_now {
                match (*receipt_res.read()).as_ref() {
                    None => rsx! { p { class: "fin-muted", role: "status", "Confirming…" } },
                    Some(None) => rsx! {},
                    Some(Some(Err(error))) => rsx! {
                        div {
                            p { class: "fin-error", role: "alert", "The mapping was saved, but the workspace could not be re-read ({error_line(error)}). Refresh before doing anything else with it." }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                        }
                    },
                    Some(Some(Ok(ws))) => match bank_csv_mapping_receipt_notice(&current_receipt.written, ws) {
                        Ok(line) => rsx! { p { class: "fin-muted", "{line}" } },
                        Err(line) => rsx! { p { class: "fin-error", role: "alert", "{line}" } },
                    },
                }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
            } else {
                label { class: "fin-label", r#for: "fin-bank-mapping-name", "Mapping name" }
                input { id: "fin-bank-mapping-name", class: "fin-input", value: "{name_now}", disabled: busy || locked,
                    oninput: move |event| name_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-mapping-ref", "Reference column" }
                input { id: "fin-bank-mapping-ref", class: "fin-input", value: "{external_now}", disabled: busy || locked,
                    oninput: move |event| external_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-mapping-date", "Date column" }
                input { id: "fin-bank-mapping-date", class: "fin-input", value: "{date_col_now}", disabled: busy || locked,
                    oninput: move |event| date_col_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-mapping-amount", "Signed amount column" }
                input { id: "fin-bank-mapping-amount", class: "fin-input", value: "{amount_now}", disabled: busy || locked,
                    oninput: move |event| amount_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-mapping-desc", "Description column (optional)" }
                input { id: "fin-bank-mapping-desc", class: "fin-input", value: "{description_now}", disabled: busy || locked,
                    oninput: move |event| description_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-mapping-currency", "Currency column (optional)" }
                input { id: "fin-bank-mapping-currency", class: "fin-input", value: "{currency_now}", disabled: busy || locked,
                    oninput: move |event| currency_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-mapping-format", "Date format" }
                select { id: "fin-bank-mapping-format", class: "fin-select", value: "{format_now}", disabled: busy || locked,
                    onchange: move |event| format_in.set(event.value()),
                    option { value: "YYYY-MM-DD", "YYYY-MM-DD" }
                    option { value: "DD/MM/YYYY", "DD/MM/YYYY" }
                }
                if let Some(message) = &prep_error_now {
                    p { class: "fin-error", role: "alert", "{message}" }
                }
                div { class: "fin-void-actions",
                    button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare mapping" }
                }
                if let Some(current) = &prepared_now {
                    p { class: "fin-muted", "Prepared mapping {current.input.name} under reference {current.key}." }
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()), "Confirm and save" }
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
pub struct PreparedBankCsvImportForm {
    pub input: BankCsvImportInput,
    pub key: String,
}

#[derive(Clone)]
struct BankCsvImportReceipt {
    written: ImportedBankCsv,
}

fn held_bank_csv_import_uncertain(
    held: Option<&PreparedBankCsvImportForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

#[allow(non_snake_case)]
fn BankCsvImportForm(
    port: Arc<dyn FinancePort>,
    workspace: BankAutomationWorkspace,
    accounts: Vec<AccountRef>,
    done: Callback<()>,
) -> Element {
    let access = workspace.access.clone();
    let default_mapping = workspace
        .mappings
        .first()
        .map(|mapping| mapping.id.clone())
        .unwrap_or_default();
    let mut mapping_in = use_signal(move || default_mapping.clone());
    let default_account = accounts
        .first()
        .map(|account| account.id.clone())
        .unwrap_or_default();
    let mut account_in = use_signal(move || default_account.clone());
    let mut statement_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut opening_in = use_signal(String::new);
    let mut closing_in = use_signal(String::new);
    let mut csv_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedBankCsvImportForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PreparedBankCsvImportForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<BankCsvImportReceipt>);
    let write_port = port.clone();
    let write_res = use_resource(move || {
        let p = write_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((a.key.clone(), p.import_bank_csv(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*write_res.read()).clone().flatten();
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
                receipt.set(Some(BankCsvImportReceipt { written }));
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
                Some(_) => Some(
                    p.get_bank_automation_workspace(None, None, None, None, None, None)
                        .await,
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_now = workspace.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_bank_csv_import_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_bank_automation_line(&held_item.key)));
            }
            return;
        }
        match build_bank_csv_import(
            &workspace_now.access,
            &workspace_now,
            &mapping_in.read().clone(),
            &account_in.read().clone(),
            &statement_in.read().clone(),
            &date_in.read().clone(),
            &opening_in.read().clone(),
            &closing_in.read().clone(),
            &csv_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| bank_csv_import_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedBankCsvImportForm { input, key }));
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
    let mapping_now = mapping_in.read().clone();
    let account_now = account_in.read().clone();
    let statement_now = statement_in.read().clone();
    let date_now = date_in.read().clone();
    let opening_now = opening_in.read().clone();
    let closing_now = closing_in.read().clone();
    let csv_now = csv_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_bank_csv_import_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let can_import = can_import_bank_csv(&access, &workspace);
    rsx! {
        section { class: "fin-card", aria_label: "Import bank CSV",
            h3 { class: "fin-h2", "Import with saved mapping" }
            if !can_import {
                p { class: "fin-muted", "Save a CSV mapping with write access first, then import a statement with it." }
            } else if let Some(current_receipt) = &receipt_now {
                match (*receipt_res.read()).as_ref() {
                    None => rsx! { p { class: "fin-muted", role: "status", "Confirming…" } },
                    Some(None) => rsx! {},
                    Some(Some(Err(error))) => rsx! {
                        div {
                            p { class: "fin-error", role: "alert", "The statement was imported, but the workspace could not be re-read ({error_line(error)}). Refresh before doing anything else with it." }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                        }
                    },
                    Some(Some(Ok(ws))) => match bank_csv_import_receipt_notice(&current_receipt.written, ws) {
                        Ok(line) => rsx! { p { class: "fin-muted", "{line}" } },
                        Err(line) => rsx! { p { class: "fin-error", role: "alert", "{line}" } },
                    },
                }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
            } else {
                label { class: "fin-label", r#for: "fin-bank-import-mapping", "Saved mapping" }
                select { id: "fin-bank-import-mapping", class: "fin-select", value: "{mapping_now}", disabled: busy || locked,
                    onchange: move |event| mapping_in.set(event.value()),
                    for mapping in workspace.mappings.clone() {
                        option { key: "{mapping.id}", value: "{mapping.id}", "{mapping.name}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-bank-import-account", "Bank account" }
                select { id: "fin-bank-import-account", class: "fin-select", value: "{account_now}", disabled: busy || locked,
                    onchange: move |event| account_in.set(event.value()),
                    for account in accounts.clone() {
                        option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-bank-import-statement", "Statement reference" }
                input { id: "fin-bank-import-statement", class: "fin-input", value: "{statement_now}", disabled: busy || locked,
                    oninput: move |event| statement_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-import-date", "Statement date (YYYY-MM-DD)" }
                input { id: "fin-bank-import-date", class: "fin-input", value: "{date_now}", disabled: busy || locked,
                    oninput: move |event| date_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-import-opening", "Opening balance" }
                input { id: "fin-bank-import-opening", class: "fin-input", value: "{opening_now}", disabled: busy || locked,
                    oninput: move |event| opening_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-import-closing", "Closing balance" }
                input { id: "fin-bank-import-closing", class: "fin-input", value: "{closing_now}", disabled: busy || locked,
                    oninput: move |event| closing_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-import-csv", "CSV, including header" }
                textarea { id: "fin-bank-import-csv", class: "fin-input", value: "{csv_now}", disabled: busy || locked,
                    oninput: move |event| csv_in.set(event.value()) }
                if let Some(message) = &prep_error_now {
                    p { class: "fin-error", role: "alert", "{message}" }
                }
                div { class: "fin-void-actions",
                    button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare import" }
                }
                if let Some(current) = &prepared_now {
                    p { class: "fin-muted", "Prepared import of statement {current.input.statement_number} under reference {current.key}." }
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()), "Confirm and import" }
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

#[allow(non_snake_case)]
pub fn BankImport(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            BankImportBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn BankImportBodyView(port: AppPort, holding_slug: String) -> Element {
    BankImportBody(port.0, holding_slug)
}

#[derive(Clone)]
pub struct PreparedBankStatementImportForm {
    pub input: BankStatementImportInput,
    pub key: String,
}

#[derive(Clone)]
struct BankStatementImportReceipt {
    written: ImportedBankStatement,
}

fn held_bank_statement_import_uncertain(
    held: Option<&PreparedBankStatementImportForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

#[allow(non_snake_case)]
fn BankImportBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let mut chart_in = use_signal(String::new);
    let mut account_in = use_signal(String::new);
    let mut statement_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut opening_in = use_signal(String::new);
    let mut closing_in = use_signal(String::new);
    let mut rows_in = use_signal(|| {
        vec![BankStatementRowDraft {
            external_id: String::new(),
            transaction_date: String::new(),
            description: String::new(),
            amount: "0.00".to_owned(),
        }]
    });
    let mut prepared = use_signal(|| None::<PreparedBankStatementImportForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PreparedBankStatementImportForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<BankStatementImportReceipt>);
    let charts_port = port.clone();
    let charts_res = use_resource(move || {
        let p = charts_port.clone();
        async move { p.list_charts().await }
    });
    let chart_sig = chart_in;
    let accounts_port = port.clone();
    let accounts_res = use_resource(move || {
        let p = accounts_port.clone();
        async move {
            let chart = chart_sig.read().clone();
            if chart.trim().is_empty() {
                Ok(Vec::<AccountRef>::new())
            } else {
                p.list_accounts(&chart).await
            }
        }
    });
    let access_port = port.clone();
    let access_res = use_resource(move || {
        let p = access_port.clone();
        async move {
            p.list_bank_workspace(
                &crate::port::BankListFilters {
                    view: "all".to_owned(),
                    q: String::new(),
                    chart_id: None,
                },
                None,
                None,
            )
            .await
        }
    });
    use_effect(move || {
        if !chart_in.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first_chart) = charts.first() {
                let id = first_chart.id.clone();
                chart_in.set(id);
            }
        }
    });
    use_effect(move || {
        if !account_in.read().is_empty() {
            return;
        }
        if let Some(Ok(accounts)) = &*accounts_res.read() {
            if let Some(first_account) = accounts.first() {
                let id = first_account.id.clone();
                account_in.set(id);
            }
        }
    });
    let write_port = port.clone();
    let write_res = use_resource(move || {
        let p = write_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.import_bank_statement(&a.input, &a.key).await,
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
        let outcome = (*write_res.read()).clone().flatten();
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
                receipt.set(Some(BankStatementImportReceipt { written }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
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
                Some(_) => Some(
                    p.list_bank_workspace(
                        &crate::port::BankListFilters {
                            view: "all".to_owned(),
                            q: String::new(),
                            chart_id: None,
                        },
                        None,
                        None,
                    )
                    .await,
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let retry_access = Callback::new(move |_: ()| {
        let mut r = access_res;
        r.restart();
    });
    let accounts_now: Vec<AccountRef> = match view((*accounts_res.read()).as_ref()) {
        View::Ready(list) => list.clone(),
        _ => Vec::new(),
    };
    let charts_now: Vec<ChartRef> = match view((*charts_res.read()).as_ref()) {
        View::Ready(list) => list.clone(),
        _ => Vec::new(),
    };
    let charts_failed = matches!(view((*charts_res.read()).as_ref()), View::Fail(_));
    let access_got = access_res.read();
    let (access_now, access_error, access_waiting): (Option<Access>, Option<FinanceError>, bool) =
        match view((*access_got).as_ref()) {
            View::Ready(page) => (Some(page.transactions.access.clone()), None, false),
            View::Fail(error) => (None, Some(error.clone()), false),
            View::Wait => (None, None, true),
        };
    let can_import_now = access_now
        .as_ref()
        .is_some_and(|access| can_import_bank_statement(access));
    let accounts_for_prepare = accounts_now.clone();
    let access_for_prepare = access_now.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_bank_statement_import_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_bank_automation_line(&held_item.key)));
            }
            return;
        }
        let Some(access) = access_for_prepare.clone() else {
            prep_error.set(Some("Refresh the bank workspace, then try again.".to_owned()));
            prepared.set(None);
            return;
        };
        match build_bank_statement_import(
            &access,
            &accounts_for_prepare,
            &account_in.read().clone(),
            &statement_in.read().clone(),
            &date_in.read().clone(),
            &opening_in.read().clone(),
            &closing_in.read().clone(),
            &rows_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| bank_statement_import_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedBankStatementImportForm { input, key }));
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
        receipt.set(None);
        let mut r = access_res;
        r.restart();
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let add_row = Callback::new(move |_: ()| {
        let mut rows = rows_in.read().clone();
        if rows.len() < 500 {
            rows.push(BankStatementRowDraft {
                external_id: String::new(),
                transaction_date: String::new(),
                description: String::new(),
                amount: "0.00".to_owned(),
            });
            rows_in.set(rows);
        }
    });
    let chart_now = chart_in.read().clone();
    let account_now = account_in.read().clone();
    let statement_now = statement_in.read().clone();
    let date_now = date_in.read().clone();
    let opening_now = opening_in.read().clone();
    let closing_now = closing_in.read().clone();
    let rows_now = rows_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_bank_statement_import_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            { head("Import bank statement", &holding_slug) }
            section { class: "fin-card", aria_label: "Import bank statement",
                h2 { class: "fin-h2", "Import statement" }
                p { class: "fin-muted", "Receipts are positive; withdrawals are negative. Opening plus movements must equal closing." }
                if access_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &access_error {
                    { fail_block(error, retry_access) }
                }
                if access_now.is_some() && !can_import_now {
                    p { class: "fin-error", role: "alert", "Your role can view bank data but cannot import statements. Importing needs finance write access." }
                }
                if can_import_now {
                    if let Some(current_receipt) = &receipt_now {
                        match (*receipt_res.read()).as_ref() {
                            None => rsx! { p { class: "fin-muted", role: "status", "Confirming…" } },
                            Some(None) => rsx! {},
                            Some(Some(Err(error))) => rsx! {
                                div {
                                    p { class: "fin-error", role: "alert", "The statement was imported, but the bank workspace could not be re-read ({error_line(error)}). Refresh before doing anything else with it." }
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            },
                            Some(Some(Ok(_page))) => {
                                if confirm_bank_statement_import(&current_receipt.written) {
                                    rsx! { p { class: "fin-muted", "{bank_statement_import_notice(&current_receipt.written)}" } }
                                } else {
                                    rsx! { p { class: "fin-error", role: "alert", "The server confirmation did not match the prepared import. Refresh the bank workspace before doing anything else with it." } }
                                }
                            }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
                        }
                    } else {
                        label { class: "fin-label", r#for: "fin-bank-import-chart", "Chart" }
                        select { id: "fin-bank-import-chart", class: "fin-select", value: "{chart_now}", disabled: busy || locked || charts_failed,
                            onchange: move |event| { chart_in.set(event.value()); account_in.set(String::new()); },
                            option { value: "", "Choose a chart" }
                            for chart in charts_now.clone() {
                                option { key: "{chart.id}", value: "{chart.id}", "{chart.name} · {chart.base_currency}" }
                            }
                        }
                        if charts_failed {
                            p { class: "fin-muted", "Chart list unavailable. Import is disabled until charts load." }
                        }
                        label { class: "fin-label", r#for: "fin-bank-import-account2", "Bank ledger account" }
                        select { id: "fin-bank-import-account2", class: "fin-select", value: "{account_now}", disabled: busy || locked,
                            onchange: move |event| account_in.set(event.value()),
                            option { value: "", "Select account" }
                            for account in accounts_now.clone() {
                                option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name}" }
                            }
                        }
                        label { class: "fin-label", r#for: "fin-bank-import-number", "Statement number" }
                        input { id: "fin-bank-import-number", class: "fin-input", value: "{statement_now}", disabled: busy || locked,
                            oninput: move |event| statement_in.set(event.value()) }
                        label { class: "fin-label", r#for: "fin-bank-import-sdate", "Statement date (YYYY-MM-DD)" }
                        input { id: "fin-bank-import-sdate", class: "fin-input", value: "{date_now}", disabled: busy || locked,
                            oninput: move |event| date_in.set(event.value()) }
                        label { class: "fin-label", r#for: "fin-bank-import-opening2", "Opening balance" }
                        input { id: "fin-bank-import-opening2", class: "fin-input", value: "{opening_now}", disabled: busy || locked,
                            oninput: move |event| opening_in.set(event.value()) }
                        label { class: "fin-label", r#for: "fin-bank-import-closing2", "Closing balance" }
                        input { id: "fin-bank-import-closing2", class: "fin-input", value: "{closing_now}", disabled: busy || locked,
                            oninput: move |event| closing_in.set(event.value()) }
                        for (index, row) in rows_now.iter().enumerate() {
                            div { key: "{index}",
                                label { class: "fin-label", r#for: "fin-bank-import-ext-{index}", "Bank reference {index + 1}" }
                                input { id: "fin-bank-import-ext-{index}", class: "fin-input", value: "{row.external_id}", disabled: busy || locked,
                                    oninput: move |event| { let mut rows = rows_in.read().clone(); if let Some(item) = rows.get_mut(index) { item.external_id = event.value(); } rows_in.set(rows); } }
                                label { class: "fin-label", r#for: "fin-bank-import-tdate-{index}", "Transaction date {index + 1} (YYYY-MM-DD)" }
                                input { id: "fin-bank-import-tdate-{index}", class: "fin-input", value: "{row.transaction_date}", disabled: busy || locked,
                                    oninput: move |event| { let mut rows = rows_in.read().clone(); if let Some(item) = rows.get_mut(index) { item.transaction_date = event.value(); } rows_in.set(rows); } }
                                label { class: "fin-label", r#for: "fin-bank-import-desc-{index}", "Description {index + 1}" }
                                input { id: "fin-bank-import-desc-{index}", class: "fin-input", value: "{row.description}", disabled: busy || locked,
                                    oninput: move |event| { let mut rows = rows_in.read().clone(); if let Some(item) = rows.get_mut(index) { item.description = event.value(); } rows_in.set(rows); } }
                                label { class: "fin-label", r#for: "fin-bank-import-amount-{index}", "Signed amount {index + 1}" }
                                input { id: "fin-bank-import-amount-{index}", class: "fin-input", value: "{row.amount}", disabled: busy || locked,
                                    oninput: move |event| { let mut rows = rows_in.read().clone(); if let Some(item) = rows.get_mut(index) { item.amount = event.value(); } rows_in.set(rows); } }
                                if rows_now.len() > 1 {
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy || locked,
                                            onclick: move |_| { let mut rows = rows_in.read().clone(); if index < rows.len() { rows.remove(index); } rows_in.set(rows); },
                                            "Remove row {index + 1}" }
                                    }
                                }
                            }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked || rows_now.len() >= 500, onclick: move |_| add_row.call(()), "Add statement row" }
                        }
                        if let Some(message) = &prep_error_now {
                            p { class: "fin-error", role: "alert", "{message}" }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare import" }
                        }
                        if let Some(current) = &prepared_now {
                            p { class: "fin-muted", "Prepared import of statement {current.input.statement_number} under reference {current.key}." }
                            div { class: "fin-void-actions",
                                button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()), "Confirm and import" }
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
    }
}

#[derive(Clone)]
pub struct PreparedBankMatchProposeForm {
    pub input: BankMatchGroupInput,
    pub key: String,
}

#[derive(Clone)]
struct BankMatchProposeReceipt {
    written: ProposedBankMatchGroup,
}

fn held_bank_match_propose_uncertain(
    held: Option<&PreparedBankMatchProposeForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

#[allow(non_snake_case)]
fn BankMatchProposeForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    bank_transaction_ids: Vec<String>,
    journal_line_ids: Vec<String>,
    done: Callback<()>,
) -> Element {
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedBankMatchProposeForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PreparedBankMatchProposeForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<BankMatchProposeReceipt>);
    let write_port = port.clone();
    let write_res = use_resource(move || {
        let p = write_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((a.key.clone(), p.propose_bank_match_group(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*write_res.read()).clone().flatten();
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
                receipt.set(Some(BankMatchProposeReceipt { written }));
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
                Some(_) => Some(
                    p.get_bank_automation_workspace(None, None, None, None, None, None)
                        .await,
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_now = access.clone();
    let banks_now = bank_transaction_ids.clone();
    let lines_now = journal_line_ids.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_bank_match_propose_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_bank_automation_line(&held_item.key)));
            }
            return;
        }
        match build_bank_match_propose(
            &access_now,
            banks_now.clone(),
            lines_now.clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| bank_match_propose_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedBankMatchProposeForm { input, key }));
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
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_bank_match_propose_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        section { class: "fin-card", aria_label: "Prepare bank match",
            h3 { class: "fin-h2", "Prepare match group" }
            if !can_propose_bank_match(&access) {
                p { class: "fin-muted", "Your role can view bank movements but cannot prepare matches. Preparing needs the finance.write permission." }
            } else if let Some(current_receipt) = &receipt_now {
                match (*receipt_res.read()).as_ref() {
                    None => rsx! { p { class: "fin-muted", role: "status", "Confirming…" } },
                    Some(None) => rsx! {},
                    Some(Some(Err(error))) => rsx! {
                        div {
                            p { class: "fin-error", role: "alert", "The match group was proposed, but the workspace could not be re-read ({error_line(error)}). Refresh before doing anything else with it." }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                        }
                    },
                    Some(Some(Ok(ws))) => match bank_match_propose_receipt_notice(&current_receipt.written, ws) {
                        Ok(line) => rsx! { p { class: "fin-muted", "{line}" } },
                        Err(line) => rsx! { p { class: "fin-error", role: "alert", "{line}" } },
                    },
                }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
            } else {
                p { class: "fin-muted", "{bank_transaction_ids.len()} bank movement(s) and {journal_line_ids.len()} cash line(s) selected." }
                label { class: "fin-label", r#for: "fin-bank-match-reason", "Evidence and reason" }
                textarea { id: "fin-bank-match-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| reason_in.set(event.value()) }
                if let Some(message) = &prep_error_now {
                    p { class: "fin-error", role: "alert", "{message}" }
                }
                div { class: "fin-void-actions",
                    button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare match group" }
                }
                if let Some(current) = &prepared_now {
                    p { class: "fin-muted", "Prepared match of {current.input.bank_transaction_ids.len()} bank movement(s) to {current.input.journal_line_ids.len()} cash line(s) under reference {current.key}. Another person must review it." }
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()), "Confirm proposal" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| reset_prepared.call(()), "Change" }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
                    }
                    if let Some((failed_key, error)) = &failed_now {
                        if failed_key == &current.key {
                            p { class: "fin-error", role: "alert", "{error_line(error)}" }
                            if uncertain {
                                p { class: "fin-muted", "{uncertain_bank_automation_line(&current.key)}" }
                            }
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
pub struct PreparedBankMatchDecideForm {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone)]
struct BankMatchDecideReceipt {
    written: DecidedBankMatchGroup,
    group: BankMatchGroup,
}

fn held_bank_match_decide_uncertain(
    held: Option<&PreparedBankMatchDecideForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

#[allow(non_snake_case)]
fn BankMatchDecideForm(
    port: Arc<dyn FinancePort>,
    group: BankMatchGroup,
    access: Access,
    viewer_id: Option<String>,
    done: Callback<()>,
) -> Element {
    let mut action_in = use_signal(|| "confirm".to_owned());
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedBankMatchDecideForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PreparedBankMatchDecideForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<BankMatchDecideReceipt>);
    let decide_port = port.clone();
    let group_for_effect = group.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_bank_match_group(&a.id, &a.action, a.expected_version, &a.reason, &a.key)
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
            Ok(written) => {
                latched_uncertain.set(false);
                receipt.set(Some(BankMatchDecideReceipt {
                    written,
                    group: group_for_effect.clone(),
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
                Some(_) => Some(
                    p.get_bank_automation_workspace(None, None, None, None, None, None)
                        .await,
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let group_now = group.clone();
    let access_now = access.clone();
    let viewer_now = viewer_id.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_bank_match_decide_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_bank_automation_line(&held_item.key)));
            }
            return;
        }
        let action_now = action_in.read().clone();
        match build_bank_match_decide(
            &group_now,
            &access_now,
            viewer_now.as_deref(),
            &action_now,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(action) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| bank_match_decide_key(&action, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedBankMatchDecideForm {
                            id: group_now.id.clone(),
                            action: action.clone(),
                            expected_version: group_now.version,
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
        || held_bank_match_decide_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let any_action = ["confirm", "reject", "reverse"]
        .iter()
        .any(|action| can_decide_bank_match(&group, &access, viewer_id.as_deref(), action));
    rsx! {
        section { class: "fin-card", aria_label: "Review bank match group",
            h3 { class: "fin-h2", "Review match" }
            if !any_action {
                p { class: "fin-muted", "No bank match review is available for your role on this group." }
            } else if let Some(current_receipt) = &receipt_now {
                match (*receipt_res.read()).as_ref() {
                    None => rsx! { p { class: "fin-muted", role: "status", "Confirming…" } },
                    Some(None) => rsx! {},
                    Some(Some(Err(error))) => rsx! {
                        div {
                            p { class: "fin-error", role: "alert", "The review was saved, but the workspace could not be re-read ({error_line(error)}). Refresh before doing anything else with it." }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                        }
                    },
                    Some(Some(Ok(ws))) => match bank_match_decide_receipt_notice(&current_receipt.written, &current_receipt.group, ws) {
                        Ok(line) => rsx! { p { class: "fin-muted", "{line}" } },
                        Err(line) => rsx! { p { class: "fin-error", role: "alert", "{line}" } },
                    },
                }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
            } else {
                label { class: "fin-label", r#for: "fin-bank-match-action", "Review action" }
                select { id: "fin-bank-match-action", class: "fin-select", value: "{action_now}", disabled: busy || locked,
                    onchange: move |event| action_in.set(event.value()),
                    if can_decide_bank_match(&group, &access, viewer_id.as_deref(), "confirm") {
                        option { value: "confirm", "Confirm matching" }
                    }
                    if can_decide_bank_match(&group, &access, viewer_id.as_deref(), "reject") {
                        option { value: "reject", "Reject proposal" }
                    }
                    if can_decide_bank_match(&group, &access, viewer_id.as_deref(), "reverse") {
                        option { value: "reverse", "Reverse matching" }
                    }
                }
                label { class: "fin-label", r#for: "fin-bank-match-decide-reason", "Review reason" }
                textarea { id: "fin-bank-match-decide-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| reason_in.set(event.value()) }
                if let Some(message) = &prep_error_now {
                    p { class: "fin-error", role: "alert", "{message}" }
                }
                div { class: "fin-void-actions",
                    button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare review" }
                }
                if let Some(current) = &prepared_now {
                    p { class: "fin-muted", "Prepared {current.action} for group {current.id} at version {current.expected_version} under reference {current.key}." }
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()), "Confirm review" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| reset_prepared.call(()), "Change" }
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh workspace" }
                    }
                    if let Some((failed_key, error)) = &failed_now {
                        if failed_key == &current.key {
                            p { class: "fin-error", role: "alert", "{error_line(error)}" }
                            if uncertain {
                                p { class: "fin-muted", "{uncertain_bank_automation_line(&current.key)}" }
                            }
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

#[allow(non_snake_case)]
fn BankMatchGroupView(
    port: Arc<dyn FinancePort>,
    group: BankMatchGroup,
    access: Access,
    viewer_id: Option<String>,
    done: Callback<()>,
) -> Element {
    if let Some(note) = bank_automation_denied_note(&access) {
        return rsx! {
            section { class: "fin-card", aria_label: "Bank match group",
                p { class: "fin-error", role: "alert", "{note}" }
            }
        };
    }
    let reason = group
        .reason
        .clone()
        .unwrap_or_else(|| "Legacy source evidence requires review".to_owned());
    rsx! {
        section { class: "fin-card", aria_label: "Bank match group",
            h3 { class: "fin-h2", "Match group {group.id}" }
            p { class: "fin-muted", "{group.currency} · {group.status} · version {group.version} · proposed by {group.proposed_by}" }
            p { class: "fin-muted", "Evidence: {reason}" }
            div { class: "fin-rows",
                for bank in group.banks.clone() {
                    p { class: "fin-muted", key: "{bank.id}", "{bank.transaction_date} · {bank.external_id} · {money(bank.amount_minor, &bank.currency)}" }
                }
                for line in group.lines.clone() {
                    p { class: "fin-muted", key: "{line.id}", "{line.entry_date} · journal {line.journal_id} · net {money(line.debit_minor - line.credit_minor, &group.currency)}" }
                }
            }
            { BankMatchDecideForm(port.clone(), group.clone(), access.clone(), viewer_id.clone(), done) }
        }
    }
}

#[allow(non_snake_case)]
pub(super) fn BankAutomationView(port: Arc<dyn FinancePort>) -> Element {
    let mut chart_sel = use_signal(String::new);
    let mut q_in = use_signal(String::new);
    let mut cash_q_in = use_signal(String::new);
    let mut bank_cursor = use_signal(|| None::<String>);
    let mut cash_cursor = use_signal(|| None::<String>);
    let mut group_cursor = use_signal(|| None::<String>);
    let mut picked_group = use_signal(|| None::<String>);
    let mut selected_banks = use_signal(Vec::<String>::new);
    let mut selected_lines = use_signal(Vec::<String>::new);
    let chart_sig = chart_sel;
    let q_sig = q_in;
    let cash_q_sig = cash_q_in;
    let bank_cur_sig = bank_cursor;
    let cash_cur_sig = cash_cursor;
    let group_cur_sig = group_cursor;
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move {
            let chart = chart_sig.read().clone();
            let q_owned = q_sig.read().clone();
            let cash_owned = cash_q_sig.read().clone();
            let bank_owned = bank_cur_sig.read().clone();
            let cash_cur_owned = cash_cur_sig.read().clone();
            let group_owned = group_cur_sig.read().clone();
            p.get_bank_automation_workspace(
                if chart.trim().is_empty() {
                    None
                } else {
                    Some(chart.trim())
                },
                if q_owned.trim().is_empty() {
                    None
                } else {
                    Some(q_owned.trim())
                },
                if cash_owned.trim().is_empty() {
                    None
                } else {
                    Some(cash_owned.trim())
                },
                bank_owned.as_deref(),
                cash_cur_owned.as_deref(),
                group_owned.as_deref(),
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
    let chart_for_accounts = chart_sel;
    let third = port.clone();
    let accounts_res = use_resource(move || {
        let p = third.clone();
        async move {
            let chart = chart_for_accounts.read().clone();
            if chart.trim().is_empty() {
                Ok(Vec::<AccountRef>::new())
            } else {
                p.list_accounts(&chart).await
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
    });
    let load_cb = Callback::new(move |_: ()| {
        bank_cursor.set(None);
        cash_cursor.set(None);
        group_cursor.set(None);
        let mut r = workspace_res;
        r.restart();
    });
    let clear_cb = Callback::new(move |_: ()| {
        selected_banks.set(Vec::new());
        selected_lines.set(Vec::new());
    });
    let got = workspace_res.read();
    let (data, error) = match view((*got).as_ref()) {
        View::Ready(ws) => (Some(ws.clone()), None),
        View::Fail(err) => (None, Some(err.clone())),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let denied_note = data
        .as_ref()
        .and_then(|ws| bank_automation_denied_note(&ws.access));
    let visible = data.as_ref().filter(|ws| ws.access.read);
    let charts_got = charts_res.read();
    let charts_now = match view((*charts_got).as_ref()) {
        View::Ready(list) => list.clone(),
        _ => Vec::new(),
    };
    let accounts_got = accounts_res.read();
    let accounts_now = match view((*accounts_got).as_ref()) {
        View::Ready(list) => list.clone(),
        _ => Vec::new(),
    };
    let chart_now = chart_sel.read().clone();
    let q_now = q_in.read().clone();
    let cash_q_now = cash_q_in.read().clone();
    let picked_group_now = picked_group.read().clone();
    let selected_banks_now = selected_banks.read().clone();
    let selected_lines_now = selected_lines.read().clone();
    rsx! {
        if waiting {
            p { class: "fin-muted", "Loading…" }
        }
        if let Some(error) = &error {
            { fail_block(error, retry) }
        }
        if let Some(note) = &denied_note {
            section { class: "fin-card", aria_label: "Bank automation",
                p { class: "fin-error", role: "alert", "{note}" }
            }
        }
        if bank_automation_scope_visible(&denied_note, error.as_ref(), waiting) {
            section { class: "fin-card", aria_label: "Bank automation scope",
                h2 { class: "fin-h2", "CSV mappings and match review" }
                p { class: "fin-muted", "Reuse your bank CSV columns. Amount and date suggestions prepare a proposal for independent review. Matching leaves the posted ledger amounts intact." }
                if let Some(ws) = visible {
                    p { class: "fin-muted", "{held_bank_automation_line(ws)}" }
                }
                label { class: "fin-label", r#for: "fin-bank-auto-chart", "Chart" }
                select { id: "fin-bank-auto-chart", class: "fin-select", value: "{chart_now}",
                    onchange: move |event| chart_sel.set(event.value()),
                    for chart in charts_now.clone() {
                        option { key: "{chart.id}", value: "{chart.id}", "{chart.id}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-bank-auto-q", "Search bank movements" }
                input { id: "fin-bank-auto-q", class: "fin-input", value: "{q_now}", oninput: move |event| q_in.set(event.value()) }
                label { class: "fin-label", r#for: "fin-bank-auto-cashq", "Search posted cash lines" }
                input { id: "fin-bank-auto-cashq", class: "fin-input", value: "{cash_q_now}", oninput: move |event| cash_q_in.set(event.value()) }
                div { class: "fin-void-actions",
                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| load_cb.call(()), "Load bank automation" }
                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| clear_cb.call(()), "Clear selections" }
                }
            }
        }
        if let Some(ws) = visible {
            { BankCsvMappingForm(port.clone(), ws.access.clone(), done) }
            { BankCsvImportForm(port.clone(), ws.clone(), accounts_now.clone(), done) }
            section { class: "fin-card", aria_label: "Bank match suggestions",
                h2 { class: "fin-h2", "Bank match suggestions" }
                if ws.suggestions.is_empty() {
                    p { class: "fin-muted", "No suggestions on this page." }
                }
                div { class: "fin-rows",
                    for suggestion in ws.suggestions.clone() {
                        div { class: "fin-row", key: "{bank_suggestion_key(&suggestion)}",
                            span { class: "fin-row-title", "{bank_suggestion_label(&suggestion)}" }
                            if !suggestion.journal_line_ids.is_empty() {
                                button { class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| {
                                        selected_banks.set(suggestion.bank_transaction_ids.clone());
                                        selected_lines.set(suggestion.journal_line_ids.clone());
                                    },
                                    "Use suggestion"
                                }
                            }
                        }
                    }
                }
            }
            section { class: "fin-card", aria_label: "Unmatched bank movements",
                h2 { class: "fin-h2", "Unmatched bank movements" }
                if ws.rows.is_empty() {
                    p { class: "fin-muted", "No unmatched bank movements on this page." }
                }
                div { class: "fin-rows",
                    for txn in ws.rows.clone() {
                        button {
                            key: "{txn.id}",
                            class: "fin-row",
                            aria_pressed: if selected_banks_now.contains(&txn.id) { "true" } else { "false" },
                            onclick: move |_| {
                                let mut items = selected_banks.read().clone();
                                if let Some(pos) = items.iter().position(|id| *id == txn.id) {
                                    items.remove(pos);
                                } else {
                                    items.push(txn.id.clone());
                                }
                                selected_banks.set(items);
                            },
                            span { class: "fin-row-title", "{bank_txn_row(&txn, selected_banks_now.contains(&txn.id))}" }
                        }
                    }
                }
                div { class: "fin-void-actions",
                    if let Some(previous) = &ws.bank_page.previous_cursor {
                        button { class: "fin-btn fin-btn-ghost", onclick: {
                            let previous = previous.clone();
                            move |_| { bank_cursor.set(Some(previous.clone())); let mut r = workspace_res; r.restart(); }
                        }, "Earlier movements" }
                    }
                    if let Some(next) = &ws.bank_page.next_cursor {
                        button { class: "fin-btn fin-btn-ghost", onclick: {
                            let next = next.clone();
                            move |_| { bank_cursor.set(Some(next.clone())); let mut r = workspace_res; r.restart(); }
                        }, "More movements" }
                    }
                }
            }
            section { class: "fin-card", aria_label: "Posted cash lines",
                h2 { class: "fin-h2", "Posted cash lines" }
                if ws.targets.is_empty() {
                    p { class: "fin-muted", "No posted cash lines on this page." }
                }
                div { class: "fin-rows",
                    for line in ws.targets.clone() {
                        button {
                            key: "{line.id}",
                            class: "fin-row",
                            aria_pressed: if selected_lines_now.contains(&line.id) { "true" } else { "false" },
                            onclick: move |_| {
                                let mut items = selected_lines.read().clone();
                                if let Some(pos) = items.iter().position(|id| *id == line.id) {
                                    items.remove(pos);
                                } else {
                                    items.push(line.id.clone());
                                }
                                selected_lines.set(items);
                            },
                            span { class: "fin-row-title", "{bank_cash_line_row(&line, selected_lines_now.contains(&line.id))}" }
                        }
                    }
                }
                div { class: "fin-void-actions",
                    if let Some(previous) = &ws.cash_page.previous_cursor {
                        button { class: "fin-btn fin-btn-ghost", onclick: {
                            let previous = previous.clone();
                            move |_| { cash_cursor.set(Some(previous.clone())); let mut r = workspace_res; r.restart(); }
                        }, "Earlier cash lines" }
                    }
                    if let Some(next) = &ws.cash_page.next_cursor {
                        button { class: "fin-btn fin-btn-ghost", onclick: {
                            let next = next.clone();
                            move |_| { cash_cursor.set(Some(next.clone())); let mut r = workspace_res; r.restart(); }
                        }, "More cash lines" }
                    }
                }
            }
            { BankMatchProposeForm(port.clone(), ws.access.clone(), selected_banks_now.clone(), selected_lines_now.clone(), done) }
            section { class: "fin-card", aria_label: "Bank match groups",
                h2 { class: "fin-h2", "Bank match groups" }
                if ws.groups.is_empty() {
                    p { class: "fin-muted", "No match groups on this page." }
                }
                div { class: "fin-rows",
                    for group in ws.groups.clone() {
                        button {
                            key: "{group.id}",
                            class: "fin-row",
                            aria_pressed: if picked_group_now.as_deref() == Some(group.id.as_str()) { "true" } else { "false" },
                            onclick: move |_| picked_group.set(Some(group.id.clone())),
                            span { class: "fin-row-title", "{bank_group_row(&group)}" }
                        }
                    }
                }
                div { class: "fin-void-actions",
                    if let Some(previous) = &ws.group_page.previous_cursor {
                        button { class: "fin-btn fin-btn-ghost", onclick: {
                            let previous = previous.clone();
                            move |_| { group_cursor.set(Some(previous.clone())); let mut r = workspace_res; r.restart(); }
                        }, "Earlier groups" }
                    }
                    if let Some(next) = &ws.group_page.next_cursor {
                        button { class: "fin-btn fin-btn-ghost", onclick: {
                            let next = next.clone();
                            move |_| { group_cursor.set(Some(next.clone())); let mut r = workspace_res; r.restart(); }
                        }, "More groups" }
                    }
                }
            }
            if let Some(want) = &picked_group_now {
                if let Some(group) = ws.groups.iter().find(|group| &group.id == want) {
                    { BankMatchGroupView(port.clone(), group.clone(), ws.access.clone(), ws.viewer_id.clone(), done) }
                }
            }
            section { class: "fin-card", aria_label: "Saved CSV mappings",
                h2 { class: "fin-h2", "Saved CSV mappings" }
                if ws.mappings.is_empty() {
                    p { class: "fin-muted", "No saved mappings." }
                }
                div { class: "fin-rows",
                    for mapping in ws.mappings.clone() {
                        p { class: "fin-muted", key: "{mapping.id}", "{mapping.name}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BankMatchGroupRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            BankMatchGroupRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn BankMatchGroupRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    BankMatchGroupRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn BankMatchGroupRecordBody(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record_res = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_bank_match_group_record(&want).await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = record_res;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = record_res;
        r.restart();
    });
    let got = record_res.read();
    match view((*got).as_ref()) {
        View::Ready(record) => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Bank match group", &holding_slug) }
                { BankMatchGroupView(port.clone(), record.group.clone(), record.access.clone(), record.viewer_id.clone(), done) }
            }
        },
        View::Fail(error) => match error {
            FinanceError::NotFound => rsx! {
                div { class: "fin-root",
                    style { "{CSS}" }
                    { head("Bank match group", &holding_slug) }
                    { not_found("Bank match group not found") }
                }
            },
            FinanceError::Forbidden(_) => rsx! {
                div { class: "fin-root",
                    style { "{CSS}" }
                    { head("Bank match group", &holding_slug) }
                    section { class: "fin-card", aria_label: "Bank match group",
                        p { class: "fin-error", role: "alert", "{error_line(error)}" }
                    }
                }
            },
            _ => rsx! {
                div { class: "fin-root",
                    style { "{CSS}" }
                    { head("Bank match group", &holding_slug) }
                    { fail_block(error, retry) }
                }
            },
        },
        View::Wait => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Bank match group", &holding_slug) }
                p { class: "fin-muted", "Loading…" }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
    use dioxus::prelude::{Element, Props};

    use super::*;
    use crate::port::{
        BankMatchGroupBank, BankMatchGroupLine, CollectionPage, Invoice, InvoicePage, Journal,
        JournalPage,
    };

    fn access(write: bool, approve: bool) -> Access {
        Access {
            read: true,
            write,
            approve,
            pay: false,
            role: None,
        }
    }

    fn bank_group(status: &str, proposed_by: &str) -> BankMatchGroup {
        BankMatchGroup {
            id: "g-1".to_owned(),
            currency: "THB".to_owned(),
            status: status.to_owned(),
            version: 1,
            proposed_by: proposed_by.to_owned(),
            reason: Some("Reviewed amount and date".to_owned()),
            banks: vec![BankMatchGroupBank {
                id: "bt-1".to_owned(),
                external_id: "M1".to_owned(),
                transaction_date: "2026-01-15".to_owned(),
                amount_minor: 60_00,
                currency: "THB".to_owned(),
            }],
            lines: vec![BankMatchGroupLine {
                id: "line-1".to_owned(),
                journal_id: "j-1".to_owned(),
                entry_date: "2026-01-15".to_owned(),
                debit_minor: 60_00,
                credit_minor: 0,
            }],
        }
    }

    fn bank_workspace() -> BankAutomationWorkspace {
        BankAutomationWorkspace {
            mappings: vec![crate::port::BankCsvMapping {
                id: "map-1".to_owned(),
                name: "Kasikorn".to_owned(),
            }],
            groups: vec![bank_group("proposed", "user-1")],
            suggestions: vec![BankMatchSuggestion {
                bank_transaction_ids: vec!["bt-1".to_owned()],
                journal_line_ids: vec!["line-1".to_owned()],
                confidence: "amount_date".to_owned(),
                amount: "60.00".to_owned(),
            }],
            rows: vec![BankAutomationTxn {
                id: "bt-1".to_owned(),
                external_id: "M1".to_owned(),
                description: "Transfer in".to_owned(),
                transaction_date: "2026-01-15".to_owned(),
                amount_minor: 60_00,
                currency: "THB".to_owned(),
            }],
            targets: vec![BankCashLine {
                id: "line-1".to_owned(),
                description: "Transfer in".to_owned(),
                debit_minor: 60_00,
                credit_minor: 0,
                journal_id: "j-1".to_owned(),
                journal_number: "JV-1".to_owned(),
                currency: "THB".to_owned(),
                entry_date: "2026-01-15".to_owned(),
            }],
            suggestion_targets: Vec::new(),
            bank_page: CollectionPage {
                next_cursor: None,
                previous_cursor: None,
            },
            cash_page: CollectionPage {
                next_cursor: None,
                previous_cursor: None,
            },
            group_page: CollectionPage {
                next_cursor: None,
                previous_cursor: None,
            },
            access: access(true, true),
            viewer_id: Some("user-9".to_owned()),
        }
    }

    #[test]
    fn bank_automation_builders_validate() {
        let mapping = build_bank_csv_mapping(
            &access(true, false),
            " Kasikorn ",
            "Ref",
            "Date",
            "",
            "Amount",
            "",
            "YYYY-MM-DD",
        )
        .expect("mapping");
        assert_eq!(mapping.name, " Kasikorn ");
        assert_eq!(mapping.description, None);
        assert!(build_bank_csv_mapping(
            &access(false, false),
            "Kasikorn",
            "Ref",
            "Date",
            "",
            "Amount",
            "",
            "YYYY-MM-DD",
        )
        .is_err());
        let ws = bank_workspace();
        let import = build_bank_csv_import(
            &access(true, false),
            &ws,
            "map-1",
            "acct-1",
            "ST-001",
            "2026-01-31",
            "100.00",
            "160.00",
            "Ref,Date,Amount\nM1,2026-01-15,60.00\n",
        )
        .expect("import");
        assert_eq!(import.mapping_id, "map-1");
        let mut empty = ws.clone();
        empty.mappings.clear();
        assert!(build_bank_csv_import(
            &access(true, false),
            &empty,
            "map-1",
            "acct-1",
            "ST-001",
            "2026-01-31",
            "100.00",
            "160.00",
            "Ref,Date,Amount\n",
        )
        .is_err());
        let propose = build_bank_match_propose(
            &access(true, false),
            vec!["bt-1".to_owned()],
            vec!["line-1".to_owned()],
            "Reviewed amount and date",
        )
        .expect("propose");
        assert_eq!(propose.reason, "Reviewed amount and date");
        assert!(build_bank_match_propose(
            &access(true, false),
            vec!["bt-1".to_owned(), "bt-1".to_owned()],
            vec!["line-1".to_owned()],
            "Reviewed amount and date",
        )
        .is_err());
        assert!(build_bank_match_propose(
            &access(false, false),
            vec!["bt-1".to_owned()],
            vec!["line-1".to_owned()],
            "Reviewed amount and date",
        )
        .is_err());
    }

    #[test]
    fn bank_match_decide_gating_matches_server() {
        let proposed = bank_group("proposed", "user-1");
        assert!(can_decide_bank_match(&proposed, &access(false, true), Some("user-9"), "confirm"));
        assert!(can_decide_bank_match(&proposed, &access(false, true), Some("user-9"), "reject"));
        assert!(!can_decide_bank_match(&proposed, &access(false, true), Some("user-1"), "confirm"));
        assert!(!can_decide_bank_match(&proposed, &access(false, true), None, "confirm"));
        assert!(!can_decide_bank_match(&proposed, &access(true, false), Some("user-9"), "confirm"));
        assert!(!can_decide_bank_match(&proposed, &access(false, true), Some("user-1"), "reverse"));
        let matched = bank_group("matched", "user-1");
        assert!(can_decide_bank_match(&matched, &access(false, true), Some("user-1"), "reverse"));
        assert!(!can_decide_bank_match(&matched, &access(false, true), Some("user-9"), "confirm"));
        assert!(build_bank_match_decide(
            &proposed,
            &access(false, true),
            Some("user-9"),
            "confirm",
            "Amount checked",
        )
        .is_ok());
        assert!(build_bank_match_decide(
            &proposed,
            &access(false, true),
            Some("user-9"),
            "confirm",
            "no",
        )
        .is_err());
    }

    #[test]
    fn bank_automation_confirm_matches_workspace() {
        let ws = bank_workspace();
        let created = CreatedBankCsvMapping {
            id: "map-1".to_owned(),
        };
        assert!(confirm_bank_csv_mapping(&created, &ws));
        assert!(bank_csv_mapping_receipt_notice(&created, &ws).is_ok());
        let missing = CreatedBankCsvMapping {
            id: "map-9".to_owned(),
        };
        assert!(!confirm_bank_csv_mapping(&missing, &ws));
        assert!(bank_csv_mapping_receipt_notice(&missing, &ws).is_err());
        let imported = ImportedBankCsv {
            id: "stmt-1".to_owned(),
            status: "imported".to_owned(),
            version: 1,
            rows: 2,
            imported: 2,
            opening_minor: 100_00,
            closing_minor: 160_00,
            file_hash: "abc".to_owned(),
        };
        assert!(confirm_bank_csv_import(&imported, &ws));
        let notice = bank_csv_import_receipt_notice(&imported, &ws).expect("notice");
        assert!(notice.contains("2 of 2 rows"), "{notice}");
        let proposed = ProposedBankMatchGroup {
            id: "g-1".to_owned(),
            status: "proposed".to_owned(),
            version: 1,
        };
        assert!(confirm_bank_match_propose(&proposed, &ws));
        assert!(bank_match_propose_receipt_notice(&proposed, &ws).is_ok());
        let decided = DecidedBankMatchGroup {
            id: "g-1".to_owned(),
            status: "matched".to_owned(),
            version: 2,
        };
        assert!(!confirm_bank_match_decide(&decided, &bank_group("proposed", "user-1"), &ws));
        let mut decided_ws = bank_workspace();
        decided_ws.groups = vec![bank_group("matched", "user-1")];
        decided_ws.groups[0].version = 2;
        assert!(confirm_bank_match_decide(
            &decided,
            &bank_group("proposed", "user-1"),
            &decided_ws
        ));
    }

    #[test]
    fn bank_automation_lines_label_rows() {
        let ws = bank_workspace();
        let line = held_bank_automation_line(&ws);
        assert!(line.contains("1 saved mappings"), "{line}");
        assert!(line.contains("1 match groups"), "{line}");
        assert!(uncertain_bank_automation_line("key-9").contains("key-9"));
        let txn_row = bank_txn_row(&ws.rows[0], true);
        assert!(txn_row.contains("selected"), "{txn_row}");
        assert!(txn_row.contains("M1"), "{txn_row}");
        let cash_row = bank_cash_line_row(&ws.targets[0], false);
        assert!(cash_row.contains("JV-1"), "{cash_row}");
        assert!(cash_row.contains("60.00"), "{cash_row}");
        let label = bank_suggestion_label(&ws.suggestions[0]);
        assert!(label.contains("Exact amount"), "{label}");
        let review = BankMatchSuggestion {
            bank_transaction_ids: vec!["bt-9".to_owned()],
            journal_line_ids: Vec::new(),
            confidence: "needs_review".to_owned(),
            amount: "10.00".to_owned(),
        };
        assert!(bank_suggestion_label(&review).contains("Needs review"));
        assert!(bank_group_row(&ws.groups[0]).contains("proposed"));
    }

    struct GroupRecordFake {
        result: Result<crate::port::BankMatchGroupRecordData, FinanceError>,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl FinancePort for GroupRecordFake {
        fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> crate::port::Fut<'a, InvoicePage> {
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

        fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> crate::port::Fut<'a, JournalPage> {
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

        fn get_bank_match_group_record<'a>(
            &'a self,
            id: &'a str,
        ) -> crate::port::Fut<'a, crate::port::BankMatchGroupRecordData> {
            self.seen
                .lock()
                .expect("seen lock")
                .push(id.to_owned());
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    #[derive(Clone)]
    struct TestPort(Arc<dyn FinancePort>);

    impl PartialEq for TestPort {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct RecordProps {
        port: TestPort,
        id: String,
    }

    fn root(props: RecordProps) -> Element {
        BankMatchGroupRecord(props.port.0.clone(), "acme".to_owned(), props.id)
    }

    fn collect_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn group() -> BankMatchGroup {
        BankMatchGroup {
            id: "g-901".to_owned(),
            currency: "THB".to_owned(),
            status: "proposed".to_owned(),
            version: 1,
            proposed_by: "user-2".to_owned(),
            reason: Some("Exact amount and date evidence".to_owned()),
            banks: vec![BankMatchGroupBank {
                id: "bank1".to_owned(),
                external_id: "EXT-901".to_owned(),
                transaction_date: "2026-12-18".to_owned(),
                amount_minor: -50_000,
                currency: "THB".to_owned(),
            }],
            lines: vec![BankMatchGroupLine {
                id: "line1".to_owned(),
                journal_id: "j1".to_owned(),
                entry_date: "2026-12-18".to_owned(),
                debit_minor: 75_000,
                credit_minor: 0,
            }],
        }
    }

    fn render(
        result: Result<crate::port::BankMatchGroupRecordData, FinanceError>,
    ) -> (Vec<String>, Vec<String>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port: Arc<dyn FinancePort> = Arc::new(GroupRecordFake {
            result,
            seen: seen.clone(),
        });
        let mut dom = VirtualDom::new_with_props(
            root,
            RecordProps {
                port: TestPort(port),
                id: "g-901".to_owned(),
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        (texts, seen.lock().expect("seen lock").clone())
    }

    fn has(texts: &[String], want: &str) -> bool {
        texts.iter().any(|text| text.contains(want))
    }

    #[test]
    fn bank_match_group_record_found_shows_group() {
        let record = crate::port::BankMatchGroupRecordData {
            group: group(),
            access: Access {
                read: true,
                ..Access::none()
            },
            viewer_id: Some("user-1".to_owned()),
        };
        let (texts, seen) = render(Ok(record));
        assert_eq!(seen, vec!["g-901".to_owned()]);
        assert!(has(&texts, "Match group g-901"), "{texts:?}");
        assert!(!has(&texts, "Bank match group not found"), "{texts:?}");
        assert!(!has(&texts, "cannot view bank match data"), "{texts:?}");
    }

    #[test]
    fn bank_match_group_record_missing_shows_not_found() {
        let (texts, seen) = render(Err(FinanceError::NotFound));
        assert_eq!(seen, vec!["g-901".to_owned()]);
        assert!(has(&texts, "Bank match group not found"), "{texts:?}");
        assert!(!has(&texts, "Match group g-901"), "{texts:?}");
    }

    #[test]
    fn bank_match_group_record_denied_shows_denied_note() {
        let (texts, seen) = render(Err(FinanceError::Forbidden(
            "Your role cannot view bank match data.".to_owned(),
        )));
        assert_eq!(seen, vec!["g-901".to_owned()]);
        assert!(has(&texts, "Your role cannot view bank match data."), "{texts:?}");
        assert!(!has(&texts, "Match group g-901"), "{texts:?}");
        assert!(!has(&texts, "Bank match group not found"), "{texts:?}");
    }
}
