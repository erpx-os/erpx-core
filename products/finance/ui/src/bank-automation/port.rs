use erpx_client::wire::escape;
use erpx_client::Transport;
use serde_json::Value;

use super::collections::collection_page_of;
use super::{
    Access, CollectionPage, FinanceError, HttpFinancePort, access_of_body, context_user_id,
    data_of, fixed_nonce_key, opt_str, req_minor, req_text, signed_money_ok, tax_rows,
    valid_date,
};


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankCsvMapping {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAutomationTxn {
    pub id: String,
    pub external_id: String,
    pub description: String,
    pub transaction_date: String,
    pub amount_minor: i64,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankCashLine {
    pub id: String,
    pub description: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
    pub journal_id: String,
    pub journal_number: String,
    pub currency: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchSuggestion {
    pub bank_transaction_ids: Vec<String>,
    pub journal_line_ids: Vec<String>,
    pub confidence: String,
    pub amount: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroupBank {
    pub id: String,
    pub external_id: String,
    pub transaction_date: String,
    pub amount_minor: i64,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroupLine {
    pub id: String,
    pub journal_id: String,
    pub entry_date: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroup {
    pub id: String,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub proposed_by: String,
    pub reason: Option<String>,
    pub banks: Vec<BankMatchGroupBank>,
    pub lines: Vec<BankMatchGroupLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAutomationWorkspace {
    pub mappings: Vec<BankCsvMapping>,
    pub groups: Vec<BankMatchGroup>,
    pub suggestions: Vec<BankMatchSuggestion>,
    pub rows: Vec<BankAutomationTxn>,
    pub targets: Vec<BankCashLine>,
    pub suggestion_targets: Vec<BankCashLine>,
    pub bank_page: CollectionPage,
    pub cash_page: CollectionPage,
    pub group_page: CollectionPage,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankCsvMappingInput {
    pub name: String,
    pub external_id: String,
    pub transaction_date: String,
    pub description: Option<String>,
    pub amount: String,
    pub currency: Option<String>,
    pub date_format: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedBankCsvMapping {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankCsvImportInput {
    pub mapping_id: String,
    pub bank_account_id: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    pub csv: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedBankCsv {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub rows: i64,
    pub imported: i64,
    pub opening_minor: i64,
    pub closing_minor: i64,
    pub file_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankStatementRowInput {
    pub external_id: String,
    pub transaction_date: String,
    pub description: Option<String>,
    pub amount: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankStatementImportInput {
    pub bank_account: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    pub rows: Vec<BankStatementRowInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedBankStatement {
    pub id: String,
    pub status: String,
    pub imported: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroupInput {
    pub bank_transaction_ids: Vec<String>,
    pub journal_line_ids: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedBankMatchGroup {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedBankMatchGroup {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankMatchGroupContext {
    Drawer,
    FullPage,
}

impl BankMatchGroupContext {
    pub fn destination(self) -> Option<&'static str> {
        match self {
            Self::Drawer => None,
            Self::FullPage => Some("finance/cash"),
        }
    }
}

pub fn bank_match_group_record_section(
    section: Option<&str>,
) -> Result<&'static str, FinanceError> {
    match section {
        None | Some("overview") => Ok("overview"),
        _ => Err(FinanceError::NotFound),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroupRecordData {
    pub group: BankMatchGroup,
    pub access: Access,
    pub viewer_id: Option<String>,
}

impl BankMatchGroupRecordData {
    pub fn can_read(&self) -> bool {
        self.access.read
    }

    pub fn can_write(&self) -> bool {
        self.access.write
    }

    pub fn can_decide(&self, action: &str, viewer_id: Option<&str>) -> bool {
        match action {
            "confirm" | "reject" => {
                self.access.approve
                    && self.group.status == "proposed"
                    && viewer_id.is_some_and(|viewer| viewer != self.group.proposed_by)
            }
            "reverse" => self.access.approve && self.group.status == "matched",
            _ => false,
        }
    }
}

pub fn bank_match_group_record_of(
    workspace: &BankAutomationWorkspace,
    id: &str,
) -> Result<BankMatchGroupRecordData, FinanceError> {
    if !workspace.access.read {
        return Err(FinanceError::Forbidden(
            "Your role cannot view bank match data.".into(),
        ));
    }
    let id = id.trim();
    if id.is_empty() {
        return Err(FinanceError::Invalid(
            "bank match group id is required".into(),
        ));
    }
    let mut found = workspace.groups.iter().filter(|group| group.id == id);
    let group = match (found.next(), found.next()) {
        (None, _) => return Err(FinanceError::NotFound),
        (Some(_), Some(_)) => {
            return Err(FinanceError::Unavailable(
                "duplicate bank match group record".into(),
            ))
        }
        (Some(group), None) => group,
    };
    Ok(BankMatchGroupRecordData {
        group: group.clone(),
        access: workspace.access.clone(),
        viewer_id: workspace.viewer_id.clone(),
    })
}


fn bank_csv_mapping_of(row: &Value) -> Option<BankCsvMapping> {
    Some(BankCsvMapping {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
    })
}

fn bank_automation_txn_of(row: &Value) -> Option<BankAutomationTxn> {
    Some(BankAutomationTxn {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        external_id: req_text(row, "external_id")?,
        description: opt_str(row, "description")?,
        transaction_date: req_text(row, "transaction_date")
            .filter(|value| valid_date(value))?,
        amount_minor: req_minor(row, "amount_minor")?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
    })
}

fn bank_cash_line_of(row: &Value) -> Option<BankCashLine> {
    Some(BankCashLine {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        description: opt_str(row, "description")?,
        debit_minor: req_minor(row, "debit_minor").filter(|value| *value >= 0)?,
        credit_minor: req_minor(row, "credit_minor").filter(|value| *value >= 0)?,
        journal_id: req_text(row, "journal_id")
            .filter(|value| !value.is_empty())?,
        journal_number: req_text(row, "journal_number")?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        entry_date: req_text(row, "entry_date").filter(|value| valid_date(value))?,
    })
}

fn bank_match_suggestion_of(row: &Value) -> Option<BankMatchSuggestion> {
    let confidence = req_text(row, "confidence")?;
    if !matches!(confidence.as_str(), "amount_date" | "same_day_total" | "needs_review") {
        return None;
    }
    let texts = |key: &str| -> Option<Vec<String>> {
        let items = row.get(key)?.as_array()?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            out.push(item.as_str().filter(|value| !value.is_empty())?.to_owned());
        }
        Some(out)
    };
    Some(BankMatchSuggestion {
        bank_transaction_ids: texts("bankTransactionIds")?,
        journal_line_ids: texts("journalLineIds")?,
        confidence,
        amount: req_text(row, "amount").filter(|value| signed_money_ok(value))?,
    })
}

fn bank_match_group_of(row: &Value) -> Option<BankMatchGroup> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "proposed" | "matched" | "reversed" | "rejected") {
        return None;
    }
    let explanation_text = req_text(row, "explanation_json")?;
    let explanation: Value = serde_json::from_str(&explanation_text).ok()?;
    let reason = explanation
        .get("input")
        .and_then(|input| input.get("reason"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let source = explanation.get("source");
    let banks = match source.and_then(|value| value.get("banks")) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(BankMatchGroupBank {
                    id: req_text(item, "id").filter(|value| !value.is_empty())?,
                    external_id: req_text(item, "external_id")?,
                    transaction_date: req_text(item, "transaction_date")
                        .filter(|value| valid_date(value))?,
                    amount_minor: req_minor(item, "amount_minor")?,
                    currency: req_text(item, "currency")
                        .filter(|value| value.chars().count() == 3)?,
                });
            }
            out
        }
        Some(_) => return None,
    };
    let lines = match source.and_then(|value| value.get("lines")) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(BankMatchGroupLine {
                    id: req_text(item, "id").filter(|value| !value.is_empty())?,
                    journal_id: req_text(item, "journal_id")
                        .filter(|value| !value.is_empty())?,
                    entry_date: req_text(item, "entry_date")
                        .filter(|value| valid_date(value))?,
                    debit_minor: req_minor(item, "debit_minor")
                        .filter(|value| *value >= 0)?,
                    credit_minor: req_minor(item, "credit_minor")
                        .filter(|value| *value >= 0)?,
                });
            }
            out
        }
        Some(_) => return None,
    };
    Some(BankMatchGroup {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        proposed_by: req_text(row, "proposed_by")
            .filter(|value| !value.is_empty())?,
        reason,
        banks,
        lines,
    })
}

fn bank_automation_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
) -> Result<BankAutomationWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed bank automation workspace".into());
    let pages = data.get("pages").ok_or_else(malformed)?;
    Ok(BankAutomationWorkspace {
        mappings: tax_rows(data, "mappings", bank_csv_mapping_of).ok_or_else(malformed)?,
        groups: tax_rows(data, "groups", bank_match_group_of).ok_or_else(malformed)?,
        suggestions: tax_rows(data, "suggestions", bank_match_suggestion_of)
            .ok_or_else(malformed)?,
        rows: tax_rows(data, "rows", bank_automation_txn_of).ok_or_else(malformed)?,
        targets: tax_rows(data, "targets", bank_cash_line_of).ok_or_else(malformed)?,
        suggestion_targets: tax_rows(data, "suggestionTargets", bank_cash_line_of)
            .ok_or_else(malformed)?,
        bank_page: collection_page_of(pages.get("bank").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        cash_page: collection_page_of(pages.get("cash").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        group_page: collection_page_of(pages.get("groups").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        access,
        viewer_id,
    })
}

fn created_bank_csv_mapping_of(data: &Value) -> Result<CreatedBankCsvMapping, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created bank CSV mapping".into());
    Ok(CreatedBankCsvMapping {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    })
}

fn imported_bank_csv_of(data: &Value) -> Result<ImportedBankCsv, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed imported bank CSV".into());
    let imported = ImportedBankCsv {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        rows: req_minor(data, "rows")
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
        imported: req_minor(data, "imported")
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
        opening_minor: req_minor(data, "openingMinor").ok_or_else(malformed)?,
        closing_minor: req_minor(data, "closingMinor").ok_or_else(malformed)?,
        file_hash: req_text(data, "fileHash")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    if imported.status != "imported" || imported.imported > imported.rows {
        return Err(malformed());
    }
    Ok(imported)
}

fn imported_bank_statement_of(
    data: &Value,
    key: &str,
    expected_rows: i64,
) -> Result<ImportedBankStatement, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed imported bank statement".into());
    let imported = ImportedBankStatement {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        imported: req_minor(data, "imported").ok_or_else(malformed)?,
    };
    if imported.status != "imported"
        || imported.id != format!("statement-{key}")
        || imported.imported != expected_rows
    {
        return Err(malformed());
    }
    Ok(imported)
}

fn proposed_bank_match_group_of(data: &Value) -> Result<ProposedBankMatchGroup, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed proposed bank match group".into());
    let proposed = ProposedBankMatchGroup {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if proposed.status != "proposed" {
        return Err(malformed());
    }
    Ok(proposed)
}

fn decided_bank_match_group_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    action: &str,
) -> Result<DecidedBankMatchGroup, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed bank match decision".into());
    let decided = DecidedBankMatchGroup {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = match action {
        "confirm" => "matched",
        "reverse" => "reversed",
        _ => "rejected",
    };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}


fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}


pub fn validate_bank_csv_mapping(input: &BankCsvMappingInput) -> Result<(), String> {
    if !(1..=160).contains(&utf16_len(input.name.trim())) {
        return Err("Give the mapping a name of at most 160 characters.".into());
    }
    if input.external_id.trim().is_empty()
        || input.transaction_date.trim().is_empty()
        || input.amount.trim().is_empty()
    {
        return Err("Name the reference, date and amount columns.".into());
    }
    match input.date_format.as_deref() {
        None | Some("YYYY-MM-DD") | Some("DD/MM/YYYY") => Ok(()),
        Some(_) => Err("Choose a supported date format.".into()),
    }
}

pub fn bank_csv_mapping_body(input: &BankCsvMappingInput) -> Result<String, String> {
    validate_bank_csv_mapping(input)?;
    let mut columns = serde_json::json!({
        "externalId": input.external_id.trim(),
        "transactionDate": input.transaction_date.trim(),
        "amount": input.amount.trim(),
    });
    if let Some(text) = &input.description {
        if !text.trim().is_empty() {
            columns["description"] = Value::String(text.trim().to_owned());
        }
    }
    if let Some(text) = &input.currency {
        if !text.trim().is_empty() {
            columns["currency"] = Value::String(text.trim().to_owned());
        }
    }
    let mut body = serde_json::json!({
        "name": input.name.trim(),
        "columns": columns,
    });
    if let Some(format) = &input.date_format {
        body["dateFormat"] = Value::String(format.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn validate_bank_csv_import(input: &BankCsvImportInput) -> Result<(), String> {
    if input.mapping_id.trim().is_empty() {
        return Err("Choose a saved mapping.".into());
    }
    if input.bank_account_id.trim().is_empty() {
        return Err("Choose a bank account.".into());
    }
    if !(1..=100).contains(&utf16_len(input.statement_number.trim())) {
        return Err("Give the statement a reference of at most 100 characters.".into());
    }
    if !valid_date(input.statement_date.trim()) {
        return Err("Choose a valid statement date.".into());
    }
    if !signed_money_ok(&input.opening) || !signed_money_ok(&input.closing) {
        return Err("Opening and closing balances must be amounts.".into());
    }
    if input.csv.trim().is_empty() || utf16_len(&input.csv) > 5_000_000 {
        return Err("Paste the CSV text, at most 5,000,000 characters.".into());
    }
    Ok(())
}

pub fn bank_csv_import_body(input: &BankCsvImportInput) -> Result<String, String> {
    validate_bank_csv_import(input)?;
    Ok(serde_json::json!({
        "mappingId": input.mapping_id.trim(),
        "bankAccountId": input.bank_account_id.trim(),
        "statementNumber": input.statement_number.trim(),
        "statementDate": input.statement_date.trim(),
        "opening": input.opening.trim(),
        "closing": input.closing.trim(),
        "csv": input.csv.clone(),
    })
    .to_string())
}

pub fn validate_bank_statement_import(input: &BankStatementImportInput) -> Result<(), String> {
    if input.bank_account.trim().is_empty() || utf16_len(input.bank_account.trim()) > 200 {
        return Err("Choose a bank ledger account.".into());
    }
    if !(1..=100).contains(&utf16_len(input.statement_number.trim())) {
        return Err("Give the statement a number of at most 100 characters.".into());
    }
    if !valid_date(input.statement_date.trim()) {
        return Err("Choose a valid statement date.".into());
    }
    if !signed_money_ok(&input.opening) || !signed_money_ok(&input.closing) {
        return Err("Opening and closing balances must be amounts.".into());
    }
    if !(1..=500).contains(&input.rows.len()) {
        return Err("Import at least one and at most 500 statement rows.".into());
    }
    for row in &input.rows {
        if row.external_id.trim().is_empty() || utf16_len(row.external_id.trim()) > 300 {
            return Err("Each row needs a bank reference of at most 300 characters.".into());
        }
        if !valid_date(row.transaction_date.trim()) {
            return Err("Each row needs a valid transaction date.".into());
        }
        if !signed_money_ok(&row.amount) {
            return Err("Each row amount must be a signed amount.".into());
        }
        if row.currency.trim().len() != 3 {
            return Err("Each row needs the account currency.".into());
        }
        if let Some(description) = row.description.as_deref() {
            if utf16_len(description) > 2000 {
                return Err("Each row description is too long.".into());
            }
        }
    }
    Ok(())
}

pub fn bank_statement_import_body(input: &BankStatementImportInput) -> Result<String, String> {
    validate_bank_statement_import(input)?;
    let rows: Vec<Value> = input
        .rows
        .iter()
        .map(|row| {
            let mut value = serde_json::json!({
                "externalId": row.external_id.trim(),
                "transactionDate": row.transaction_date.trim(),
                "amount": row.amount.trim(),
                "currency": row.currency.trim(),
            });
            if let Some(description) = row
                .description
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                value["description"] = Value::String(description.to_owned());
            }
            value
        })
        .collect();
    Ok(serde_json::json!({
        "bankAccount": input.bank_account.trim(),
        "statementNumber": input.statement_number.trim(),
        "statementDate": input.statement_date.trim(),
        "opening": input.opening.trim(),
        "closing": input.closing.trim(),
        "sourceHash": "server-computed",
        "rows": rows,
    })
    .to_string())
}

fn bank_match_ids_ok(ids: &[String]) -> bool {
    (1..=100).contains(&ids.len())
        && ids.iter().all(|id| !id.trim().is_empty())
        && ids.iter().collect::<std::collections::BTreeSet<_>>().len() == ids.len()
}

pub fn validate_bank_match_group(input: &BankMatchGroupInput) -> Result<(), String> {
    if !bank_match_ids_ok(&input.bank_transaction_ids) {
        return Err("Choose at least one bank movement, without duplicates.".into());
    }
    if !bank_match_ids_ok(&input.journal_line_ids) {
        return Err("Choose at least one posted cash line, without duplicates.".into());
    }
    if !(3..=2000).contains(&utf16_len(input.reason.trim())) {
        return Err("Give evidence of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn bank_match_group_body(input: &BankMatchGroupInput) -> Result<String, String> {
    validate_bank_match_group(input)?;
    Ok(serde_json::json!({
        "bankTransactionIds": input.bank_transaction_ids,
        "journalLineIds": input.journal_line_ids,
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn validate_bank_match_decision(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the match group, then review it again.".into());
    }
    if !(3..=2000).contains(&utf16_len(reason.trim())) {
        return Err("Give a review reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn bank_match_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_bank_match_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn bank_csv_mapping_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-bank-csv-mapping", nonce)
}

pub fn bank_csv_import_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-bank-csv-import", nonce)
}

pub fn bank_statement_import_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-bank-import", nonce)
}

pub fn bank_match_propose_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-bank-match-propose", nonce)
}

pub fn bank_match_decide_key(action: &str, nonce: &str) -> Option<String> {
    match action {
        "confirm" => fixed_nonce_key("finance-bank-match-confirm", nonce),
        "reverse" => fixed_nonce_key("finance-bank-match-reverse", nonce),
        "reject" => fixed_nonce_key("finance-bank-match-reject", nonce),
        _ => None,
    }
}


impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn bank_automation_workspace_data(
        &self,
        chart: Option<&str>,
        q: Option<&str>,
        cash_query: Option<&str>,
        bank_cursor: Option<&str>,
        cash_cursor: Option<&str>,
        group_cursor: Option<&str>,
    ) -> Result<BankAutomationWorkspace, FinanceError> {
        let mut query: Vec<String> = Vec::new();
        let push = |query: &mut Vec<String>, name: &str, value: Option<&str>| {
            if let Some(value) = value {
                let value = value.trim();
                if !value.is_empty() {
                    query.push(format!("{name}={}", escape(value)));
                }
            }
        };
        push(&mut query, "chart", chart);
        push(&mut query, "q", q);
        push(&mut query, "cashQuery", cash_query);
        push(&mut query, "bankCursor", bank_cursor);
        push(&mut query, "cashCursor", cash_cursor);
        push(&mut query, "groupCursor", group_cursor);
        let suffix = if query.is_empty() {
            "/bank-match-groups".to_owned()
        } else {
            format!("/bank-match-groups?{}", query.join("&"))
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        bank_automation_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    pub(super) fn create_bank_csv_mapping_record(
        &self,
        input: &BankCsvMappingInput,
        key: &str,
    ) -> Result<CreatedBankCsvMapping, FinanceError> {
        let body = bank_csv_mapping_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/bank-csv-mappings", &body, key)?;
        created_bank_csv_mapping_of(&data_of(&reply.body)?)
    }

    pub(super) fn import_bank_csv_record(
        &self,
        input: &BankCsvImportInput,
        key: &str,
    ) -> Result<ImportedBankCsv, FinanceError> {
        let body = bank_csv_import_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/bank-csv-imports", &body, key)?;
        imported_bank_csv_of(&data_of(&reply.body)?)
    }

    pub(super) fn import_bank_statement_record(
        &self,
        input: &BankStatementImportInput,
        key: &str,
    ) -> Result<ImportedBankStatement, FinanceError> {
        let body = bank_statement_import_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/bank/statements/generic-import", &body, key)?;
        imported_bank_statement_of(&data_of(&reply.body)?, key, input.rows.len() as i64)
    }

    pub(super) fn propose_bank_match_group_record(
        &self,
        input: &BankMatchGroupInput,
        key: &str,
    ) -> Result<ProposedBankMatchGroup, FinanceError> {
        let body = bank_match_group_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/bank-match-groups", &body, key)?;
        proposed_bank_match_group_of(&data_of(&reply.body)?)
    }

    pub(super) fn decide_bank_match_group_record(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedBankMatchGroup, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("bank match group id is required".into()));
        }
        let action = action.trim();
        if !matches!(action, "confirm" | "reverse" | "reject") {
            return Err(FinanceError::Invalid("unknown bank match action".into()));
        }
        let body = bank_match_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/bank-match-groups/{}/{}", escape(id), action);
        let reply = self.tax_post(&suffix, &body, key)?;
        decided_bank_match_group_of(&data_of(&reply.body)?, id, expected_version, action)
    }

    pub(super) fn bank_match_group_record(
        &self,
        id: &str,
    ) -> Result<BankMatchGroupRecordData, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "bank match group id is required".into(),
            ));
        }
        let mut cursor: Option<String> = None;
        let mut seen: Vec<String> = Vec::new();
        loop {
            let workspace = self.bank_automation_workspace_data(
                None,
                None,
                None,
                None,
                None,
                cursor.as_deref(),
            )?;
            match bank_match_group_record_of(&workspace, id) {
                Ok(record) => return Ok(record),
                Err(FinanceError::NotFound) => {}
                Err(error) => return Err(error),
            }
            let Some(next) = workspace.group_page.next_cursor else {
                return Err(FinanceError::NotFound);
            };
            if seen.contains(&next) {
                return Err(FinanceError::Unavailable(
                    "bank match group pagination did not advance".into(),
                ));
            }
            seen.push(next.clone());
            cursor = Some(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{FinancePort, Fut, Invoice, InvoicePage, Journal, JournalPage};
    use erpx_client::wire::valid_command_key;
    use erpx_client::{Transport, TransportResponse};

    struct Fake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    }

    impl Transport for Fake {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used here".into())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            self.seen
                .lock()
                .expect("lock")
                .push((url.to_owned(), body.to_owned(), key));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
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

    struct QueueFake {
        replies: std::sync::Arc<
            std::sync::Mutex<std::collections::VecDeque<Result<TransportResponse, String>>>,
        >,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for QueueFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            self.replies
                .lock()
                .expect("lock")
                .pop_front()
                .unwrap_or_else(|| Err("no reply queued".into()))
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn reply(body: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 200,
            body: body.to_owned(),
        })
    }

    fn get_port(
        replies: Vec<Result<TransportResponse, String>>,
    ) -> (
        HttpFinancePort<QueueFake>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            QueueFake {
                replies: std::sync::Arc::new(std::sync::Mutex::new(replies.into_iter().collect())),
                seen: seen.clone(),
            },
        );
        (port, seen)
    }

    struct SummaryOnly;

    impl FinancePort for SummaryOnly {
        fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
            Box::pin(async move {
                Ok(InvoicePage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
            Box::pin(async move {
                Ok(Some(Invoice {
                    id: id.to_owned(),
                    number: "INV-1".into(),
                    counterparty: "Acme".into(),
                    total_minor: 500,
                    currency: "THB".into(),
                    state: "draft".into(),
                    due_date: None,
                    outstanding_minor: None,
                }))
            })
        }

        fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
            Box::pin(async move {
                Ok(JournalPage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_journal<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Journal>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn bank_automation_workspace_body() -> String {
        let explanation = serde_json::json!({
            "input": {"bankTransactionIds": ["bt-1"], "journalLineIds": ["line-1"], "reason": "Reviewed amount and date"},
            "source": {
                "banks": [{"id": "bt-1", "version": 2, "currency": "THB", "bank_account": "acct-1", "amount_minor": 6000, "transaction_date": "2026-01-15", "match_status": "proposed", "external_id": "M1"}],
                "lines": [{"id": "line-1", "account_id": "acct-1", "debit_minor": 6000, "credit_minor": 0, "journal_id": "j-1", "currency": "THB", "status": "posted", "version": 1, "entry_date": "2026-01-15"}],
                "currency": "THB", "account": "acct-1", "hash": "abc"
            }
        })
        .to_string();
        serde_json::json!({
            "data": {
                "mappings": [{"id": "map-1", "name": "Kasikorn", "columns_json": "{}", "created_by": "user-1", "created_at": 1}],
                "groups": [{"id": "g-1", "company_id": "co-1", "currency": "THB", "status": "proposed", "source_hash": "abc", "explanation_json": explanation, "proposed_by": "user-1", "version": 1, "created_at": 1, "updated_at": 1}],
                "suggestions": [{"bankTransactionIds": ["bt-1"], "journalLineIds": ["line-1"], "confidence": "amount_date", "amount": "60.00"}],
                "rows": [{"id": "bt-1", "external_id": "M1", "description": "Transfer in", "transaction_date": "2026-01-15", "amount_minor": 6000, "currency": "THB", "match_status": "unmatched", "version": 2, "bank_account": "acct-1"}],
                "targets": [{"id": "line-1", "account_id": "acct-1", "description": "Transfer in", "debit_minor": 6000, "credit_minor": 0, "journal_id": "j-1", "journal_number": "JV-1", "currency": "THB", "entry_date": "2026-01-15"}],
                "suggestionTargets": [{"id": "line-1", "account_id": "acct-1", "description": "Transfer in", "debit_minor": 6000, "credit_minor": 0, "journal_id": "j-1", "journal_number": "JV-1", "currency": "THB", "entry_date": "2026-01-15"}],
                "pages": {
                    "bank": {"nextCursor": "bank-next", "previousCursor": null},
                    "cash": {"nextCursor": null, "previousCursor": null},
                    "groups": {"nextCursor": null, "previousCursor": "g-prev"}
                }
            },
            "context": {"permissions": ["finance.read", "finance.write", "finance.approve"], "userId": "user-9"}
        })
        .to_string()
    }

    #[test]
    fn bank_automation_workspace_parses_pages() {
        let (port, seen) = get_port(vec![reply(&bank_automation_workspace_body())]);
        let ws = run(port.get_bank_automation_workspace(
            Some("chart-1"),
            Some("transfer"),
            None,
            None,
            Some("cash-2"),
            None,
        ))
        .expect("workspace");
        assert_eq!(ws.mappings[0].name, "Kasikorn");
        assert_eq!(ws.groups[0].status, "proposed");
        assert_eq!(ws.groups[0].reason.as_deref(), Some("Reviewed amount and date"));
        assert_eq!(ws.groups[0].banks[0].external_id, "M1");
        assert_eq!(ws.groups[0].lines[0].debit_minor, 6000);
        assert_eq!(ws.suggestions[0].confidence, "amount_date");
        assert_eq!(ws.rows[0].amount_minor, 6000);
        assert_eq!(ws.targets[0].journal_number, "JV-1");
        assert_eq!(ws.bank_page.next_cursor.as_deref(), Some("bank-next"));
        assert_eq!(ws.group_page.previous_cursor.as_deref(), Some("g-prev"));
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        assert!(ws.access.approve);
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with(
            "/finance/bank-match-groups?chart=chart-1&q=transfer&cashCursor=cash-2"
        ));
    }

    #[test]
    fn bank_match_group_record_section_and_contexts() {
        assert_eq!(
            bank_match_group_record_section(None).expect("default"),
            "overview"
        );
        assert_eq!(
            bank_match_group_record_section(Some("overview")).expect("overview"),
            "overview"
        );
        assert_eq!(
            bank_match_group_record_section(Some("history")).expect_err("unknown section"),
            FinanceError::NotFound
        );
        assert_eq!(BankMatchGroupContext::Drawer.destination(), None);
        assert_eq!(
            BankMatchGroupContext::FullPage.destination(),
            Some("finance/cash")
        );
    }

    #[test]
    fn bank_match_group_record_found_tenant_and_permission() {
        let (port, _) = get_port(vec![reply(&bank_automation_workspace_body())]);
        let workspace = run(port.get_bank_automation_workspace(
            None, None, None, None, None, None,
        ))
        .expect("workspace");
        let record = bank_match_group_record_of(&workspace, "g-1").expect("record");
        assert_eq!(record.group.id, "g-1");
        assert_eq!(record.group.proposed_by, "user-1");
        assert_eq!(record.viewer_id.as_deref(), Some("user-9"));
        assert!(record.can_read() && record.can_write());
        assert!(record.can_decide("confirm", Some("user-9")));
        assert!(record.can_decide("reject", Some("user-9")));
        assert!(!record.can_decide("confirm", Some("user-1")));
        assert!(!record.can_decide("confirm", None));
        assert!(!record.can_decide("reverse", Some("user-9")));
        assert!(!record.can_decide("bogus", Some("user-9")));
        assert_eq!(
            bank_match_group_record_of(&workspace, "g-404").expect_err("missing"),
            FinanceError::NotFound
        );
        assert!(matches!(
            bank_match_group_record_of(&workspace, "  ").expect_err("blank"),
            FinanceError::Invalid(_)
        ));
        let mut denied = workspace.clone();
        denied.access.read = false;
        assert!(matches!(
            bank_match_group_record_of(&denied, "g-1").expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        let mut no_approve = workspace.clone();
        no_approve.access.approve = false;
        let record = bank_match_group_record_of(&no_approve, "g-1").expect("record");
        assert!(!record.can_decide("confirm", Some("user-9")));
        let mut matched = workspace.clone();
        matched.groups[0].status = "matched".to_owned();
        let record = bank_match_group_record_of(&matched, "g-1").expect("record");
        assert!(record.can_decide("reverse", Some("user-1")));
        assert!(!record.can_decide("confirm", Some("user-9")));
        let mut duplicate = workspace.clone();
        let existing = duplicate.groups[0].clone();
        duplicate.groups.push(existing);
        assert!(matches!(
            bank_match_group_record_of(&duplicate, "g-1").expect_err("duplicate"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn bank_match_group_record_reads_through_port_and_default_fails() {
        let (port, seen) = get_port(vec![reply(&bank_automation_workspace_body())]);
        let record = run(port.get_bank_match_group_record("g-1")).expect("record");
        assert_eq!(record.group.id, "g-1");
        assert_eq!(
            seen.lock().expect("lock")[0].ends_with("/finance/bank-match-groups"),
            true
        );
        let (port, _) = get_port(vec![reply(&bank_automation_workspace_body())]);
        assert_eq!(
            run(port.get_bank_match_group_record("g-404")).expect_err("missing"),
            FinanceError::NotFound
        );
        let (port, _) = get_port(vec![reply(&bank_automation_workspace_body())]);
        assert!(matches!(
            run(port.get_bank_match_group_record("")).expect_err("empty id"),
            FinanceError::Invalid(_)
        ));
        let error = run(SummaryOnly.get_bank_match_group_record("g-1"))
            .expect_err("default must fail");
        assert!(matches!(error, FinanceError::Unavailable(_)));
    }

    fn bank_automation_page_body(group_id: &str, next: Option<&str>) -> String {
        let mut body: Value =
            serde_json::from_str(&bank_automation_workspace_body()).expect("fixture");
        body["data"]["groups"][0]["id"] = Value::String(group_id.to_owned());
        body["data"]["pages"]["groups"]["nextCursor"] = match next {
            Some(next) => Value::String(next.to_owned()),
            None => Value::Null,
        };
        body.to_string()
    }

    fn bank_automation_denied_page_body(group_id: &str) -> String {
        let mut body: Value =
            serde_json::from_str(&bank_automation_page_body(group_id, None)).expect("fixture");
        body["context"]["permissions"] = serde_json::json!(["finance.write", "finance.approve"]);
        body.to_string()
    }

    #[test]
    fn bank_match_group_record_walks_group_pages() {
        let (port, seen) = get_port(vec![
            reply(&bank_automation_page_body("g-other", Some("g-next"))),
            reply(&bank_automation_page_body("g-1", None)),
        ]);
        let record = run(port.get_bank_match_group_record("g-1")).expect("record");
        assert_eq!(record.group.id, "g-1");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 2);
        assert!(calls[1].ends_with("/finance/bank-match-groups?groupCursor=g-next"));
    }

    #[test]
    fn bank_match_group_record_page_exhaustion_loop_and_denial() {
        let (port, _) = get_port(vec![
            reply(&bank_automation_page_body("g-other", Some("g-next"))),
            reply(&bank_automation_page_body("g-second", None)),
        ]);
        assert_eq!(
            run(port.get_bank_match_group_record("g-404")).expect_err("exhausted"),
            FinanceError::NotFound
        );
        let (port, _) = get_port(vec![
            reply(&bank_automation_page_body("g-other", Some("g-loop"))),
            reply(&bank_automation_page_body("g-second", Some("g-loop"))),
        ]);
        assert!(matches!(
            run(port.get_bank_match_group_record("g-404")).expect_err("looping"),
            FinanceError::Unavailable(_)
        ));
        let (port, _) = get_port(vec![
            reply(&bank_automation_page_body("g-other", Some("g-next"))),
            reply(&bank_automation_denied_page_body("g-1")),
        ]);
        assert!(matches!(
            run(port.get_bank_match_group_record("g-1")).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
    }

    #[test]
    fn bank_automation_bodies_and_keys_are_exact() {
        let mapping = BankCsvMappingInput {
            name: " Kasikorn ".to_owned(),
            external_id: " Ref ".to_owned(),
            transaction_date: "Date".to_owned(),
            description: None,
            amount: "Amount".to_owned(),
            currency: None,
            date_format: None,
        };
        assert_eq!(
            bank_csv_mapping_body(&mapping).expect("body"),
            r#"{"columns":{"amount":"Amount","externalId":"Ref","transactionDate":"Date"},"name":"Kasikorn"}"#
        );
        let mut bad = mapping.clone();
        bad.date_format = Some("MM-DD-YYYY".to_owned());
        assert!(bank_csv_mapping_body(&bad).is_err());
        let import = BankCsvImportInput {
            mapping_id: "map-1".to_owned(),
            bank_account_id: "acct-1".to_owned(),
            statement_number: " ST-001 ".to_owned(),
            statement_date: "2026-01-31".to_owned(),
            opening: "100.00".to_owned(),
            closing: "160.00".to_owned(),
            csv: "Ref,Date,Amount\nM1,2026-01-15,60.00\n".to_owned(),
        };
        assert_eq!(
            bank_csv_import_body(&import).expect("body"),
            "{\"bankAccountId\":\"acct-1\",\"closing\":\"160.00\",\"csv\":\"Ref,Date,Amount\\nM1,2026-01-15,60.00\\n\",\"mappingId\":\"map-1\",\"opening\":\"100.00\",\"statementDate\":\"2026-01-31\",\"statementNumber\":\"ST-001\"}"
        );
        let mut bad_import = import.clone();
        bad_import.opening = "soon".to_owned();
        assert!(bank_csv_import_body(&bad_import).is_err());
        let group = BankMatchGroupInput {
            bank_transaction_ids: vec!["bt-1".to_owned()],
            journal_line_ids: vec!["line-1".to_owned()],
            reason: " Reviewed amount and date ".to_owned(),
        };
        assert_eq!(
            bank_match_group_body(&group).expect("body"),
            r#"{"bankTransactionIds":["bt-1"],"journalLineIds":["line-1"],"reason":"Reviewed amount and date"}"#
        );
        let mut dup = group.clone();
        dup.bank_transaction_ids = vec!["bt-1".to_owned(), "bt-1".to_owned()];
        assert!(bank_match_group_body(&dup).is_err());
        assert_eq!(
            bank_match_decision_body(1, "  Amount checked  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Amount checked"}"#
        );
        assert!(bank_match_decision_body(1, "no").is_err());
        assert!(bank_match_decision_body(0, "Amount checked").is_err());
        for key in [
            bank_csv_mapping_key("0123456789abcdef0123456789abcdef"),
            bank_csv_import_key("0123456789abcdef0123456789abcdef"),
            bank_match_propose_key("0123456789abcdef0123456789abcdef"),
            bank_match_decide_key("confirm", "0123456789abcdef0123456789abcdef"),
            bank_match_decide_key("reverse", "0123456789abcdef0123456789abcdef"),
            bank_match_decide_key("reject", "0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(bank_match_decide_key("bogus", "0123456789abcdef0123456789abcdef"), None);
        assert_eq!(bank_csv_mapping_key("short"), None);
    }

    #[test]
    fn bank_automation_commands_post_exact_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"map-9"},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let mapping = BankCsvMappingInput {
            name: "Kasikorn".to_owned(),
            external_id: "Ref".to_owned(),
            transaction_date: "Date".to_owned(),
            description: None,
            amount: "Amount".to_owned(),
            currency: None,
            date_format: None,
        };
        let key = bank_csv_mapping_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_bank_csv_mapping(&mapping, &key)).expect("created");
        assert_eq!(created.id, "map-9");
        {
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/bank-csv-mappings"));
            assert_eq!(calls[0].2, key);
        }
        let import_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"stmt-1","status":"imported","version":1,"rows":2,"imported":2,"openingMinor":10000,"closingMinor":16000,"fileHash":"abc"},"context":{}}"#.to_owned(),
                seen: import_seen.clone(),
            },
        );
        let import = BankCsvImportInput {
            mapping_id: "map-1".to_owned(),
            bank_account_id: "acct-1".to_owned(),
            statement_number: "ST-001".to_owned(),
            statement_date: "2026-01-31".to_owned(),
            opening: "100.00".to_owned(),
            closing: "160.00".to_owned(),
            csv: "Ref,Date,Amount\nM1,2026-01-15,60.00\n".to_owned(),
        };
        let key = bank_csv_import_key("0123456789abcdef0123456789abcdef").expect("key");
        let imported = run(port.import_bank_csv(&import, &key)).expect("imported");
        assert_eq!(imported.imported, 2);
        assert_eq!(imported.opening_minor, 10000);
        {
            let calls = import_seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/bank-csv-imports"));
        }
        let propose_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"g-9","status":"proposed","version":1},"context":{}}"#.to_owned(),
                seen: propose_seen.clone(),
            },
        );
        let group = BankMatchGroupInput {
            bank_transaction_ids: vec!["bt-1".to_owned()],
            journal_line_ids: vec!["line-1".to_owned()],
            reason: "Reviewed amount and date".to_owned(),
        };
        let key = bank_match_propose_key("0123456789abcdef0123456789abcdef").expect("key");
        let proposed = run(port.propose_bank_match_group(&group, &key)).expect("proposed");
        assert_eq!(proposed.id, "g-9");
        {
            let calls = propose_seen.lock().expect("lock");
            assert!(calls[0].0.ends_with("/finance/bank-match-groups"));
        }
        let decide_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"g-9","status":"matched","version":2},"context":{}}"#.to_owned(),
                seen: decide_seen.clone(),
            },
        );
        let key = bank_match_decide_key("confirm", "0123456789abcdef0123456789abcdef").expect("key");
        let decided = run(port.decide_bank_match_group("g-9", "confirm", 1, "Amount checked", &key))
            .expect("decided");
        assert_eq!(decided.status, "matched");
        {
            let calls = decide_seen.lock().expect("lock");
            assert!(calls[0].0.ends_with("/finance/bank-match-groups/g-9/confirm"));
        }
        let bad_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"g-9","status":"matched","version":7},"context":{}}"#.to_owned(),
                seen: bad_seen.clone(),
            },
        );
        let err = run(port.decide_bank_match_group("g-9", "confirm", 1, "Amount checked", &key))
            .expect_err("mismatch");
        assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    }

    #[test]
    fn bank_statement_import_body_is_strict_wire_shape() {
        let input = BankStatementImportInput {
            bank_account: " acct-1 ".into(),
            statement_number: " S-1 ".into(),
            statement_date: "2026-01-31".into(),
            opening: "100.00".into(),
            closing: "90.00".into(),
            rows: vec![
                BankStatementRowInput {
                    external_id: " EXT-1 ".into(),
                    transaction_date: "2026-01-15".into(),
                    description: Some(" Fee ".into()),
                    amount: "-10.00".into(),
                    currency: "THB".into(),
                },
                BankStatementRowInput {
                    external_id: "EXT-2".into(),
                    transaction_date: "2026-01-16".into(),
                    description: None,
                    amount: "0.00".into(),
                    currency: "THB".into(),
                },
            ],
        };
        let body = bank_statement_import_body(&input).expect("body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "bankAccount": "acct-1",
                "statementNumber": "S-1",
                "statementDate": "2026-01-31",
                "opening": "100.00",
                "closing": "90.00",
                "sourceHash": "server-computed",
                "rows": [
                    {"externalId": "EXT-1", "transactionDate": "2026-01-15", "amount": "-10.00", "currency": "THB", "description": "Fee"},
                    {"externalId": "EXT-2", "transactionDate": "2026-01-16", "amount": "0.00", "currency": "THB"},
                ],
            })
        );
        let mut bad = input.clone();
        bad.rows.clear();
        assert!(bank_statement_import_body(&bad).is_err());
        let mut bad = input.clone();
        bad.rows[0].currency = "TH".into();
        assert!(bank_statement_import_body(&bad).is_err());
        let mut bad = input;
        bad.opening = "soon".into();
        assert!(bank_statement_import_body(&bad).is_err());
    }

    #[test]
    fn bank_statement_import_key_uses_nonce_shape() {
        assert!(bank_statement_import_key("0123456789abcdef0123456789abcdef").is_some());
        assert!(bank_statement_import_key("short").is_none());
        assert!(bank_statement_import_key("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz").is_none());
    }

    #[test]
    fn bank_statement_import_posts_generic_import_and_parses_receipt() {
        let key = bank_statement_import_key("0123456789abcdef0123456789abcdef").expect("key");
        let body = format!(
            r#"{{"data":{{"id":"statement-{key}","status":"imported","imported":2,"settlementPaymentId":null}},"context":{{}}}}"#
        );
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body,
                seen: seen.clone(),
            },
        );
        let input = BankStatementImportInput {
            bank_account: "acct-1".into(),
            statement_number: "S-1".into(),
            statement_date: "2026-01-31".into(),
            opening: "100.00".into(),
            closing: "90.00".into(),
            rows: vec![
                BankStatementRowInput {
                    external_id: "EXT-1".into(),
                    transaction_date: "2026-01-15".into(),
                    description: Some("Fee".into()),
                    amount: "-10.00".into(),
                    currency: "THB".into(),
                },
                BankStatementRowInput {
                    external_id: "EXT-2".into(),
                    transaction_date: "2026-01-16".into(),
                    description: None,
                    amount: "0.00".into(),
                    currency: "THB".into(),
                },
            ],
        };
        let imported = run(port.import_bank_statement(&input, &key)).expect("imported");
        assert_eq!(imported.id, format!("statement-{key}"));
        assert_eq!(imported.status, "imported");
        assert_eq!(imported.imported, 2);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0]
                .0
                .ends_with("/finance/bank/statements/generic-import"),
            "{}",
            calls[0].0
        );
        assert_eq!(calls[0].2, key);
    }
}
