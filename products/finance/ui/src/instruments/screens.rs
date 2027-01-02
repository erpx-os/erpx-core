use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, DecidedInstrument, FinanceError, FinancePort, InstrumentAccount,
    InstrumentEdition, InstrumentPrepareInput, InstrumentReverseInput, InstrumentRun,
    InstrumentRunPrepareInput, InstrumentWorkspace, PreparedInstrument, PreparedInstrumentRun,
    ReversedInstrument, instrument_decision_key, instrument_prepare_key, instrument_reverse_key,
    instrument_run_decision_key, instrument_run_prepare_key, validate_instrument_decision,
    validate_instrument_prepare, validate_instrument_reverse, validate_instrument_run,
};

use super::{
    AppPort, CSS, Row, View, ctx_scope, error_line, fail_block, head, join_bits, money,
    not_found, record_section, view,
};

pub fn instrument_row(edition: &InstrumentEdition) -> Row {
    Row {
        id: edition.id.clone(),
        title: format!("{} · {}", edition.number, edition.name),
        sub: join_bits(&[
            &edition.kind,
            &edition.status,
            &format!("edition {}", edition.edition),
        ]),
        amount: format!(
            "{} {}",
            edition.schedule.principal, edition.content.currency
        ),
    }
}

pub fn instrument_rows(workspace: &InstrumentWorkspace) -> Vec<Row> {
    workspace.editions.iter().map(instrument_row).collect()
}

pub fn instrument_summary(workspace: &InstrumentWorkspace) -> String {
    join_bits(&[
        &format!("{} instruments", workspace.editions.len()),
        &format!(
            "{} drafts",
            workspace
                .editions
                .iter()
                .filter(|item| item.status == "draft")
                .count()
        ),
        &format!("{} payments", workspace.runs.len()),
    ])
}

pub fn instrument_chart_options(
    accounts: &[InstrumentAccount],
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for account in accounts {
        if !out.iter().any(|(known, _)| known == &account.chart_id) {
            out.push((
                account.chart_id.clone(),
                if account.chart_name.is_empty() {
                    account.chart_id.clone()
                } else {
                    account.chart_name.clone()
                },
            ));
        }
    }
    out
}

pub fn instrument_accounts(
    accounts: &[InstrumentAccount],
    chart_id: &str,
    category: &str,
    control_kind: &str,
) -> Vec<(String, String)> {
    accounts
        .iter()
        .filter(|account| {
            account.chart_id == chart_id
                && account.category == category
                && account.control_kind == control_kind
        })
        .map(|account| {
            (
                account.id.clone(),
                format!("{} · {}", account.code, account.name),
            )
        })
        .collect()
}

pub fn instrument_chart_currency(
    accounts: &[InstrumentAccount],
    chart_id: &str,
) -> Option<String> {
    accounts
        .iter()
        .find(|account| account.chart_id == chart_id)
        .and_then(|account| account.currency.clone())
}

pub fn instrument_bank_credits<'a>(
    bank: &'a [crate::port::InstrumentBank],
    account_id: &str,
) -> Vec<&'a crate::port::InstrumentBank> {
    bank.iter()
        .filter(|row| row.amount_minor > 0 && row.bank_account == account_id)
        .collect()
}

pub fn instrument_bank_debits<'a>(
    bank: &'a [crate::port::InstrumentBank],
    account_id: &str,
) -> Vec<&'a crate::port::InstrumentBank> {
    bank.iter()
        .filter(|row| row.amount_minor < 0 && row.bank_account == account_id)
        .collect()
}

pub fn instrument_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view financed instruments but cannot prepare them. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

fn instrument_version_ok(version: i64) -> bool {
    (1..=9_007_199_254_740_990).contains(&version)
}

fn instrument_same_user(current: Option<&str>, who: &str) -> bool {
    current.is_some_and(|viewer| viewer == who)
}

pub fn instrument_decide_basis(edition: &InstrumentEdition) -> Option<i64> {
    if edition.status != "draft" || !instrument_version_ok(edition.version) {
        return None;
    }
    Some(edition.version)
}

pub fn can_decide_instrument(
    edition: &InstrumentEdition,
    access: &Access,
    viewer_id: Option<&str>,
) -> bool {
    instrument_decide_basis(edition).is_some()
        && access.can_approve()
        && !instrument_same_user(viewer_id, &edition.prepared_by)
}

pub fn instrument_decide_note(
    edition: &InstrumentEdition,
    access: &Access,
    viewer_id: Option<&str>,
) -> Option<String> {
    if can_decide_instrument(edition, access, viewer_id) {
        None
    } else if edition.status == "draft"
        && instrument_same_user(viewer_id, &edition.prepared_by)
    {
        Some(
            "Waiting for independent accountancy review. You prepared this instrument, so another finance reviewer must approve or reject it."
                .to_owned(),
        )
    } else if edition.status == "draft" && !access.can_approve() {
        Some(
            "Your role can view this instrument but cannot decide it. Approval or rejection needs the finance.approve permission."
                .to_owned(),
        )
    } else if edition.status == "draft" {
        Some("Only a draft instrument with a recorded version can be decided here.".to_owned())
    } else {
        Some("This instrument is already decided.".to_owned())
    }
}

pub fn instrument_amend_basis(edition: &InstrumentEdition) -> Option<i64> {
    if edition.kind != "lease"
        || edition.status != "active"
        || !instrument_version_ok(edition.version)
    {
        return None;
    }
    Some(edition.version)
}

pub fn can_amend_instrument(
    edition: &InstrumentEdition,
    access: &Access,
) -> bool {
    instrument_amend_basis(edition).is_some() && access.can_write()
}

pub fn instrument_amend_note(
    edition: &InstrumentEdition,
    access: &Access,
) -> Option<String> {
    if can_amend_instrument(edition, access) {
        None
    } else if edition.kind != "lease" {
        None
    } else if edition.status == "active" && !access.can_write() {
        Some(
            "Your role can view this lease but cannot amend it. Amending needs the finance.write permission."
                .to_owned(),
        )
    } else if edition.status == "active" {
        Some("Only an active lease edition with a recorded version can be amended here.".to_owned())
    } else {
        None
    }
}

pub fn instrument_run_basis(edition: &InstrumentEdition) -> Option<i64> {
    if edition.status != "active" || !instrument_version_ok(edition.version) {
        return None;
    }
    Some(edition.version)
}

pub fn can_prepare_instrument_run(
    edition: &InstrumentEdition,
    access: &Access,
) -> bool {
    instrument_run_basis(edition).is_some() && access.can_write()
}

pub fn instrument_run_note(
    edition: &InstrumentEdition,
    access: &Access,
) -> Option<String> {
    if can_prepare_instrument_run(edition, access) {
        None
    } else if edition.status == "active" && !access.can_write() {
        Some(
            "Your role can view this instrument but cannot schedule a payment. Preparing needs the finance.write permission."
                .to_owned(),
        )
    } else if edition.status == "closed" {
        Some("The retained balance is zero in this edition.".to_owned())
    } else if edition.status == "active" {
        Some("Only an active instrument edition with a recorded version can schedule a payment here.".to_owned())
    } else {
        Some("Only an active instrument can schedule a payment here.".to_owned())
    }
}

pub fn instrument_run_decide_basis(run: &InstrumentRun) -> Option<i64> {
    if run.status != "draft" || !instrument_version_ok(run.version) {
        return None;
    }
    Some(run.version)
}

pub fn can_decide_instrument_run(
    run: &InstrumentRun,
    access: &Access,
    viewer_id: Option<&str>,
) -> bool {
    instrument_run_decide_basis(run).is_some()
        && access.can_approve()
        && !instrument_same_user(viewer_id, &run.prepared_by)
}

pub fn instrument_run_decide_note(
    run: &InstrumentRun,
    access: &Access,
    viewer_id: Option<&str>,
) -> Option<String> {
    if can_decide_instrument_run(run, access, viewer_id) {
        None
    } else if run.status == "draft"
        && instrument_same_user(viewer_id, &run.prepared_by)
    {
        Some(
            "Waiting for independent accountancy review. You prepared this payment, so another finance reviewer must post or reject it."
                .to_owned(),
        )
    } else if run.status == "draft" && !access.can_approve() {
        Some(
            "Your role can view this payment but cannot decide it. Posting or rejecting needs the finance.approve permission."
                .to_owned(),
        )
    } else if run.status == "draft" {
        Some("Only a draft payment with a recorded version can be decided here.".to_owned())
    } else {
        Some("This payment is already decided.".to_owned())
    }
}

pub fn instrument_reverse_basis(run: &InstrumentRun) -> Option<i64> {
    if run.status != "posted" || !instrument_version_ok(run.version) {
        return None;
    }
    Some(run.version)
}

pub fn can_reverse_instrument_run(
    run: &InstrumentRun,
    access: &Access,
    viewer_id: Option<&str>,
) -> bool {
    instrument_reverse_basis(run).is_some()
        && access.can_approve()
        && !instrument_same_user(viewer_id, &run.prepared_by)
}

pub fn instrument_reverse_note(
    run: &InstrumentRun,
    access: &Access,
    viewer_id: Option<&str>,
) -> Option<String> {
    if can_reverse_instrument_run(run, access, viewer_id) {
        None
    } else if run.status == "posted"
        && instrument_same_user(viewer_id, &run.prepared_by)
    {
        Some(
            "You prepared this payment, so an independent finance approver must reverse it."
                .to_owned(),
        )
    } else if run.status == "posted" && !access.can_approve() {
        Some(
            "Your role can view this payment but cannot reverse it. Reversing needs the finance.approve permission."
                .to_owned(),
        )
    } else if run.status == "posted" {
        Some("Only a posted payment with a recorded version can be reversed here.".to_owned())
    } else {
        None
    }
}

pub fn instrument_parse_dimensions(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((code, value)) = line.split_once('=') else {
            return Err("Write each dimension as code=value, one per line.".into());
        };
        let code = code.trim();
        let value = value.trim();
        if code.is_empty() || value.is_empty() {
            return Err("Each dimension needs a code and a value.".into());
        }
        if out.iter().any(|(known, _)| known == code) {
            return Err("Each dimension code can appear once.".into());
        }
        out.push((code.to_owned(), value.to_owned()));
    }
    Ok(out)
}

pub fn instrument_dimensions_text(dimensions: &[(String, String)]) -> String {
    dimensions
        .iter()
        .map(|(code, value)| format!("{code}={value}"))
        .collect::<Vec<String>>()
        .join("\n")
}

fn instrument_int(text: &str, label: &str) -> Result<i64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("Enter {label} as a whole number."));
    }
    trimmed
        .parse::<i64>()
        .map_err(|_| format!("Enter {label} as a whole number."))
}

fn instrument_optional(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn instrument_account_input(
    workspace: &InstrumentWorkspace,
    chart_id: &str,
    account_id: &str,
    category: &str,
    control_kind: &str,
) -> Result<String, String> {
    let wanted = account_id.trim();
    if wanted.is_empty() {
        return Err(format!("Choose the {category} account."));
    }
    let ok = workspace.accounts.iter().any(|account| {
        account.id == wanted
            && account.chart_id == chart_id
            && account.category == category
            && account.control_kind == control_kind
    });
    if ok {
        Ok(wanted.to_owned())
    } else {
        Err("Refresh the workspace and choose the account again.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentPrepareDraft {
    pub input: InstrumentPrepareInput,
    pub number: String,
}

pub fn build_instrument_prepare(
    workspace: &InstrumentWorkspace,
    kind: &str,
    number: &str,
    name: &str,
    chart_id: &str,
    start_date: &str,
    first_due_date: &str,
    months: &str,
    annual_rate_bps: &str,
    payment: &str,
    principal: &str,
    bank_account_id: &str,
    liability_account_id: &str,
    interest_account_id: &str,
    right_of_use_account_id: &str,
    accumulated_account_id: &str,
    depreciation_account_id: &str,
    dimensions: &str,
    reason: &str,
    period_id: &str,
    parent: Option<&InstrumentEdition>,
    bank_transaction: Option<&crate::port::InstrumentBank>,
) -> Result<InstrumentPrepareDraft, String> {
    if let Some(note) = instrument_write_note(&workspace.access) {
        return Err(note);
    }
    let kind = kind.trim();
    if !matches!(kind, "lease" | "loan") {
        return Err("Choose lease or loan.".into());
    }
    if let Some(parent_edition) = parent {
        if !can_amend_instrument(parent_edition, &workspace.access) {
            return Err(instrument_amend_note(parent_edition, &workspace.access)
                .unwrap_or_else(|| "Refresh the lease, then amend it again.".to_owned()));
        }
        if kind != parent_edition.kind {
            return Err("An amendment keeps the existing instrument kind.".into());
        }
    }
    let chart_id = chart_id.trim();
    if chart_id.is_empty() {
        return Err("Choose the chart.".into());
    }
    if workspace.periods.iter().all(|period| period.id != period_id.trim()) {
        return Err("Choose the open activation period again.".into());
    }
    let currency = instrument_chart_currency(&workspace.accounts, chart_id)
        .ok_or_else(|| "Choose a chart with account currency.".to_owned())?;
    let bank_account_id = instrument_account_input(
        workspace,
        chart_id,
        bank_account_id,
        "asset",
        "bank",
    )?;
    let liability_account_id = instrument_account_input(
        workspace,
        chart_id,
        liability_account_id,
        "liability",
        "none",
    )?;
    let interest_account_id = instrument_account_input(
        workspace,
        chart_id,
        interest_account_id,
        "expense",
        "none",
    )?;
    let (rou, accum, depr) = if kind == "lease" {
        (
            Some(instrument_account_input(
                workspace,
                chart_id,
                right_of_use_account_id,
                "asset",
                "none",
            )?),
            Some(instrument_account_input(
                workspace,
                chart_id,
                accumulated_account_id,
                "asset",
                "none",
            )?),
            Some(instrument_account_input(
                workspace,
                chart_id,
                depreciation_account_id,
                "expense",
                "none",
            )?),
        )
    } else {
        (None, None, None)
    };
    let (principal_value, bank_tx, bank_version) = if kind == "loan" {
        let Some(row) = bank_transaction else {
            return Err("Match the opening principal to its unmatched bank credit.".into());
        };
        if row.amount_minor <= 0 || row.bank_account != bank_account_id {
            return Err("Refresh the bank evidence and choose the credit again.".into());
        }
        (
            instrument_optional(principal),
            Some(row.id.clone()),
            Some(row.version),
        )
    } else {
        (None, None, None)
    };
    let input = InstrumentPrepareInput {
        kind: kind.to_owned(),
        number: number.trim().to_owned(),
        name: name.trim().to_owned(),
        chart_id: chart_id.to_owned(),
        currency,
        start_date: start_date.trim().to_owned(),
        first_due_date: instrument_optional(first_due_date),
        months: instrument_int(months, "the term")?,
        annual_rate_bps: instrument_int(annual_rate_bps, "the annual rate")?,
        payment: payment.trim().to_owned(),
        principal: principal_value,
        bank_account_id,
        liability_account_id,
        interest_account_id,
        right_of_use_account_id: rou,
        accumulated_account_id: accum,
        depreciation_account_id: depr,
        dimensions: instrument_parse_dimensions(dimensions)?,
        reason: reason.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        parent_id: parent.map(|edition| edition.id.clone()),
        parent_version: parent.map(|edition| edition.version),
        bank_transaction_id: bank_tx,
        bank_version,
    };
    validate_instrument_prepare(&input)?;
    Ok(InstrumentPrepareDraft {
        number: input.number.clone(),
        input,
    })
}

pub fn instrument_prepare_notice(
    prepared: &PreparedInstrument,
    draft: &InstrumentPrepareDraft,
) -> String {
    format!(
        "Instrument {} prepared — server confirms status {} (version {}), principal {}.",
        draft.number, prepared.status, prepared.version, prepared.principal
    )
}

pub fn confirm_instrument_prepare(
    prepared: &PreparedInstrument,
    draft: &InstrumentPrepareDraft,
    found: &InstrumentWorkspace,
) -> Result<(), String> {
    let Some(item) = found.editions.iter().find(|edition| edition.id == prepared.id) else {
        return Err("Confirmation mismatch: the instrument was not found on re-read.".into());
    };
    if item.status != prepared.status || item.version != prepared.version {
        return Err("Confirmation mismatch: the instrument status or version differs.".into());
    }
    if item.number != draft.input.number.trim() {
        return Err("Confirmation mismatch: the instrument number differs.".into());
    }
    if crate::port::instrument_money_minor(&item.schedule.principal)
        != crate::port::instrument_money_minor(&prepared.principal)
    {
        return Err("Confirmation mismatch: the instrument principal differs.".into());
    }
    if let Some(parent_id) = &draft.input.parent_id
        && item.parent_id.as_deref() != Some(parent_id.as_str())
    {
        return Err("Confirmation mismatch: the amended edition parent differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentDecideDraft {
    pub edition_id: String,
    pub approve: bool,
    pub expected_version: i64,
    pub reason: String,
    pub number: String,
}

pub fn build_instrument_decide(
    edition: &InstrumentEdition,
    access: &Access,
    viewer_id: Option<&str>,
    approve: bool,
    reason: &str,
) -> Result<InstrumentDecideDraft, String> {
    if !can_decide_instrument(edition, access, viewer_id) {
        return Err(instrument_decide_note(edition, access, viewer_id)
            .unwrap_or_else(|| "Refresh the instrument, then decide it again.".to_owned()));
    }
    let version = instrument_decide_basis(edition)
        .ok_or_else(|| "Refresh the instrument, then decide it again.".to_owned())?;
    validate_instrument_decision(version, reason)?;
    Ok(InstrumentDecideDraft {
        edition_id: edition.id.clone(),
        approve,
        expected_version: version,
        reason: reason.trim().to_owned(),
        number: edition.number.clone(),
    })
}

pub fn instrument_decide_notice(
    decided: &DecidedInstrument,
    draft: &InstrumentDecideDraft,
) -> String {
    format!(
        "Instrument {} {} — server confirms status {} (version {}).",
        draft.number,
        if draft.approve { "approved" } else { "rejected" },
        decided.status,
        decided.version
    )
}

pub fn confirm_instrument_decide(
    decided: &DecidedInstrument,
    draft: &InstrumentDecideDraft,
    found: &InstrumentWorkspace,
) -> Result<(), String> {
    let Some(item) = found
        .editions
        .iter()
        .find(|edition| edition.id == draft.edition_id)
    else {
        return Err("Confirmation mismatch: the instrument was not found on re-read.".into());
    };
    if item.status != decided.status || item.version != decided.version {
        return Err("Confirmation mismatch: the instrument status or version differs.".into());
    }
    if draft.approve && item.activation_journal_id != decided.journal_id {
        return Err("Confirmation mismatch: the activation journal differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRunPrepareDraft {
    pub input: InstrumentRunPrepareInput,
    pub edition_id: String,
    pub number: String,
}

pub fn build_instrument_run_prepare(
    edition: &InstrumentEdition,
    access: &Access,
    kind: &str,
    period_id: &str,
    entry_date: &str,
    bank_transaction: Option<&crate::port::InstrumentBank>,
    reason: &str,
) -> Result<InstrumentRunPrepareDraft, String> {
    if !can_prepare_instrument_run(edition, access) {
        return Err(instrument_run_note(edition, access)
            .unwrap_or_else(|| "Refresh the instrument, then prepare the payment again.".to_owned()));
    }
    let version = instrument_run_basis(edition)
        .ok_or_else(|| "Refresh the instrument, then prepare the payment again.".to_owned())?;
    let kind = kind.trim();
    if kind == "payoff" && edition.kind != "loan" {
        return Err("Only a loan can be paid off early.".into());
    }
    let Some(row) = bank_transaction else {
        return Err("Match the payment to an unmatched bank debit.".into());
    };
    if row.amount_minor >= 0
        || row.bank_account != edition.content.bank_account_id
    {
        return Err("Refresh the bank evidence and choose the debit again.".into());
    }
    let input = InstrumentRunPrepareInput {
        expected_version: version,
        kind: kind.to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        bank_transaction_id: row.id.clone(),
        bank_version: row.version,
        reason: reason.trim().to_owned(),
    };
    validate_instrument_run(&input)?;
    Ok(InstrumentRunPrepareDraft {
        input,
        edition_id: edition.id.clone(),
        number: edition.number.clone(),
    })
}

pub fn instrument_run_prepare_notice(
    prepared: &PreparedInstrumentRun,
    draft: &InstrumentRunPrepareDraft,
) -> String {
    format!(
        "Payment prepared for instrument {} — server confirms status {} (version {}), payment {}, category {}.",
        draft.number,
        prepared.status,
        prepared.version,
        prepared.result.payment,
        prepared.result.principal
    )
}

pub fn confirm_instrument_run_prepare(
    prepared: &PreparedInstrumentRun,
    draft: &InstrumentRunPrepareDraft,
    found: &InstrumentWorkspace,
) -> Result<(), String> {
    let Some(item) = found.runs.iter().find(|run| run.id == prepared.id) else {
        return Err("Confirmation mismatch: the payment was not found on re-read.".into());
    };
    if item.instrument_id != draft.edition_id {
        return Err("Confirmation mismatch: the payment belongs to a different instrument.".into());
    }
    if item.status != prepared.status || item.version != prepared.version {
        return Err("Confirmation mismatch: the payment status or version differs.".into());
    }
    if item.result.payment != prepared.result.payment
        || item.result.principal != prepared.result.principal
    {
        return Err("Confirmation mismatch: the scheduled payment amounts differ.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRunDecideDraft {
    pub run_id: String,
    pub post: bool,
    pub expected_version: i64,
    pub reason: String,
    pub instrument_number: String,
}

pub fn build_instrument_run_decide(
    run: &InstrumentRun,
    access: &Access,
    viewer_id: Option<&str>,
    post: bool,
    reason: &str,
    instrument_number: &str,
) -> Result<InstrumentRunDecideDraft, String> {
    if !can_decide_instrument_run(run, access, viewer_id) {
        return Err(instrument_run_decide_note(run, access, viewer_id)
            .unwrap_or_else(|| "Refresh the payment, then decide it again.".to_owned()));
    }
    let version = instrument_run_decide_basis(run)
        .ok_or_else(|| "Refresh the payment, then decide it again.".to_owned())?;
    validate_instrument_decision(version, reason)?;
    Ok(InstrumentRunDecideDraft {
        run_id: run.id.clone(),
        post,
        expected_version: version,
        reason: reason.trim().to_owned(),
        instrument_number: instrument_number.to_owned(),
    })
}

pub fn instrument_run_decide_notice(
    decided: &DecidedInstrument,
    draft: &InstrumentRunDecideDraft,
) -> String {
    format!(
        "Payment for instrument {} {} — server confirms status {} (version {}).",
        draft.instrument_number,
        if draft.post { "posted" } else { "rejected" },
        decided.status,
        decided.version
    )
}

pub fn confirm_instrument_run_decide(
    decided: &DecidedInstrument,
    draft: &InstrumentRunDecideDraft,
    found: &InstrumentWorkspace,
) -> Result<(), String> {
    let Some(item) = found.runs.iter().find(|run| run.id == draft.run_id) else {
        return Err("Confirmation mismatch: the payment was not found on re-read.".into());
    };
    if item.status != decided.status || item.version != decided.version {
        return Err("Confirmation mismatch: the payment status or version differs.".into());
    }
    if draft.post && item.journal_id != decided.journal_id {
        return Err("Confirmation mismatch: the payment journal differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentReverseDraft {
    pub input: InstrumentReverseInput,
    pub run_id: String,
    pub instrument_number: String,
}

pub fn build_instrument_reverse(
    run: &InstrumentRun,
    access: &Access,
    viewer_id: Option<&str>,
    period_id: &str,
    entry_date: &str,
    reason: &str,
    instrument_number: &str,
) -> Result<InstrumentReverseDraft, String> {
    if !can_reverse_instrument_run(run, access, viewer_id) {
        return Err(instrument_reverse_note(run, access, viewer_id)
            .unwrap_or_else(|| "Refresh the payment, then reverse it again.".to_owned()));
    }
    let version = instrument_reverse_basis(run)
        .ok_or_else(|| "Refresh the payment, then reverse it again.".to_owned())?;
    let input = InstrumentReverseInput {
        expected_version: version,
        reason: reason.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
    };
    validate_instrument_reverse(&input)?;
    Ok(InstrumentReverseDraft {
        input,
        run_id: run.id.clone(),
        instrument_number: instrument_number.to_owned(),
    })
}

pub fn instrument_reverse_notice(
    reversed: &ReversedInstrument,
    draft: &InstrumentReverseDraft,
) -> String {
    format!(
        "Payment for instrument {} reversed — server confirms status {} (version {}), reversal journal {}.",
        draft.instrument_number, reversed.status, reversed.version, reversed.reversal_journal_id
    )
}

pub fn confirm_instrument_reverse(
    reversed: &ReversedInstrument,
    draft: &InstrumentReverseDraft,
    found: &InstrumentWorkspace,
) -> Result<(), String> {
    let Some(item) = found.runs.iter().find(|run| run.id == draft.run_id) else {
        return Err("Confirmation mismatch: the payment was not found on re-read.".into());
    };
    if item.status != reversed.status || item.version != reversed.version {
        return Err("Confirmation mismatch: the payment status or version differs.".into());
    }
    if item.reversal_journal_id.as_deref() != Some(reversed.reversal_journal_id.as_str()) {
        return Err("Confirmation mismatch: the reversal journal differs.".into());
    }
    Ok(())
}


#[allow(non_snake_case)]
pub fn Instruments(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            InstrumentsBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn InstrumentsBodyView(port: AppPort, holding_slug: String) -> Element {
    InstrumentsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn InstrumentsBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_instrument_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = workspace_res.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(ws) => (instrument_rows(ws), Some(ws.clone()), None),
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
            {head("Instruments", &holding_slug)}
            section { class: "fin-card", aria_label: "Financed instruments",
                h2 { class: "fin-h2", "Financed instruments" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(ws) = &data {
                    p { class: "fin-muted", "{instrument_summary(ws)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No financed instruments yet" }
                        p { class: "fin-muted", "Prepared leases and loans will appear here as soon as they are recorded." }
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
            if let Some(ws) = &data {
                if let Some(id) = &want {
                    section { class: "fin-card", aria_label: "Instrument record",
                        h2 { class: "fin-h2", "Instrument {id}" }
                        match ws.editions.iter().find(|edition| &edition.id == id) {
                            Some(edition) => rsx! {
                                div { key: "{edition.id}", {InstrumentEditionView(port.clone(), ws.clone(), edition.clone(), done)} }
                            },
                            None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" } },
                        }
                    }
                }
                section { class: "fin-card", aria_label: "Payment and correction evidence",
                    h2 { class: "fin-h2", "Payment and correction evidence" }
                    if ws.runs.is_empty() {
                        p { class: "fin-muted", "No scheduled payments have been prepared yet." }
                    }
                    for run in ws.runs.clone() {
                        {InstrumentRunView(port.clone(), ws.clone(), run, done)}
                    }
                }
                section { class: "fin-card", aria_label: "New financed instrument",
                    h2 { class: "fin-h2", "New financed instrument" }
                    {InstrumentPrepareView(port.clone(), ws.clone(), None, done)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InstrumentRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            InstrumentRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn InstrumentRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    InstrumentRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn InstrumentRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let _ = want;
            p.get_instrument_workspace().await
        }
    });
    let got = workspace_res.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Instrument", &holding_slug)}
            section { class: "fin-card", aria_label: "Instrument record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(ws) => match ws.editions.iter().find(|edition| edition.id == id) {
                        Some(edition) => rsx! {
                            div { key: "{edition.id}", {InstrumentEditionView(port.clone(), ws.clone(), edition.clone(), refreshed)} }
                        },
                        None => not_found("Instrument not found"),
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InstrumentRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Instrument", &holding_slug)}
                section { class: "fin-card", aria_label: "Instrument record",
                    {not_found("Instrument not found")}
                }
            }
        }
    } else {
        InstrumentRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn InstrumentRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    InstrumentRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn InstrumentRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Instrument", &holding_slug)}
                section { class: "fin-card", aria_label: "Instrument record",
                    {not_found("Instrument not found")}
                }
            }
        }
    } else {
        InstrumentRecordPane(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn InstrumentRunRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            InstrumentRunRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn InstrumentRunRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    InstrumentRunRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn InstrumentRunRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_instrument_workspace().await }
    });
    let got = workspace_res.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Instrument payment", &holding_slug)}
            section { class: "fin-card", aria_label: "Instrument payment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(ws) => match ws.runs.iter().find(|run| run.id == id) {
                        Some(run) => rsx! {
                            div { key: "{run.id}", {InstrumentRunView(port.clone(), ws.clone(), run.clone(), refreshed)} }
                        },
                        None => not_found("Instrument payment not found"),
                    },
                }
            }
        }
    }
}

fn InstrumentEditionView(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    edition: InstrumentEdition,
    done: Callback<()>,
) -> Element {
    let content = &edition.content;
    let principal = content
        .principal
        .as_deref()
        .unwrap_or("Derived from the schedule");
    let first_due = content.first_due_date.as_deref().unwrap_or("—");
    let rou = content.right_of_use_account_id.as_deref().unwrap_or("—");
    let accum = content.accumulated_account_id.as_deref().unwrap_or("—");
    let depr = content.depreciation_account_id.as_deref().unwrap_or("—");
    let activation = edition
        .activation_journal_id
        .as_deref()
        .unwrap_or("Not recognized");
    let reviewed = edition.reviewed_by.as_deref().unwrap_or("Not reviewed");
    rsx! {
        div {
            h2 { class: "fin-h2", "{edition.number} · {edition.name}" }
            p { class: "fin-muted", "{edition.kind} · {edition.status} · edition {edition.edition} · version {edition.version}" }
            dl { class: "fin-fields",
                div { class: "fin-field", dt { "Chart" } dd { "{content.chart_id}" } }
                div { class: "fin-field", dt { "Currency" } dd { "{content.currency}" } }
                div { class: "fin-field", dt { "Start date" } dd { "{content.start_date}" } }
                div { class: "fin-field", dt { "First due date" } dd { "{first_due}" } }
                div { class: "fin-field", dt { "Term" } dd { "{content.months} months" } }
                div { class: "fin-field", dt { "Annual nominal rate" } dd { "{content.annual_rate_bps} bps" } }
                div { class: "fin-field", dt { "Monthly payment" } dd { "{content.payment} {content.currency}" } }
                div { class: "fin-field", dt { "Principal" } dd { "{principal}" } }
                div { class: "fin-field", dt { "Retained principal" } dd { "{edition.schedule.principal} {content.currency}" } }
                div { class: "fin-field", dt { "Bank account" } dd { "{content.bank_account_id}" } }
                div { class: "fin-field", dt { "Liability account" } dd { "{content.liability_account_id}" } }
                div { class: "fin-field", dt { "Interest expense account" } dd { "{content.interest_account_id}" } }
                div { class: "fin-field", dt { "Right-of-use account" } dd { "{rou}" } }
                div { class: "fin-field", dt { "Accumulated depreciation account" } dd { "{accum}" } }
                div { class: "fin-field", dt { "Depreciation expense account" } dd { "{depr}" } }
                div { class: "fin-field", dt { "Activation journal" } dd { "{activation}" } }
                div { class: "fin-field", dt { "Prepared by" } dd { "{edition.prepared_by}" } }
                div { class: "fin-field", dt { "Reviewed by" } dd { "{reviewed}" } }
                div { class: "fin-field", dt { "Preparation reason" } dd { "{edition.reason}" } }
            }
            if !content.dimensions.is_empty() {
                for (code, value) in content.dimensions.clone() {
                    p { class: "fin-muted", key: "{code}", "{code} = {value}" }
                }
            }
            h2 { class: "fin-h2", "Retained repayment schedule" }
            for row in edition.schedule.rows.clone() {
                p { class: "fin-muted", key: "{row.ordinal}", "#{row.ordinal} · due {row.due_date} · payment {row.payment} · interest {row.interest} · category {row.principal} · closing {row.closing}" }
            }
            {InstrumentDecideView(port.clone(), workspace.clone(), edition.clone(), done)}
            if edition.kind == "lease" {
                {InstrumentPrepareView(port.clone(), workspace.clone(), Some(edition.clone()), done)}
            }
            {InstrumentRunPrepareView(port.clone(), workspace.clone(), edition.clone(), done)}
        }
    }
}

fn InstrumentRunView(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    run: InstrumentRun,
    done: Callback<()>,
) -> Element {
    let number = workspace
        .editions
        .iter()
        .find(|edition| edition.id == run.instrument_id)
        .map(|edition| edition.number.clone())
        .unwrap_or_default();
    let journal = run.journal_id.as_deref().unwrap_or("Not posted");
    let reversal = run
        .reversal_journal_id
        .as_deref()
        .unwrap_or("Not reversed");
    let reviewed = run.reviewed_by.as_deref().unwrap_or("Not reviewed");
    rsx! {
        article {
            dl { class: "fin-fields",
                div { class: "fin-field", dt { "Instrument" } dd { "{number}" } }
                div { class: "fin-field", dt { "Status" } dd { "{run.status}" } }
                div { class: "fin-field", dt { "Ordinal" } dd { "#{run.ordinal}" } }
                div { class: "fin-field", dt { "Entry date" } dd { "{run.entry_date}" } }
                div { class: "fin-field", dt { "Payment" } dd { "{run.result.payment}" } }
                div { class: "fin-field", dt { "Interest" } dd { "{run.result.interest}" } }
                div { class: "fin-field", dt { "Category principal" } dd { "{run.result.principal}" } }
                div { class: "fin-field", dt { "Closing balance" } dd { "{run.result.closing}" } }
                div { class: "fin-field", dt { "Journal" } dd { "{journal}" } }
                div { class: "fin-field", dt { "Reversal journal" } dd { "{reversal}" } }
                div { class: "fin-field", dt { "Prepared by" } dd { "{run.prepared_by}" } }
                div { class: "fin-field", dt { "Reviewed by" } dd { "{reviewed}" } }
                div { class: "fin-field", dt { "Reason" } dd { "{run.reason}" } }
            }
            {InstrumentRunDecideView(port.clone(), workspace.clone(), run.clone(), number.clone(), done)}
            {InstrumentReverseView(port.clone(), workspace.clone(), run.clone(), number.clone(), done)}
        }
    }
}

fn InstrumentPrepareView(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    parent: Option<InstrumentEdition>,
    done: Callback<()>,
) -> Element {
    let allowed = match &parent {
        Some(edition) => can_amend_instrument(edition, &workspace.access),
        None => workspace.access.can_write(),
    };
    if allowed {
        InstrumentPrepareForm(port, workspace, parent, done)
    } else if parent.is_none() {
        match instrument_write_note(&workspace.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    } else {
        match instrument_amend_note(parent.as_ref().expect("parent"), &workspace.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedInstrumentForm {
    input: InstrumentPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InstrumentAttemptForm {
    key: String,
    input: InstrumentPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InstrumentReceiptForm {
    prepared: PreparedInstrument,
    input: InstrumentPrepareDraft,
}

fn held_instrument_uncertain(
    held: Option<&PreparedInstrumentForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_instrument_line(held: &PreparedInstrumentForm) -> String {
    format!(
        "Result unknown: instrument {} may already have been prepared. Try again resends exactly this instrument under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the instruments list, or reload, to see whether it landed before changing anything.",
        held.input.number
    )
}

#[allow(non_snake_case)]
fn InstrumentPrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    parent: Option<InstrumentEdition>,
    done: Callback<()>,
) -> Element {
    let seed = parent.as_ref().map(|edition| edition.content.clone());
    let seed_kind = seed
        .as_ref()
        .map(|content| content.kind.clone())
        .unwrap_or_else(|| "loan".to_owned());
    let seed_chart = seed
        .as_ref()
        .map(|content| content.chart_id.clone())
        .unwrap_or_default();
    let seed_number = seed
        .as_ref()
        .map(|content| content.number.clone())
        .unwrap_or_default();
    let seed_name = seed
        .as_ref()
        .map(|content| content.name.clone())
        .unwrap_or_default();
    let seed_start = seed
        .as_ref()
        .map(|content| content.start_date.clone())
        .unwrap_or_default();
    let seed_first_due = seed
        .as_ref()
        .and_then(|content| content.first_due_date.clone())
        .unwrap_or_default();
    let seed_months = seed
        .as_ref()
        .map(|content| content.months.to_string())
        .unwrap_or_else(|| "12".to_owned());
    let seed_rate = seed
        .as_ref()
        .map(|content| content.annual_rate_bps.to_string())
        .unwrap_or_else(|| "0".to_owned());
    let seed_payment = seed
        .as_ref()
        .map(|content| content.payment.clone())
        .unwrap_or_default();
    let seed_principal = seed
        .as_ref()
        .and_then(|content| content.principal.clone())
        .unwrap_or_default();
    let seed_bank = seed
        .as_ref()
        .map(|content| content.bank_account_id.clone())
        .unwrap_or_default();
    let seed_liab = seed
        .as_ref()
        .map(|content| content.liability_account_id.clone())
        .unwrap_or_default();
    let seed_interest = seed
        .as_ref()
        .map(|content| content.interest_account_id.clone())
        .unwrap_or_default();
    let seed_rou = seed
        .as_ref()
        .and_then(|content| content.right_of_use_account_id.clone())
        .unwrap_or_default();
    let seed_accum = seed
        .as_ref()
        .and_then(|content| content.accumulated_account_id.clone())
        .unwrap_or_default();
    let seed_depr = seed
        .as_ref()
        .and_then(|content| content.depreciation_account_id.clone())
        .unwrap_or_default();
    let seed_dims = seed
        .as_ref()
        .map(|content| instrument_dimensions_text(&content.dimensions))
        .unwrap_or_default();
    let mut kind_in = use_signal(|| seed_kind.clone());
    let mut chart_in = use_signal(|| seed_chart.clone());
    let mut number_in = use_signal(|| seed_number.clone());
    let mut name_in = use_signal(|| seed_name.clone());
    let mut start_in = use_signal(|| seed_start.clone());
    let mut first_due_in = use_signal(|| seed_first_due.clone());
    let mut months_in = use_signal(|| seed_months.clone());
    let mut rate_in = use_signal(|| seed_rate.clone());
    let mut payment_in = use_signal(|| seed_payment.clone());
    let mut principal_in = use_signal(|| seed_principal.clone());
    let mut bank_in = use_signal(|| seed_bank.clone());
    let mut liab_in = use_signal(|| seed_liab.clone());
    let mut interest_in = use_signal(|| seed_interest.clone());
    let mut rou_in = use_signal(|| seed_rou.clone());
    let mut accum_in = use_signal(|| seed_accum.clone());
    let mut depr_in = use_signal(|| seed_depr.clone());
    let mut dims_in = use_signal(|| seed_dims.clone());
    let mut reason_in = use_signal(String::new);
    let mut period_in = use_signal(String::new);
    let mut credit_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedInstrumentForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<InstrumentAttemptForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<InstrumentReceiptForm>);
    let prep_port = port.clone();
    let prep_res = use_resource(move || {
        let p = prep_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_instrument(&a.input.input, &a.key).await,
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
        let outcome = (*prep_res.read()).clone().flatten();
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
                receipt.set(Some(InstrumentReceiptForm {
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
                Some(_) => Some(p.get_instrument_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let parent_prepare = parent.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_instrument_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_instrument_line(held_item)));
            }
            return;
        }
        let chart_now = chart_in.read().clone();
        let bank_now = bank_in.read().clone();
        let credit_id = credit_in.read().clone();
        let credit_row = workspace_prepare
            .bank
            .iter()
            .find(|row| row.id == credit_id);
        match build_instrument_prepare(
            &workspace_prepare,
            &kind_in.read().clone(),
            &number_in.read().clone(),
            &name_in.read().clone(),
            &chart_now,
            &start_in.read().clone(),
            &first_due_in.read().clone(),
            &months_in.read().clone(),
            &rate_in.read().clone(),
            &payment_in.read().clone(),
            &principal_in.read().clone(),
            &bank_now,
            &liab_in.read().clone(),
            &interest_in.read().clone(),
            &rou_in.read().clone(),
            &accum_in.read().clone(),
            &depr_in.read().clone(),
            &dims_in.read().clone(),
            &reason_in.read().clone(),
            &period_in.read().clone(),
            parent_prepare.as_ref(),
            credit_row,
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| instrument_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedInstrumentForm { input, key }));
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
        attempt.set(Some(InstrumentAttemptForm {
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
    let chart_options = instrument_chart_options(&workspace.accounts);
    let chart_now = chart_in.read().clone();
    let kind_now = kind_in.read().clone();
    let number_now = number_in.read().clone();
    let name_now = name_in.read().clone();
    let start_now = start_in.read().clone();
    let first_due_now = first_due_in.read().clone();
    let months_now = months_in.read().clone();
    let rate_now = rate_in.read().clone();
    let payment_now = payment_in.read().clone();
    let principal_now = principal_in.read().clone();
    let bank_now = bank_in.read().clone();
    let liab_now = liab_in.read().clone();
    let interest_now = interest_in.read().clone();
    let rou_now = rou_in.read().clone();
    let accum_now = accum_in.read().clone();
    let depr_now = depr_in.read().clone();
    let dims_now = dims_in.read().clone();
    let reason_now = reason_in.read().clone();
    let period_now = period_in.read().clone();
    let credit_now = credit_in.read().clone();
    let currency_now = instrument_chart_currency(&workspace.accounts, &chart_now)
        .unwrap_or_default();
    let bank_options = instrument_accounts(&workspace.accounts, &chart_now, "asset", "bank");
    let liab_options =
        instrument_accounts(&workspace.accounts, &chart_now, "liability", "none");
    let expense_options =
        instrument_accounts(&workspace.accounts, &chart_now, "expense", "none");
    let asset_options = instrument_accounts(&workspace.accounts, &chart_now, "asset", "none");
    let credit_options: Vec<(String, String)> = instrument_bank_credits(&workspace.bank, &bank_now)
        .iter()
        .map(|row| {
            (
                row.id.clone(),
                format!(
                    "{} · {} {} · {}",
                    money(row.amount_minor, &row.currency),
                    row.transaction_date,
                    row.external_id,
                    row.version
                ),
            )
        })
        .collect();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_instrument_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let amending = parent.is_some();
    let title = if amending {
        "Amend lease terms"
    } else {
        "Prepare a financed instrument"
    };
    let prefix = if amending {
        "fin-instrument-amend"
    } else {
        "fin-instrument-new"
    };
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "{title}" }
            p { class: "fin-muted", "Preparing records a draft instrument. Approval by an independent reviewer activates it and posts the opening journal. The server re-checks accounts, currency, bank evidence and the schedule." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This instrument was prepared below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{prefix}-kind", "Kind" }
                select { id: "{prefix}-kind", class: "fin-select", value: "{kind_now}", disabled: busy || locked || amending,
                    onchange: move |event| { kind_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "loan", "Loan" }
                    option { value: "lease", "Lease" }
                }
                label { class: "fin-label", r#for: "{prefix}-chart", "Chart" }
                if chart_options.is_empty() {
                    p { class: "fin-muted", "No active chart accounts are available in this workspace." }
                } else {
                    select { id: "{prefix}-chart", class: "fin-select", value: "{chart_now}", disabled: busy || locked || amending,
                        onchange: move |event| {
                            chart_in.set(event.value());
                            bank_in.set(String::new());
                            liab_in.set(String::new());
                            interest_in.set(String::new());
                            rou_in.set(String::new());
                            accum_in.set(String::new());
                            depr_in.set(String::new());
                            credit_in.set(String::new());
                            reset_prepared.call(());
                        },
                        option { value: "", "Choose a chart" }
                        for (value, label) in chart_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                if !currency_now.is_empty() {
                    p { class: "fin-muted", "Currency {currency_now} · accounts are filtered to this chart." }
                }
                label { class: "fin-label", r#for: "{prefix}-number", "Instrument number" }
                input { id: "{prefix}-number", class: "fin-input", value: "{number_now}", disabled: busy || locked || amending, oninput: move |event| { number_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{prefix}-name", "Name" }
                input { id: "{prefix}-name", class: "fin-input", value: "{name_now}", disabled: busy || locked, oninput: move |event| { name_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{prefix}-start", "Start date" }
                input { id: "{prefix}-start", class: "fin-input", value: "{start_now}", disabled: busy || locked, oninput: move |event| { start_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{prefix}-first-due", "First due date (optional)" }
                input { id: "{prefix}-first-due", class: "fin-input", value: "{first_due_now}", disabled: busy || locked, oninput: move |event| { first_due_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{prefix}-months", "Term, months" }
                input { id: "{prefix}-months", class: "fin-input", value: "{months_now}", disabled: busy || locked, oninput: move |event| { months_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{prefix}-rate", "Annual nominal rate, basis points (100 = 1.00%)" }
                input { id: "{prefix}-rate", class: "fin-input", value: "{rate_now}", disabled: busy || locked, oninput: move |event| { rate_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{prefix}-payment", "Monthly payment" }
                input { id: "{prefix}-payment", class: "fin-input", value: "{payment_now}", disabled: busy || locked, oninput: move |event| { payment_in.set(event.value()); reset_prepared.call(()); } }
                if kind_now == "loan" {
                    label { class: "fin-label", r#for: "{prefix}-principal", "Opening principal" }
                    input { id: "{prefix}-principal", class: "fin-input", value: "{principal_now}", disabled: busy || locked, oninput: move |event| { principal_in.set(event.value()); reset_prepared.call(()); } }
                }
                label { class: "fin-label", r#for: "{prefix}-bank", "Bank account (asset, bank control)" }
                select { id: "{prefix}-bank", class: "fin-select", value: "{bank_now}", disabled: busy || locked,
                    onchange: move |event| { bank_in.set(event.value()); credit_in.set(String::new()); reset_prepared.call(()); },
                    option { value: "", "Choose an account" }
                    for (value, label) in bank_options.clone() {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-liab", "Liability account" }
                select { id: "{prefix}-liab", class: "fin-select", value: "{liab_now}", disabled: busy || locked,
                    onchange: move |event| { liab_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose an account" }
                    for (value, label) in liab_options.clone() {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-interest", "Interest expense account" }
                select { id: "{prefix}-interest", class: "fin-select", value: "{interest_now}", disabled: busy || locked,
                    onchange: move |event| { interest_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose an account" }
                    for (value, label) in expense_options.clone() {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
                if kind_now == "lease" {
                    label { class: "fin-label", r#for: "{prefix}-rou", "Right-of-use asset account" }
                    select { id: "{prefix}-rou", class: "fin-select", value: "{rou_now}", disabled: busy || locked,
                        onchange: move |event| { rou_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an account" }
                        for (value, label) in asset_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                    label { class: "fin-label", r#for: "{prefix}-accum", "Accumulated depreciation account" }
                    select { id: "{prefix}-accum", class: "fin-select", value: "{accum_now}", disabled: busy || locked,
                        onchange: move |event| { accum_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an account" }
                        for (value, label) in asset_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                    label { class: "fin-label", r#for: "{prefix}-depr", "Depreciation expense account" }
                    select { id: "{prefix}-depr", class: "fin-select", value: "{depr_now}", disabled: busy || locked,
                        onchange: move |event| { depr_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an account" }
                        for (value, label) in expense_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                if kind_now == "loan" {
                    label { class: "fin-label", r#for: "{prefix}-credit", "Opening principal bank credit" }
                    if bank_now.is_empty() {
                        p { class: "fin-muted", "Choose the bank account first." }
                    } else if credit_options.is_empty() {
                        p { class: "fin-muted", "No unmatched credit is available for this bank account." }
                    } else {
                        select { id: "{prefix}-credit", class: "fin-select", value: "{credit_now}", disabled: busy || locked,
                            onchange: move |event| { credit_in.set(event.value()); reset_prepared.call(()); },
                            option { value: "", "Choose an unmatched credit" }
                            for (value, label) in credit_options.clone() {
                                option { key: "{value}", value: "{value}", "{label}" }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-dimensions", "Posting dimensions (optional, one code=value per line)" }
                textarea { id: "{prefix}-dimensions", class: "fin-input", value: "{dims_now}", disabled: busy || locked, oninput: move |event| { dims_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{prefix}-period", "Open activation period" }
                if workspace.periods.is_empty() {
                    p { class: "fin-muted", "No open period is available in this workspace." }
                } else {
                    select { id: "{prefix}-period", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                        onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose a period" }
                        for period in workspace.periods.clone() {
                            option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-reason", "Preparation reason" }
                input { id: "{prefix}-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()),
                            if amending { "Prepare amendment" } else { "Prepare instrument" }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending prepare request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared instrument" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Instrument" } dd { "{current.input.input.number} · {current.input.input.name}" } }
                            div { class: "fin-field", dt { "Kind" } dd { "{current.input.input.kind}" } }
                            div { class: "fin-field", dt { "Monthly payment" } dd { "{current.input.input.payment} {current.input.input.currency}" } }
                            div { class: "fin-field", dt { "Term" } dd { "{current.input.input.months} months" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this instrument. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else if amending { "Prepare amendment" } else { "Prepare instrument" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_instrument_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this instrument, so nothing was prepared. Try again resends exactly this instrument under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Instrument prepared" }
                    p { class: "fin-balance-ok", role: "status", "{instrument_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the instruments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The instrument was prepared, but the workspace could not be re-read ({error_line(error)}). Reopen this instrument before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_instrument_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the instruments record carries this instrument." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this instrument before doing anything else with it." }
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

fn InstrumentDecideView(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    edition: InstrumentEdition,
    done: Callback<()>,
) -> Element {
    if can_decide_instrument(&edition, &workspace.access, workspace.viewer_id.as_deref()) {
        InstrumentDecideForm(port, workspace, edition, done)
    } else {
        match instrument_decide_note(&edition, &workspace.access, workspace.viewer_id.as_deref()) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedInstrumentDecide {
    input: InstrumentDecideDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InstrumentDecideAttempt {
    key: String,
    input: InstrumentDecideDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InstrumentDecideReceipt {
    decided: DecidedInstrument,
    input: InstrumentDecideDraft,
}

fn held_instrument_decide_uncertain(
    held: Option<&PreparedInstrumentDecide>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_instrument_decide_line(held: &PreparedInstrumentDecide) -> String {
    format!(
        "Result unknown: this review decision for instrument {} may already have landed. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — reopen the instrument, or reload, to see whether it landed before changing anything.",
        held.input.number
    )
}

#[allow(non_snake_case)]
fn InstrumentDecideForm(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    edition: InstrumentEdition,
    done: Callback<()>,
) -> Element {
    let heading = format!("{} · {}", edition.number, edition.name);
    let version = edition.version;
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedInstrumentDecide>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<InstrumentDecideAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<InstrumentDecideReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_instrument(
                        &a.input.edition_id,
                        a.input.approve,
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
                receipt.set(Some(InstrumentDecideReceipt {
                    decided,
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
                Some(_) => Some(p.get_instrument_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let edition_prepare = edition.clone();
    let access_prepare = workspace.access.clone();
    let viewer_prepare = workspace.viewer_id.clone();
    let prepare_cb = Callback::new(move |approve: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_instrument_decide_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_instrument_decide_line(held_item)));
            }
            return;
        }
        match build_instrument_decide(
            &edition_prepare,
            &access_prepare,
            viewer_prepare.as_deref(),
            approve,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| instrument_decision_key(approve, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedInstrumentDecide { input, key }));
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
        attempt.set(Some(InstrumentDecideAttempt {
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
        || held_instrument_decide_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Record accountancy review decision" }
            p { class: "fin-muted", "This decision applies to draft instrument {heading} (version {version}). Approval activates it and posts the opening journal; rejection closes the draft. Both need finance.approve from a reviewer other than the preparer." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This instrument was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-instrument-decide-reason", "Review reason" }
                input { id: "fin-instrument-decide-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(true), "Approve and activate" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call(false), "Reject draft" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending review decision…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.approve { "Approve and activate" } else { "Reject draft" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Recording…" } else if current.input.approve { "Approve and activate" } else { "Reject draft" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_instrument_decide_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the draft is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Review decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{instrument_decide_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the instruments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The instrument was decided, but the workspace could not be re-read ({error_line(error)}). Reopen this instrument before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_instrument_decide(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the instruments record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this instrument before doing anything else with it." }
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

fn InstrumentRunPrepareView(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    edition: InstrumentEdition,
    done: Callback<()>,
) -> Element {
    if can_prepare_instrument_run(&edition, &workspace.access) {
        InstrumentRunPrepareForm(port, workspace, edition, done)
    } else {
        match instrument_run_note(&edition, &workspace.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedRunForm {
    input: InstrumentRunPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RunAttemptForm {
    key: String,
    input: InstrumentRunPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RunReceiptForm {
    prepared: PreparedInstrumentRun,
    input: InstrumentRunPrepareDraft,
}

fn held_run_uncertain(
    held: Option<&PreparedRunForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_run_line(held: &PreparedRunForm) -> String {
    format!(
        "Result unknown: a payment for instrument {} may already have been prepared. Try again resends exactly this payment under the same reference, so it cannot prepare twice. Terms are locked until this resolves — reopen the instrument, or reload, to see whether it landed before changing anything.",
        held.input.number
    )
}

#[allow(non_snake_case)]
fn InstrumentRunPrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    edition: InstrumentEdition,
    done: Callback<()>,
) -> Element {
    let prefix = format!("fin-instrument-schedule-{}", edition.id);
    let bank_account = edition.content.bank_account_id.clone();
    let mut kind_in = use_signal(|| "payment".to_owned());
    let mut period_in = use_signal(String::new);
    let mut entry_in = use_signal(String::new);
    let mut debit_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedRunForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<RunAttemptForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<RunReceiptForm>);
    let run_port = port.clone();
    let run_res = use_resource(move || {
        let p = run_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_instrument_run(&a.input.edition_id, &a.input.input, &a.key)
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
        let outcome = (*run_res.read()).clone().flatten();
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
                receipt.set(Some(RunReceiptForm {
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
                Some(_) => Some(p.get_instrument_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let edition_prepare = edition.clone();
    let access_prepare = workspace.access.clone();
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_run_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_run_line(held_item)));
            }
            return;
        }
        let debit_id = debit_in.read().clone();
        let debit_row = workspace_prepare.bank.iter().find(|row| row.id == debit_id);
        match build_instrument_run_prepare(
            &edition_prepare,
            &access_prepare,
            &kind_in.read().clone(),
            &period_in.read().clone(),
            &entry_in.read().clone(),
            debit_row,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| instrument_run_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedRunForm { input, key }));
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
        attempt.set(Some(RunAttemptForm {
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
    let kind_now = kind_in.read().clone();
    let period_now = period_in.read().clone();
    let entry_now = entry_in.read().clone();
    let debit_now = debit_in.read().clone();
    let reason_now = reason_in.read().clone();
    let debit_options: Vec<(String, String)> =
        instrument_bank_debits(&workspace.bank, &bank_account)
            .iter()
            .map(|row| {
                (
                    row.id.clone(),
                    format!(
                        "{} · {} {} · {}",
                        money(row.amount_minor, &row.currency),
                        row.transaction_date,
                        row.external_id,
                        row.version
                    ),
                )
            })
            .collect();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_run_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let period_id = format!("{prefix}-period");
    let entry_id = format!("{prefix}-entry");
    let debit_id_label = format!("{prefix}-debit");
    let reason_id = format!("{prefix}-reason");
    let kind_id = format!("{prefix}-kind");
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Schedule the next payment" }
            p { class: "fin-muted", "Preparing records one scheduled payment or payoff draft for {edition.number}. Posting it later needs an independent reviewer. The server re-checks schedule, bank evidence and period." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "A payment was prepared below. Reopen the instrument to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{kind_id}", "Payment kind" }
                select { id: "{kind_id}", class: "fin-select", value: "{kind_now}", disabled: busy || locked,
                    onchange: move |event| { kind_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "payment", "Scheduled payment" }
                    if edition.kind == "loan" {
                        option { value: "payoff", "Payoff" }
                    }
                }
                label { class: "fin-label", r#for: "{period_id}", "Open accounting period" }
                if workspace.periods.is_empty() {
                    p { class: "fin-muted", "No open period is available in this workspace." }
                } else {
                    select { id: "{period_id}", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                        onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose a period" }
                        for period in workspace.periods.clone() {
                            option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{entry_id}", "Entry date" }
                input { id: "{entry_id}", class: "fin-input", value: "{entry_now}", disabled: busy || locked, oninput: move |event| { entry_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{debit_id_label}", "Unmatched bank debit" }
                if debit_options.is_empty() {
                    p { class: "fin-muted", "No unmatched debit is available for the retained bank account." }
                } else {
                    select { id: "{debit_id_label}", class: "fin-select", value: "{debit_now}", disabled: busy || locked,
                        onchange: move |event| { debit_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an unmatched debit" }
                        for (value, label) in debit_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{reason_id}", "Payment reason" }
                input { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare payment" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending payment request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared payment" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Kind" } dd { "{current.input.input.kind}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Bank debit" } dd { "{current.input.input.bank_transaction_id}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this payment. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare scheduled payment" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_run_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this payment, so nothing was prepared. Try again resends exactly this payment under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Payment prepared" }
                    p { class: "fin-balance-ok", role: "status", "{instrument_run_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the instruments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The payment was prepared, but the workspace could not be re-read ({error_line(error)}). Reopen this instrument before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_instrument_run_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the instruments record carries this payment." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this instrument before doing anything else with it." }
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

fn InstrumentRunDecideView(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    run: InstrumentRun,
    number: String,
    done: Callback<()>,
) -> Element {
    if can_decide_instrument_run(&run, &workspace.access, workspace.viewer_id.as_deref()) {
        InstrumentRunDecideForm(port, workspace, run, number, done)
    } else {
        match instrument_run_decide_note(&run, &workspace.access, workspace.viewer_id.as_deref()) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedRunDecideForm {
    input: InstrumentRunDecideDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RunDecideAttemptForm {
    key: String,
    input: InstrumentRunDecideDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RunDecideReceiptForm {
    decided: DecidedInstrument,
    input: InstrumentRunDecideDraft,
}

fn held_run_decide_uncertain(
    held: Option<&PreparedRunDecideForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_run_decide_line(held: &PreparedRunDecideForm) -> String {
    format!(
        "Result unknown: this payment decision for instrument {} may already have landed. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — reopen the instrument, or reload, to see whether it landed before changing anything.",
        held.input.instrument_number
    )
}

#[allow(non_snake_case)]
fn InstrumentRunDecideForm(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    run: InstrumentRun,
    number: String,
    done: Callback<()>,
) -> Element {
    let reason_id = format!("fin-instrument-run-decide-{}-reason", run.id);
    let version = run.version;
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedRunDecideForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<RunDecideAttemptForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<RunDecideReceiptForm>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_instrument_run(
                        &a.input.run_id,
                        a.input.post,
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
                receipt.set(Some(RunDecideReceiptForm {
                    decided,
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
                Some(_) => Some(p.get_instrument_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let run_prepare = run.clone();
    let access_prepare = workspace.access.clone();
    let viewer_prepare = workspace.viewer_id.clone();
    let number_prepare = number.clone();
    let prepare_cb = Callback::new(move |post: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_run_decide_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_run_decide_line(held_item)));
            }
            return;
        }
        match build_instrument_run_decide(
            &run_prepare,
            &access_prepare,
            viewer_prepare.as_deref(),
            post,
            &reason_in.read().clone(),
            &number_prepare,
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| instrument_run_decision_key(post, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedRunDecideForm { input, key }));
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
        attempt.set(Some(RunDecideAttemptForm {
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
        || held_run_decide_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Record payment review decision" }
            p { class: "fin-muted", "This decision applies to the prepared payment for instrument {number} (version {version}). Posting needs finance.approve from a reviewer other than the preparer; the server re-checks the schedule and bank evidence." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This payment was decided below. Reopen the instrument to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{reason_id}", "Review reason" }
                input { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(true), "Post payment" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call(false), "Reject payment draft" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending payment decision…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.post { "Post payment" } else { "Reject payment draft" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Recording…" } else if current.input.post { "Post payment" } else { "Reject payment draft" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_run_decide_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the payment draft is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Payment decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{instrument_run_decide_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the instruments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The payment was decided, but the workspace could not be re-read ({error_line(error)}). Reopen this instrument before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_instrument_run_decide(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the instruments record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this instrument before doing anything else with it." }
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

fn InstrumentReverseView(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    run: InstrumentRun,
    number: String,
    done: Callback<()>,
) -> Element {
    if can_reverse_instrument_run(&run, &workspace.access, workspace.viewer_id.as_deref()) {
        InstrumentReverseForm(port, workspace, run, number, done)
    } else {
        match instrument_reverse_note(&run, &workspace.access, workspace.viewer_id.as_deref()) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedReverseForm {
    input: InstrumentReverseDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReverseAttemptForm {
    key: String,
    input: InstrumentReverseDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReverseReceiptForm {
    reversed: ReversedInstrument,
    input: InstrumentReverseDraft,
}

fn held_instrument_reverse_uncertain(
    held: Option<&PreparedReverseForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_instrument_reverse_line(held: &PreparedReverseForm) -> String {
    format!(
        "Result unknown: this payment reversal for instrument {} may already have landed. Try again resends exactly this reversal under the same reference, so it cannot reverse twice. Terms are locked until this resolves — reopen the instrument, or reload, to see whether it landed before changing anything.",
        held.input.instrument_number
    )
}

#[allow(non_snake_case)]
fn InstrumentReverseForm(
    port: Arc<dyn FinancePort>,
    workspace: InstrumentWorkspace,
    run: InstrumentRun,
    number: String,
    done: Callback<()>,
) -> Element {
    let prefix = format!("fin-instrument-reverse-{}", run.id);
    let version = run.version;
    let mut period_in = use_signal(String::new);
    let mut entry_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedReverseForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<ReverseAttemptForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<ReverseReceiptForm>);
    let reverse_port = port.clone();
    let reverse_res = use_resource(move || {
        let p = reverse_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.reverse_instrument_run(&a.input.run_id, &a.input.input, &a.key).await,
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
        let outcome = (*reverse_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(reversed) => {
                latched_uncertain.set(false);
                receipt.set(Some(ReverseReceiptForm {
                    reversed,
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
                Some(_) => Some(p.get_instrument_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let run_prepare = run.clone();
    let access_prepare = workspace.access.clone();
    let viewer_prepare = workspace.viewer_id.clone();
    let number_prepare = number.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_instrument_reverse_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_instrument_reverse_line(held_item)));
            }
            return;
        }
        match build_instrument_reverse(
            &run_prepare,
            &access_prepare,
            viewer_prepare.as_deref(),
            &period_in.read().clone(),
            &entry_in.read().clone(),
            &reason_in.read().clone(),
            &number_prepare,
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| instrument_reverse_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedReverseForm { input, key }));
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
        attempt.set(Some(ReverseAttemptForm {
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
    let entry_now = entry_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_instrument_reverse_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let period_id = format!("{prefix}-period");
    let entry_id = format!("{prefix}-entry");
    let reason_id = format!("{prefix}-reason");
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Reverse the posted payment" }
            p { class: "fin-muted", "Reversing posts an owned reversal for the posted payment of instrument {number} (version {version}) and needs finance.approve from a reviewer other than the preparer. The server re-checks later work." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This payment was reversed below. Reopen the instrument to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{period_id}", "Open reversal period" }
                if workspace.periods.is_empty() {
                    p { class: "fin-muted", "No open period is available in this workspace." }
                } else {
                    select { id: "{period_id}", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                        onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose a period" }
                        for period in workspace.periods.clone() {
                            option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{entry_id}", "Entry date" }
                input { id: "{entry_id}", class: "fin-input", value: "{entry_now}", disabled: busy || locked, oninput: move |event| { entry_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{reason_id}", "Reversal reason" }
                input { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare reversal" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending reversal request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared reversal" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Reversing uses the secure reference held for this prepared reversal. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Reversing…" } else { "Reverse posted payment" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_instrument_reverse_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this reversal, so the payment is unchanged. Try again resends exactly this reversal under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh instruments" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Reversal confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{instrument_reverse_notice(&current_receipt.reversed, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the instruments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The payment was reversed, but the workspace could not be re-read ({error_line(error)}). Reopen this instrument before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_instrument_reverse(&current_receipt.reversed, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the instruments record carries this reversal." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this instrument before doing anything else with it." }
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


#[cfg(test)]
mod instrument_record_section_tests {
    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
    use dioxus::prelude::{Element, Props};

    use super::*;
    use crate::port::{Invoice, InvoicePage, Journal, JournalPage};

    struct SectionFake {
        seen: Arc<Mutex<Vec<String>>>,
        denied: bool,
    }

    impl FinancePort for SectionFake {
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

        fn get_instrument_workspace<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, InstrumentWorkspace> {
            self.seen
                .lock()
                .expect("seen lock")
                .push("loaded".to_owned());
            let denied = self.denied;
            Box::pin(async move {
                if denied {
                    Err(FinanceError::Forbidden(
                        "Instruments are denied for this holding".to_owned(),
                    ))
                } else {
                    Ok(InstrumentWorkspace {
                        editions: Vec::new(),
                        runs: Vec::new(),
                        accounts: Vec::new(),
                        periods: Vec::new(),
                        bank: Vec::new(),
                        access: Access::default(),
                        viewer_id: None,
                    })
                }
            })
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
    struct SectionProps {
        port: TestPort,
        section: Option<String>,
        pane: bool,
    }

    fn root(props: SectionProps) -> Element {
        if props.pane {
            InstrumentRecordPaneSection(
                props.port.0.clone(),
                "acme".to_owned(),
                "inst-1".to_owned(),
                props.section,
            )
        } else {
            InstrumentRecordSection(
                props.port.0.clone(),
                "acme".to_owned(),
                "inst-1".to_owned(),
                props.section,
            )
        }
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

    fn render_section(
        denied: bool,
        section: Option<String>,
        pane: bool,
    ) -> (Vec<String>, Vec<String>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port: Arc<dyn FinancePort> = Arc::new(SectionFake {
            seen: seen.clone(),
            denied,
        });
        let mut dom = VirtualDom::new_with_props(
            root,
            SectionProps {
                port: TestPort(port),
                section,
                pane,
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
    fn instrument_bogus_section_denies_without_load() {
        for pane in [false, true] {
            let (texts, seen) = render_section(false, Some("history".to_owned()), pane);
            assert!(has(&texts, "Instrument not found"), "{texts:?}");
            assert!(seen.is_empty(), "{seen:?}");
        }
    }

    #[test]
    fn instrument_overview_section_loads_record() {
        for section in [None, Some("overview".to_owned())] {
            let (texts, seen) = render_section(false, section, false);
            assert_eq!(seen, vec!["loaded".to_owned()]);
            assert!(has(&texts, "Instrument not found"), "{texts:?}");
        }
    }

    #[test]
    fn instrument_overview_section_surfaces_forbidden() {
        let (texts, seen) = render_section(true, Some("overview".to_owned()), true);
        assert_eq!(seen, vec!["loaded".to_owned()]);
        assert!(
            has(&texts, "Instruments are denied for this holding"),
            "{texts:?}"
        );
    }
}
