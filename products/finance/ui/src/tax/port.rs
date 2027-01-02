use erpx_client::wire::{escape, text_of};
use erpx_client::{ContextIdentity, Transport};
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, STALE_SCOPE, access_of_body, context_user_id, data_of,
    opt_str, req_minor, req_text, valid_date,
};

use super::fixed_assets::fixed_nonce_key;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxProfile {
    pub statutory_chart_id: String,
    pub effective_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCandidate {
    pub id: String,
    pub version: i64,
    pub document_number: String,
    pub document_date: String,
    pub kind: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub accounting_date: String,
    pub party_name: String,
    pub source_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEvidence {
    pub legal_basis: String,
    pub tax_point_evidence: String,
    pub document_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEntry {
    pub id: String,
    pub source_type: String,
    pub source_id: String,
    pub source_version: i64,
    pub direction: String,
    pub document_date: String,
    pub accounting_date: String,
    pub tax_point_date: String,
    pub claim_month: String,
    pub document_reference: String,
    pub treatment: String,
    pub deductible_bps: i64,
    pub taxable_minor: i64,
    pub tax_minor: i64,
    pub deductible_minor: i64,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
    pub correction_id: Option<String>,
    pub replaces_entry_id: Option<String>,
    pub original_entry_id: Option<String>,
    pub evidence: TaxEvidence,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrection {
    pub id: String,
    pub root_entry_id: String,
    pub family_source_id: String,
    pub reason: String,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackage {
    pub id: String,
    pub filing_kind: String,
    pub filing_month: Option<String>,
    pub chart_id: Option<String>,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub approved_by: Option<String>,
    pub review_reason: Option<String>,
    pub filing_reference: Option<String>,
    pub export_hash: Option<String>,
    pub original_package_id: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxResultFacts {
    pub output_vat_minor: i64,
    pub input_vat_minor: i64,
    pub deductible_input_minor: i64,
    pub disallowed_input_minor: i64,
    pub net_minor: i64,
    pub payable_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxReconciliationRow {
    pub account_id: String,
    pub direction: String,
    pub code: String,
    pub name: String,
    pub ledger_minor: i64,
    pub register_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxReconciliation {
    pub rows: Vec<TaxReconciliationRow>,
    pub missing: i64,
    pub pending_corrections: i64,
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxWorkspace {
    pub chart_id: String,
    pub filing_month: String,
    pub profiles: Vec<TaxProfile>,
    pub entries: Vec<TaxEntry>,
    pub candidates: Vec<TaxCandidate>,
    pub packages: Vec<TaxPackage>,
    pub corrections: Vec<TaxCorrection>,
    pub reconciliation: Option<TaxReconciliation>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEntryDetail {
    pub entry: TaxEntry,
    pub history: Vec<TaxEntry>,
    pub current_id: Option<String>,
    pub current_source_version: Option<i64>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrectionEntry {
    pub previous: TaxEntry,
    pub replacement: TaxEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrectionDetail {
    pub correction: TaxCorrection,
    pub entries: Vec<TaxCorrectionEntry>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackageEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackageDetail {
    pub package: TaxPackage,
    pub result: TaxResultFacts,
    pub register: Vec<TaxEntry>,
    pub events: Vec<TaxPackageEvent>,
    pub current_register_matches: bool,
    pub pending_corrections: i64,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEntryPrepareInput {
    pub source_type: String,
    pub source_id: String,
    pub expected_source_version: i64,
    pub tax_point_date: String,
    pub claim_month: String,
    pub document_reference: String,
    pub treatment: String,
    pub deductible_bps: i64,
    pub legal_basis: String,
    pub tax_point_evidence: String,
    pub document_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrectionPrepareInput {
    pub expected_entry_version: i64,
    pub expected_source_version: i64,
    pub tax_point_date: String,
    pub claim_month: String,
    pub document_reference: String,
    pub treatment: String,
    pub deductible_bps: i64,
    pub legal_basis: String,
    pub tax_point_evidence: String,
    pub document_evidence: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackagePrepareInput {
    pub chart_id: String,
    pub filing_month: String,
    pub filing_kind: String,
    pub original_package_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxFilingInput {
    pub expected_version: i64,
    pub reason: String,
    pub filing_reference: String,
    pub filed_date: String,
    pub receipt_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTaxEntry {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub tax_minor: i64,
    pub deductible_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedTax {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTaxCorrection {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub entry_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTaxPackage {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: TaxResultFacts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedTaxPackage {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub filename: String,
    pub content: String,
    pub export_hash: String,
}

pub fn tax_month_ok(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && text[..4].bytes().all(|byte| byte.is_ascii_digit())
        && text[5..]
            .parse::<i64>()
            .is_ok_and(|value| (1..=12).contains(&value))
}

fn tax_profile_of(row: &Value) -> Option<TaxProfile> {
    Some(TaxProfile {
        statutory_chart_id: req_text(row, "statutory_chart_id")
            .filter(|value| !value.is_empty())?,
        effective_date: req_text(row, "effective_date")
            .filter(|value| valid_date(value))?,
    })
}

fn tax_candidate_of(row: &Value) -> Option<TaxCandidate> {
    let source_type = req_text(row, "source_type")?;
    if !matches!(
        source_type.as_str(),
        "invoice" | "commerce_return" | "billing_credit"
    ) {
        return None;
    }
    let document_number = req_text(row, "invoice_number")
        .or_else(|| req_text(row, "number"))
        .filter(|value| !value.is_empty())?;
    let document_date = req_text(row, "invoice_date")
        .or_else(|| req_text(row, "entry_date"))
        .or_else(|| req_text(row, "return_date"))
        .filter(|value| valid_date(value))?;
    Some(TaxCandidate {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        document_number,
        document_date,
        kind: req_text(row, "kind")?,
        subtotal_minor: req_minor(row, "subtotal_minor")?,
        tax_minor: req_minor(row, "tax_minor")?,
        accounting_date: req_text(row, "accounting_date")
            .filter(|value| valid_date(value))?,
        party_name: req_text(row, "party_name")?,
        source_type,
    })
}

fn tax_evidence_of(row: &Value) -> Option<TaxEvidence> {
    let raw = req_text(row, "evidence_json")?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    let facts = parsed.get("facts")?;
    Some(TaxEvidence {
        legal_basis: req_text(facts, "legalBasis")?,
        tax_point_evidence: req_text(facts, "taxPointEvidence")?,
        document_evidence: req_text(facts, "documentEvidence")?,
    })
}

fn tax_entry_of(row: &Value) -> Option<TaxEntry> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "prepared" | "approved" | "rejected") {
        return None;
    }
    let direction = req_text(row, "direction")?;
    if !matches!(direction.as_str(), "input" | "output") {
        return None;
    }
    let treatment = req_text(row, "treatment")?;
    if !matches!(
        treatment.as_str(),
        "standard" | "zero" | "exempt" | "disallowed" | "allocated"
    ) {
        return None;
    }
    let source_type = req_text(row, "source_type")?;
    if !matches!(
        source_type.as_str(),
        "invoice" | "commerce_return" | "billing_credit"
    ) {
        return None;
    }
    Some(TaxEntry {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        source_type,
        source_id: req_text(row, "source_id")?,
        source_version: req_minor(row, "source_version")
            .filter(|value| *value >= 1)?,
        direction,
        document_date: req_text(row, "document_date")
            .filter(|value| valid_date(value))?,
        accounting_date: req_text(row, "accounting_date")
            .filter(|value| valid_date(value))?,
        tax_point_date: req_text(row, "tax_point_date")
            .filter(|value| valid_date(value))?,
        claim_month: req_text(row, "claim_month")
            .filter(|value| tax_month_ok(value))?,
        document_reference: req_text(row, "document_reference")?,
        treatment,
        deductible_bps: req_minor(row, "deductible_bps")
            .filter(|value| (0..=10_000).contains(value))?,
        taxable_minor: req_minor(row, "taxable_minor")?,
        tax_minor: req_minor(row, "tax_minor")?,
        deductible_minor: req_minor(row, "deductible_minor")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
        correction_id: opt_str(row, "correction_id").filter(|value| !value.is_empty()),
        replaces_entry_id: opt_str(row, "replaces_entry_id")
            .filter(|value| !value.is_empty()),
        original_entry_id: opt_str(row, "original_entry_id")
            .filter(|value| !value.is_empty()),
        evidence: tax_evidence_of(row)?,
    })
}

fn tax_correction_of(row: &Value) -> Option<TaxCorrection> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "prepared" | "approved" | "rejected") {
        return None;
    }
    Some(TaxCorrection {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        root_entry_id: req_text(row, "root_entry_id")?,
        family_source_id: req_text(row, "family_source_id")?,
        reason: req_text(row, "reason")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
    })
}

fn tax_package_of(row: &Value) -> Option<TaxPackage> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "prepared"
            | "reviewed"
            | "approved_for_export"
            | "exported"
            | "filed"
            | "paid"
            | "superseded"
    ) {
        return None;
    }
    let filing_kind = req_text(row, "filing_kind")?;
    if !matches!(filing_kind.as_str(), "original" | "additional") {
        return None;
    }
    let reason = opt_str(row, "evidence_json")
        .and_then(|raw| {
            if raw.is_empty() {
                return None;
            }
            serde_json::from_str::<Value>(&raw).ok()
        })
        .and_then(|parsed| req_text(&parsed, "reason"))
        .filter(|value| !value.is_empty());
    Some(TaxPackage {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        filing_kind,
        filing_month: opt_str(row, "filing_month")
            .filter(|value| tax_month_ok(value)),
        chart_id: opt_str(row, "chart_id").filter(|value| !value.is_empty()),
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        approved_by: opt_str(row, "approved_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
        filing_reference: opt_str(row, "filing_reference")
            .filter(|value| !value.is_empty()),
        export_hash: opt_str(row, "export_hash").filter(|value| !value.is_empty()),
        original_package_id: opt_str(row, "original_package_id")
            .filter(|value| !value.is_empty()),
        reason,
    })
}

fn tax_result_facts_of(row: &Value) -> Option<TaxResultFacts> {
    Some(TaxResultFacts {
        output_vat_minor: req_minor(row, "outputVatMinor")?,
        input_vat_minor: req_minor(row, "inputVatMinor")?,
        deductible_input_minor: req_minor(row, "deductibleInputMinor")?,
        disallowed_input_minor: req_minor(row, "disallowedInputMinor")?,
        net_minor: req_minor(row, "netMinor")?,
        payable_minor: req_minor(row, "payableMinor")?,
        credit_minor: req_minor(row, "creditMinor")?,
    })
}

fn tax_reconciliation_of(row: &Value) -> Option<TaxReconciliation> {
    let rows_raw = row.get("rows")?.as_array()?;
    let mut rows = Vec::new();
    for item in rows_raw {
        rows.push(TaxReconciliationRow {
            account_id: req_text(item, "id")?,
            direction: req_text(item, "direction")?,
            code: req_text(item, "code")?,
            name: req_text(item, "name")?,
            ledger_minor: req_minor(item, "ledger_minor")?,
            register_minor: req_minor(item, "register_minor")?,
        });
    }
    Some(TaxReconciliation {
        rows,
        missing: req_minor(row, "missing").filter(|value| *value >= 0)?,
        pending_corrections: req_minor(row, "pendingCorrections")
            .filter(|value| *value >= 0)?,
        ready: row.get("ready")?.as_bool()?,
    })
}

pub(super) fn tax_rows<T, F: Fn(&Value) -> Option<T>>(
    data: &Value,
    key: &str,
    parse: F,
) -> Option<Vec<T>> {
    let rows = data.get(key)?.as_array()?;
    rows.iter().map(&parse).collect()
}

fn tax_foreign_chart(data: &Value, key: &str, chart_id: &str) -> bool {
    data.get(key).and_then(Value::as_array).is_some_and(|rows| {
        rows.iter().any(|row| {
            opt_str(row, "chart_id")
                .is_some_and(|chart| !chart.is_empty() && chart != chart_id)
        })
    })
}

fn tax_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
    chart_id: Option<&str>,
    filing_month: Option<&str>,
) -> Result<TaxWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax register".into());
    let reconciliation = match data.get("reconciliation") {
        None | Some(Value::Null) => None,
        Some(row) => Some(tax_reconciliation_of(row).ok_or_else(malformed)?),
    };
    let workspace = TaxWorkspace {
        chart_id: req_text(data, "chartId").ok_or_else(malformed)?,
        filing_month: req_text(data, "filingMonth")
            .filter(|value| tax_month_ok(value))
            .ok_or_else(malformed)?,
        profiles: tax_rows(data, "profiles", tax_profile_of).ok_or_else(malformed)?,
        entries: tax_rows(data, "entries", tax_entry_of).ok_or_else(malformed)?,
        candidates: tax_rows(data, "candidates", tax_candidate_of)
            .ok_or_else(malformed)?,
        packages: tax_rows(data, "packages", tax_package_of).ok_or_else(malformed)?,
        corrections: tax_rows(data, "corrections", tax_correction_of)
            .ok_or_else(malformed)?,
        reconciliation,
        access,
        viewer_id,
    };
    if chart_id.is_some_and(|want| workspace.chart_id != want)
        || filing_month.is_some_and(|want| workspace.filing_month != want)
        || tax_foreign_chart(data, "entries", &workspace.chart_id)
        || tax_foreign_chart(data, "corrections", &workspace.chart_id)
        || workspace
            .packages
            .iter()
            .any(|package| {
                package
                    .chart_id
                    .as_deref()
                    .is_some_and(|chart| chart != workspace.chart_id)
            })
    {
        return Err(malformed());
    }
    Ok(workspace)
}

pub(super) fn tax_context_of(
    body: &str,
    company: Option<&str>,
    user: Option<&str>,
) -> Result<(), FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax register".into());
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let context = root
        .get("context")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    let claimed = text_of(context, "companyId").ok_or_else(malformed)?;
    if company != Some(claimed) {
        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
    }
    if let Some(user) = user {
        if text_of(context, "userId") != Some(user) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
    }
    Ok(())
}

fn tax_entry_detail_of(
    data: &Value,
    id: &str,
    access: Access,
    viewer_id: Option<String>,
) -> Result<TaxEntryDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax entry detail".into());
    let entry_row = data.get("entry").ok_or_else(malformed)?;
    let entry = tax_entry_of(entry_row).ok_or_else(malformed)?;
    if entry.id != id {
        return Err(malformed());
    }
    let history = tax_rows(data, "history", tax_entry_of).ok_or_else(malformed)?;
    let current_source_version = match data.get("currentSourceVersion") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .filter(|number| *number >= 1)
                .ok_or_else(malformed)?,
        ),
    };
    Ok(TaxEntryDetail {
        entry,
        history,
        current_id: opt_str(data, "currentId").filter(|value| !value.is_empty()),
        current_source_version,
        access,
        viewer_id,
    })
}

fn tax_correction_detail_of(
    data: &Value,
    id: &str,
    access: Access,
    viewer_id: Option<String>,
) -> Result<TaxCorrectionDetail, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed tax correction detail".into());
    let correction = tax_correction_of(data.get("correction").ok_or_else(malformed)?)
        .ok_or_else(malformed)?;
    if correction.id != id {
        return Err(malformed());
    }
    let rows_raw = data
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut entries = Vec::new();
    for row in rows_raw {
        entries.push(TaxCorrectionEntry {
            previous: tax_entry_of(row.get("previous").ok_or_else(malformed)?)
                .ok_or_else(malformed)?,
            replacement: tax_entry_of(row.get("replacement").ok_or_else(malformed)?)
                .ok_or_else(malformed)?,
        });
    }
    Ok(TaxCorrectionDetail {
        correction,
        entries,
        access,
        viewer_id,
    })
}

fn tax_package_event_of(row: &Value) -> Option<TaxPackageEvent> {
    Some(TaxPackageEvent {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        action: req_text(row, "action")?,
        actor_id: req_text(row, "actor_id")?,
    })
}

fn tax_package_detail_of(
    data: &Value,
    id: &str,
    access: Access,
    viewer_id: Option<String>,
) -> Result<TaxPackageDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax package detail".into());
    let package = tax_package_of(data.get("package").ok_or_else(malformed)?)
        .ok_or_else(malformed)?;
    if package.id != id {
        return Err(malformed());
    }
    let snapshot = data.get("snapshot").ok_or_else(malformed)?;
    let result = tax_result_facts_of(snapshot.get("result").ok_or_else(malformed)?)
        .ok_or_else(malformed)?;
    let register_raw = snapshot
        .get("register")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut register = Vec::new();
    for row in register_raw {
        register.push(tax_entry_of(row).ok_or_else(malformed)?);
    }
    Ok(TaxPackageDetail {
        package,
        result,
        register,
        events: tax_rows(data, "events", tax_package_event_of)
            .ok_or_else(malformed)?,
        current_register_matches: data
            .get("currentRegisterMatches")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
        pending_corrections: req_minor(data, "pendingCorrections")
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
        access,
        viewer_id,
    })
}

fn prepared_tax_entry_of(data: &Value) -> Result<PreparedTaxEntry, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared tax entry".into());
    let prepared = PreparedTaxEntry {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        tax_minor: req_minor(data, "taxMinor").ok_or_else(malformed)?,
        deductible_minor: req_minor(data, "deductibleMinor").ok_or_else(malformed)?,
    };
    if prepared.status != "prepared" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_tax_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    want_status: &str,
) -> Result<DecidedTax, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax decision".into());
    let decided = DecidedTax {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

fn prepared_tax_correction_of(
    data: &Value,
    want_status: &str,
    expected_version: i64,
) -> Result<PreparedTaxCorrection, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed tax correction result".into());
    let prepared = PreparedTaxCorrection {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        entry_count: req_minor(data, "entryCount")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = if expected_version == 0 {
        1
    } else {
        expected_version.checked_add(1).ok_or_else(malformed)?
    };
    if prepared.status != want_status || prepared.version != wanted {
        return Err(malformed());
    }
    Ok(prepared)
}

fn prepared_tax_package_of(
    data: &Value,
) -> Result<PreparedTaxPackage, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared tax package".into());
    let prepared = PreparedTaxPackage {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        result: tax_result_facts_of(data.get("result").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
    };
    if prepared.status != "prepared" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn exported_tax_package_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ExportedTaxPackage, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax package export".into());
    let exported = ExportedTaxPackage {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        filename: req_text(data, "filename")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        content: req_text(data, "content").ok_or_else(malformed)?,
        export_hash: req_text(data, "exportHash")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if exported.id != id || exported.status != "exported" || exported.version != wanted {
        return Err(malformed());
    }
    Ok(exported)
}

fn tax_evidence_ok(text: &str) -> bool {
    (10..=4000).contains(&text.trim().encode_utf16().count())
}

fn tax_facts_ok(input: &TaxEntryPrepareInput) -> Result<(), String> {
    if !matches!(
        input.source_type.trim(),
        "invoice" | "commerce_return" | "billing_credit"
    ) {
        return Err("Choose the source document kind.".into());
    }
    if input.source_id.trim().is_empty()
        || input.source_id.trim().encode_utf16().count() > 128
    {
        return Err("Choose the source document.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&input.expected_source_version) {
        return Err("Refresh the source document, then prepare the entry again.".into());
    }
    if !valid_date(input.tax_point_date.trim()) {
        return Err("Choose a valid tax-point date.".into());
    }
    if !tax_month_ok(input.claim_month.trim()) {
        return Err("Enter the claim month as YYYY-MM.".into());
    }
    if !(1..=200).contains(&input.document_reference.trim().encode_utf16().count()) {
        return Err("Enter a document reference of at most 200 characters.".into());
    }
    if !matches!(
        input.treatment.trim(),
        "standard" | "zero" | "exempt" | "disallowed" | "allocated"
    ) {
        return Err("Choose the VAT treatment.".into());
    }
    if !(0..=10_000).contains(&input.deductible_bps) {
        return Err("Use an input VAT entitlement between 0 and 10,000 basis points.".into());
    }
    if !tax_evidence_ok(&input.legal_basis) {
        return Err("Give the applicable tax rules and legal sources (at least 10 characters).".into());
    }
    if !tax_evidence_ok(&input.tax_point_evidence) {
        return Err("Give the tax-point facts and evidence (at least 10 characters).".into());
    }
    if !tax_evidence_ok(&input.document_evidence) {
        return Err("Give the supplier document evidence (at least 10 characters).".into());
    }
    Ok(())
}

pub fn validate_tax_entry(input: &TaxEntryPrepareInput) -> Result<(), String> {
    tax_facts_ok(input)
}

pub fn tax_entry_body(input: &TaxEntryPrepareInput) -> Result<String, String> {
    validate_tax_entry(input)?;
    Ok(serde_json::json!({
        "sourceType": input.source_type.trim(),
        "sourceId": input.source_id.trim(),
        "expectedSourceVersion": input.expected_source_version,
        "taxPointDate": input.tax_point_date.trim(),
        "claimMonth": input.claim_month.trim(),
        "documentReference": input.document_reference.trim(),
        "treatment": input.treatment.trim(),
        "deductibleBps": input.deductible_bps,
        "legalBasis": input.legal_basis.trim(),
        "taxPointEvidence": input.tax_point_evidence.trim(),
        "documentEvidence": input.document_evidence.trim(),
    })
    .to_string())
}

pub fn validate_tax_review(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the record, then review it again.".into());
    }
    if !tax_evidence_ok(reason) {
        return Err("Give review evidence of at least 10 characters (at most 4,000).".into());
    }
    Ok(())
}

pub fn tax_review_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_tax_review(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn validate_tax_correction(input: &TaxCorrectionPrepareInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_entry_version) {
        return Err("Refresh the tax entry, then prepare the correction again.".into());
    }
    let probe = TaxEntryPrepareInput {
        source_type: "invoice".to_owned(),
        source_id: "source".to_owned(),
        expected_source_version: input.expected_source_version,
        tax_point_date: input.tax_point_date.clone(),
        claim_month: input.claim_month.clone(),
        document_reference: input.document_reference.clone(),
        treatment: input.treatment.clone(),
        deductible_bps: input.deductible_bps,
        legal_basis: input.legal_basis.clone(),
        tax_point_evidence: input.tax_point_evidence.clone(),
        document_evidence: input.document_evidence.clone(),
    };
    tax_facts_ok(&probe)?;
    if !tax_evidence_ok(&input.reason) {
        return Err("Give the correction reason (at least 10 characters).".into());
    }
    Ok(())
}

pub fn tax_correction_body(
    input: &TaxCorrectionPrepareInput,
) -> Result<String, String> {
    validate_tax_correction(input)?;
    Ok(serde_json::json!({
        "expectedEntryVersion": input.expected_entry_version,
        "expectedSourceVersion": input.expected_source_version,
        "taxPointDate": input.tax_point_date.trim(),
        "claimMonth": input.claim_month.trim(),
        "documentReference": input.document_reference.trim(),
        "treatment": input.treatment.trim(),
        "deductibleBps": input.deductible_bps,
        "legalBasis": input.legal_basis.trim(),
        "taxPointEvidence": input.tax_point_evidence.trim(),
        "documentEvidence": input.document_evidence.trim(),
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn validate_tax_package(input: &TaxPackagePrepareInput) -> Result<(), String> {
    if input.chart_id.trim().is_empty() {
        return Err("Choose the statutory chart.".into());
    }
    if !tax_month_ok(input.filing_month.trim()) {
        return Err("Enter the filing month as YYYY-MM.".into());
    }
    if !matches!(input.filing_kind.trim(), "original" | "additional") {
        return Err("Choose the filing kind.".into());
    }
    if let Some(value) = &input.original_package_id
        && value.trim().is_empty()
    {
        return Err("Choose the filed original package, or leave it unset.".into());
    }
    if !tax_evidence_ok(&input.reason) {
        return Err("Give preparation evidence of at least 10 characters (at most 4,000).".into());
    }
    Ok(())
}

pub fn tax_package_body(input: &TaxPackagePrepareInput) -> Result<String, String> {
    validate_tax_package(input)?;
    let mut body = serde_json::json!({
        "chartId": input.chart_id.trim(),
        "filingMonth": input.filing_month.trim(),
        "filingKind": input.filing_kind.trim(),
        "reason": input.reason.trim(),
    });
    if let Some(value) = &input.original_package_id {
        body["originalPackageId"] = Value::String(value.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn validate_tax_filing(input: &TaxFilingInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the package, then record the filing again.".into());
    }
    if !tax_evidence_ok(&input.reason) {
        return Err("Give filing evidence of at least 10 characters (at most 4,000).".into());
    }
    if !(1..=200).contains(&input.filing_reference.trim().encode_utf16().count()) {
        return Err("Enter a filing reference of at most 200 characters.".into());
    }
    if !valid_date(input.filed_date.trim()) {
        return Err("Choose a valid filed date.".into());
    }
    if !tax_evidence_ok(&input.receipt_evidence) {
        return Err("Give the filing receipt evidence (at least 10 characters).".into());
    }
    Ok(())
}

pub fn tax_filing_body(input: &TaxFilingInput) -> Result<String, String> {
    validate_tax_filing(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "reason": input.reason.trim(),
        "filingReference": input.filing_reference.trim(),
        "filedDate": input.filed_date.trim(),
        "receiptEvidence": input.receipt_evidence.trim(),
    })
    .to_string())
}

pub fn tax_entry_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-tax-entry-prepare", nonce)
}

pub fn tax_entry_decision_key(approve: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if approve {
            "finance-tax-entry-approve"
        } else {
            "finance-tax-entry-reject"
        },
        nonce,
    )
}

pub fn tax_correction_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-correction-prepare", nonce)
}

pub fn tax_correction_decision_key(approve: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if approve {
            "finance-vat-correction-approve"
        } else {
            "finance-vat-correction-reject"
        },
        nonce,
    )
}

pub fn tax_package_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-prepare", nonce)
}

pub fn tax_package_approve_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-approve", nonce)
}

pub fn tax_package_export_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-export", nonce)
}

pub fn tax_package_supersede_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-supersede", nonce)
}

pub fn tax_package_file_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-file", nonce)
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn tax_workspace_data(
        &self,
        chart_id: Option<&str>,
        filing_month: Option<&str>,
    ) -> Result<TaxWorkspace, FinanceError> {
        let chart_id = chart_id.map(str::trim).filter(|value| !value.is_empty());
        let filing_month = filing_month
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let mut suffix = "/tax-register".to_owned();
        let mut query: Vec<String> = Vec::new();
        if let Some(chart_id) = chart_id {
            query.push(format!("chartId={}", escape(chart_id)));
        }
        if let Some(filing_month) = filing_month {
            query.push(format!("filingMonth={}", escape(filing_month)));
        }
        if !query.is_empty() {
            suffix.push('?');
            suffix.push_str(&query.join("&"));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let user = self.context_user.clone();
        let stamp = ContextIdentity::stamp_with_user(&held, user.as_deref());
        let reply = self.get(&suffix)?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        tax_context_of(&reply.body, company.as_deref(), user.as_deref())?;
        let data = data_of(&reply.body)?;
        tax_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
            chart_id,
            filing_month,
        )
    }

    pub(super) fn tax_entry_detail(
        &self,
        id: &str,
    ) -> Result<Option<TaxEntryDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax entry id is required".into()));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let user = self.context_user.clone();
        let stamp = ContextIdentity::stamp_with_user(&held, user.as_deref());
        let suffix = format!("/tax-entries/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["TAX_ENTRY_NOT_FOUND"])? else {
            if !self.stamp_live(&stamp) {
                return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
            }
            return Ok(None);
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        tax_context_of(&reply.body, company.as_deref(), user.as_deref())?;
        Ok(Some(tax_entry_detail_of(
            &data_of(&reply.body)?,
            id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    pub(super) fn tax_correction_detail(
        &self,
        id: &str,
    ) -> Result<Option<TaxCorrectionDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax correction id is required".into()));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let user = self.context_user.clone();
        let stamp = ContextIdentity::stamp_with_user(&held, user.as_deref());
        let suffix = format!("/vat-corrections/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["VAT_CORRECTION_NOT_FOUND"])? else {
            if !self.stamp_live(&stamp) {
                return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
            }
            return Ok(None);
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        tax_context_of(&reply.body, company.as_deref(), user.as_deref())?;
        Ok(Some(tax_correction_detail_of(
            &data_of(&reply.body)?,
            id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    pub(super) fn tax_package_detail(
        &self,
        id: &str,
    ) -> Result<Option<TaxPackageDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax package id is required".into()));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let user = self.context_user.clone();
        let stamp = ContextIdentity::stamp_with_user(&held, user.as_deref());
        let suffix = format!("/vat-packages/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["VAT_PACKAGE_NOT_FOUND"])? else {
            if !self.stamp_live(&stamp) {
                return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
            }
            return Ok(None);
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        tax_context_of(&reply.body, company.as_deref(), user.as_deref())?;
        Ok(Some(tax_package_detail_of(
            &data_of(&reply.body)?,
            id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    pub(super) fn prepare_tax_entry_record(
        &self,
        input: &TaxEntryPrepareInput,
        key: &str,
    ) -> Result<PreparedTaxEntry, FinanceError> {
        let body = tax_entry_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/tax-entries", &body, key)?;
        prepared_tax_entry_of(&data_of(&reply.body)?)
    }

    pub(super) fn decide_tax_entry_record(
        &self,
        id: &str,
        approve: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedTax, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax entry id is required".into()));
        }
        let body = tax_review_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/tax-entries/{}/{}",
            escape(id),
            if approve { "approve" } else { "reject" }
        );
        let reply = self.tax_post(&suffix, &body, key)?;
        decided_tax_of(
            &data_of(&reply.body)?,
            id,
            expected_version,
            if approve { "approved" } else { "rejected" },
        )
    }

    pub(super) fn prepare_tax_correction_record(
        &self,
        entry_id: &str,
        input: &TaxCorrectionPrepareInput,
        key: &str,
    ) -> Result<PreparedTaxCorrection, FinanceError> {
        let entry_id = entry_id.trim();
        if entry_id.is_empty() {
            return Err(FinanceError::Invalid("tax entry id is required".into()));
        }
        let body = tax_correction_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/tax-entries/{}/corrections", escape(entry_id));
        let reply = self.tax_post(&suffix, &body, key)?;
        prepared_tax_correction_of(&data_of(&reply.body)?, "prepared", 0)
    }

    pub(super) fn decide_tax_correction_record(
        &self,
        id: &str,
        approve: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<PreparedTaxCorrection, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax correction id is required".into()));
        }
        let body = tax_review_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/vat-corrections/{}/{}",
            escape(id),
            if approve { "approve" } else { "reject" }
        );
        let reply = self.tax_post(&suffix, &body, key)?;
        prepared_tax_correction_of(
            &data_of(&reply.body)?,
            if approve { "approved" } else { "rejected" },
            expected_version,
        )
        .and_then(|decided| {
            if decided.id == id {
                Ok(decided)
            } else {
                Err(FinanceError::Unavailable(
                    "malformed tax correction decision".into(),
                ))
            }
        })
    }

    pub(super) fn prepare_tax_package_record(
        &self,
        input: &TaxPackagePrepareInput,
        key: &str,
    ) -> Result<PreparedTaxPackage, FinanceError> {
        let body = tax_package_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/vat-packages", &body, key)?;
        prepared_tax_package_of(&data_of(&reply.body)?)
    }

    pub(super) fn tax_package_decision(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedTax, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax package id is required".into()));
        }
        let body = tax_review_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/vat-packages/{}/{}", escape(id), action);
        let reply = self.tax_post(&suffix, &body, key)?;
        let want_status = match action {
            "approve" => "approved_for_export",
            "supersede" => "superseded",
            _ => "filed",
        };
        decided_tax_of(&data_of(&reply.body)?, id, expected_version, want_status)
    }

    pub(super) fn export_tax_package_record(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<ExportedTaxPackage, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax package id is required".into()));
        }
        let body = tax_review_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/vat-packages/{}/export", escape(id));
        let reply = self.tax_post(&suffix, &body, key)?;
        exported_tax_package_of(&data_of(&reply.body)?, id, expected_version)
    }

    pub(super) fn file_tax_package_record(
        &self,
        id: &str,
        input: &TaxFilingInput,
        key: &str,
    ) -> Result<DecidedTax, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax package id is required".into()));
        }
        let body = tax_filing_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/vat-packages/{}/file", escape(id));
        let reply = self.tax_post(&suffix, &body, key)?;
        decided_tax_of(&data_of(&reply.body)?, id, input.expected_version, "filed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::FinancePort;
    use erpx_client::{Context, Transport, TransportResponse};
    use erpx_client::wire::valid_command_key;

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

    fn err_reply(status: u16, code: &str, message: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status,
            body: serde_json::json!({"error": {"code": code, "message": message}}).to_string(),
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

    fn tax_entry_row(id: &str, status: &str, version: i64) -> Value {
        serde_json::json!({
            "id": id,
            "chart_id": "chart-1",
            "source_type": "invoice",
            "source_id": "inv-1",
            "source_version": 2,
            "direction": "output",
            "document_date": "2026-02-01",
            "accounting_date": "2026-02-01",
            "tax_point_date": "2026-02-01",
            "claim_month": "2026-02",
            "document_reference": "INV-1",
            "treatment": "standard",
            "deductible_bps": 10000,
            "taxable_minor": 100000,
            "tax_minor": 7000,
            "deductible_minor": 0,
            "status": status,
            "version": version,
            "prepared_by": "user-1",
            "reviewed_by": null,
            "review_reason": null,
            "correction_id": null,
            "replaces_entry_id": null,
            "original_entry_id": null,
            "evidence_json": serde_json::json!({
                "facts": {
                    "legalBasis": "Revenue Code section 82",
                    "taxPointEvidence": "Delivered on 1 Feb",
                    "documentEvidence": "Original tax invoice held"
                }
            }).to_string()
        })
    }

    fn tax_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "chartId": "chart-1",
                "filingMonth": "2026-02",
                "profiles": [
                    {"statutory_chart_id": "chart-1", "effective_date": "2026-01-01", "status": "approved"}
                ],
                "entries": [tax_entry_row("entry-1", "prepared", 1)],
                "candidates": [
                    {"id":"inv-2","version":1,"invoice_number":"INV-2","invoice_date":"2026-02-02","kind":"receivable","subtotal_minor":50000,"tax_minor":3500,"accounting_date":"2026-02-02","party_name":"Acme Co","source_type":"invoice"}
                ],
                "packages": [
                    {"id":"pkg-1","filing_kind":"original","filing_month":"2026-02","chart_id":"chart-1","status":"prepared","version":1,"prepared_by":"user-1","reviewed_by":null,"approved_by":null,"review_reason":null,"filing_reference":null,"export_hash":null,"original_package_id":null,"evidence_json": serde_json::json!({"reason":"Monthly PP30 preparation"}).to_string()}
                ],
                "corrections": [
                    {"id":"corr-1","chart_id":"chart-1","root_entry_id":"entry-0","family_source_id":"inv-0","reason":"Correct the claim month","status":"prepared","version":1,"prepared_by":"user-2","reviewed_by":null,"review_reason":null}
                ],
                "reconciliation": {
                    "rows": [
                        {"id":"acct-vat","direction":"output","code":"2150","name":"VAT output","ledger_minor":7000,"register_minor":7000}
                    ],
                    "missing": 0,
                    "pendingCorrections": 0,
                    "ready": true
                }
            },
            "context": {"companyId": "co-1", "permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string()
    }

    fn tax_context_port(body: String) -> HttpFinancePort<QueueFake> {
        let (port, _seen) = get_port(vec![reply(&body)]);
        port.with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9")
    }

    fn tax_entry_input() -> TaxEntryPrepareInput {
        TaxEntryPrepareInput {
            source_type: "invoice".to_owned(),
            source_id: "inv-2".to_owned(),
            expected_source_version: 1,
            tax_point_date: "2026-02-02".to_owned(),
            claim_month: "2026-02".to_owned(),
            document_reference: "INV-2".to_owned(),
            treatment: "standard".to_owned(),
            deductible_bps: 10000,
            legal_basis: "Revenue Code section 82".to_owned(),
            tax_point_evidence: "Delivered on 2 Feb".to_owned(),
            document_evidence: "Original tax invoice held".to_owned(),
        }
    }

    #[test]
    fn tax_entry_validates_server_rules() {
        assert!(validate_tax_entry(&tax_entry_input()).is_ok());
        let mut short = tax_entry_input();
        short.legal_basis = "short".to_owned();
        assert!(validate_tax_entry(&short).is_err());
        let mut month = tax_entry_input();
        month.claim_month = "2026-13".to_owned();
        assert!(validate_tax_entry(&month).is_err());
        let mut bps = tax_entry_input();
        bps.deductible_bps = 10001;
        assert!(validate_tax_entry(&bps).is_err());
        let mut long_ref = tax_entry_input();
        long_ref.document_reference = "x".repeat(201);
        assert!(validate_tax_entry(&long_ref).is_err());
        assert!(validate_tax_review(1, "short").is_err());
        assert!(validate_tax_review(1, "A sufficiently long review reason").is_ok());
        assert!(validate_tax_review(0, "A sufficiently long review reason").is_err());
        let correction = TaxCorrectionPrepareInput {
            expected_entry_version: 2,
            expected_source_version: 3,
            tax_point_date: "2026-02-02".to_owned(),
            claim_month: "2026-03".to_owned(),
            document_reference: "INV-2 corrected".to_owned(),
            treatment: "standard".to_owned(),
            deductible_bps: 10000,
            legal_basis: "Revenue Code section 82".to_owned(),
            tax_point_evidence: "Delivered on 2 Feb".to_owned(),
            document_evidence: "Corrected invoice held".to_owned(),
            reason: "Correct the claim month".to_owned(),
        };
        assert!(validate_tax_correction(&correction).is_ok());
        let mut bad = correction.clone();
        bad.reason = "short".to_owned();
        assert!(validate_tax_correction(&bad).is_err());
        let package = TaxPackagePrepareInput {
            chart_id: "chart-1".to_owned(),
            filing_month: "2026-02".to_owned(),
            filing_kind: "original".to_owned(),
            original_package_id: None,
            reason: "Monthly PP30 preparation".to_owned(),
        };
        assert!(validate_tax_package(&package).is_ok());
        let mut bad_month = package.clone();
        bad_month.filing_month = "2026-2".to_owned();
        assert!(validate_tax_package(&bad_month).is_err());
    }

    #[test]
    fn tax_bodies_and_keys_are_exact() {
        assert_eq!(
            tax_entry_body(&tax_entry_input()).expect("body"),
            r#"{"claimMonth":"2026-02","deductibleBps":10000,"documentEvidence":"Original tax invoice held","documentReference":"INV-2","expectedSourceVersion":1,"legalBasis":"Revenue Code section 82","sourceId":"inv-2","sourceType":"invoice","taxPointDate":"2026-02-02","taxPointEvidence":"Delivered on 2 Feb","treatment":"standard"}"#
        );
        assert_eq!(
            tax_review_body(1, "  Checked against the tax invoice  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Checked against the tax invoice"}"#
        );
        let correction = TaxCorrectionPrepareInput {
            expected_entry_version: 2,
            expected_source_version: 3,
            tax_point_date: "2026-02-02".to_owned(),
            claim_month: "2026-03".to_owned(),
            document_reference: "INV-2 corrected".to_owned(),
            treatment: "standard".to_owned(),
            deductible_bps: 10000,
            legal_basis: "Revenue Code section 82".to_owned(),
            tax_point_evidence: "Delivered on 2 Feb".to_owned(),
            document_evidence: "Corrected invoice held".to_owned(),
            reason: "Correct the claim month".to_owned(),
        };
        assert_eq!(
            tax_correction_body(&correction).expect("body"),
            r#"{"claimMonth":"2026-03","deductibleBps":10000,"documentEvidence":"Corrected invoice held","documentReference":"INV-2 corrected","expectedEntryVersion":2,"expectedSourceVersion":3,"legalBasis":"Revenue Code section 82","reason":"Correct the claim month","taxPointDate":"2026-02-02","taxPointEvidence":"Delivered on 2 Feb","treatment":"standard"}"#
        );
        let package = TaxPackagePrepareInput {
            chart_id: "chart-1".to_owned(),
            filing_month: "2026-02".to_owned(),
            filing_kind: "additional".to_owned(),
            original_package_id: Some("pkg-0".to_owned()),
            reason: "Monthly PP30 preparation".to_owned(),
        };
        assert_eq!(
            tax_package_body(&package).expect("body"),
            r#"{"chartId":"chart-1","filingKind":"additional","filingMonth":"2026-02","originalPackageId":"pkg-0","reason":"Monthly PP30 preparation"}"#
        );
        let filing = TaxFilingInput {
            expected_version: 4,
            reason: "Filed through the RD portal".to_owned(),
            filing_reference: "RD-2026-88".to_owned(),
            filed_date: "2026-03-15".to_owned(),
            receipt_evidence: "Portal receipt archived".to_owned(),
        };
        assert_eq!(
            tax_filing_body(&filing).expect("body"),
            r#"{"expectedVersion":4,"filedDate":"2026-03-15","filingReference":"RD-2026-88","reason":"Filed through the RD portal","receiptEvidence":"Portal receipt archived"}"#
        );
        for key in [
            tax_entry_prepare_key("0123456789abcdef0123456789abcdef"),
            tax_entry_decision_key(true, "0123456789abcdef0123456789abcdef"),
            tax_entry_decision_key(false, "0123456789abcdef0123456789abcdef"),
            tax_correction_prepare_key("0123456789abcdef0123456789abcdef"),
            tax_correction_decision_key(true, "0123456789abcdef0123456789abcdef"),
            tax_package_prepare_key("0123456789abcdef0123456789abcdef"),
            tax_package_approve_key("0123456789abcdef0123456789abcdef"),
            tax_package_export_key("0123456789abcdef0123456789abcdef"),
            tax_package_supersede_key("0123456789abcdef0123456789abcdef"),
            tax_package_file_key("0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(tax_entry_prepare_key("short"), None);
        assert_eq!(tax_package_file_key("short"), None);
    }

    #[test]
    fn tax_workspace_parses_register() {
        let (port, seen) = get_port(vec![reply(&tax_workspace_body())]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let ws = run(port.get_tax_workspace(None, None)).expect("workspace");
        assert_eq!(ws.chart_id, "chart-1");
        assert_eq!(ws.filing_month, "2026-02");
        assert_eq!(ws.profiles.len(), 1);
        assert_eq!(ws.entries.len(), 1);
        assert_eq!(ws.entries[0].evidence.legal_basis, "Revenue Code section 82");
        assert_eq!(ws.entries[0].tax_minor, 7000);
        assert_eq!(ws.candidates.len(), 1);
        assert_eq!(ws.candidates[0].document_number, "INV-2");
        assert_eq!(ws.candidates[0].party_name, "Acme Co");
        assert_eq!(ws.packages[0].reason.as_deref(), Some("Monthly PP30 preparation"));
        assert_eq!(ws.corrections[0].root_entry_id, "entry-0");
        let recon = ws.reconciliation.expect("recon");
        assert!(recon.ready);
        assert_eq!(recon.rows[0].code, "2150");
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/tax-register"));
    }

    #[test]
    fn tax_workspace_query_and_detail_not_found() {
        let (port, seen) = get_port(vec![reply(&tax_workspace_body())]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let _ws = run(port.get_tax_workspace(Some("chart-1"), Some("2026-02"))).expect("ws");
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/tax-register?chartId=chart-1&filingMonth=2026-02"));
        let (port, _seen) = get_port(vec![err_reply(404, "TAX_ENTRY_NOT_FOUND", "Not found.")]);
        assert_eq!(run(port.get_tax_entry_detail("entry-9")).expect("read"), None);
        let (port, _seen) = get_port(vec![err_reply(404, "VAT_PACKAGE_NOT_FOUND", "Not found.")]);
        assert_eq!(run(port.get_tax_package_detail("pkg-9")).expect("read"), None);
        let (port, _seen) = get_port(vec![err_reply(404, "NOT_FOUND", "Not found.")]);
        assert_eq!(
            run(port.get_tax_correction_detail("corr-9")).expect_err("generic"),
            FinanceError::NotFound
        );
    }

    #[test]
    fn tax_workspace_binds_requested_chart_and_month() {
        let port = tax_context_port(tax_workspace_body());
        let ws = run(port.get_tax_workspace(Some("chart-1"), Some("2026-02")))
            .expect("matching workspace");
        assert_eq!(ws.chart_id, "chart-1");
        assert_eq!(ws.filing_month, "2026-02");
        assert_eq!(ws.entries.len(), 1);
        let port = tax_context_port(tax_workspace_body());
        let ws = run(port.get_tax_workspace(Some("chart-1"), None))
            .expect("unspecified month keeps server default");
        assert_eq!(ws.filing_month, "2026-02");
        let (port, seen) = get_port(vec![reply(&tax_workspace_body())]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let ws = run(port.get_tax_workspace(Some("  "), Some("")))
            .expect("blank selectors keep server defaults");
        assert_eq!(ws.chart_id, "chart-1");
        assert_eq!(ws.filing_month, "2026-02");
        assert!(seen.lock().expect("lock")[0].ends_with("/finance/tax-register"));
        let port = tax_context_port(tax_workspace_body());
        assert_eq!(
            run(port.get_tax_workspace(Some("chart-1"), Some("2026-03")))
                .expect_err("mismatched month"),
            FinanceError::Unavailable("malformed tax register".into())
        );
        let port = tax_context_port(tax_workspace_body());
        assert_eq!(
            run(port.get_tax_workspace(Some("chart-2"), Some("2026-02")))
                .expect_err("mismatched chart"),
            FinanceError::Unavailable("malformed tax register".into())
        );
    }

    #[test]
    fn tax_workspace_rejects_wrong_company_user_missing_context_and_foreign_package() {
        let stale = FinanceError::Unavailable(STALE_SCOPE.into());
        let malformed = FinanceError::Unavailable("malformed tax register".into());
        let mut wrong_company: Value =
            serde_json::from_str(&tax_workspace_body()).expect("body");
        wrong_company["context"]["companyId"] = serde_json::json!("co-2");
        let port = tax_context_port(wrong_company.to_string());
        assert_eq!(
            run(port.get_tax_workspace(None, None)).expect_err("wrong company"),
            stale
        );
        let mut wrong_user: Value = serde_json::from_str(&tax_workspace_body()).expect("body");
        wrong_user["context"]["userId"] = serde_json::json!("user-2");
        let port = tax_context_port(wrong_user.to_string());
        assert_eq!(
            run(port.get_tax_workspace(None, None)).expect_err("wrong user"),
            stale
        );
        let (port, _seen) = get_port(vec![reply(&tax_workspace_body())]);
        assert_eq!(
            run(port.get_tax_workspace(None, None)).expect_err("no held context"),
            stale
        );
        let mut missing: Value = serde_json::from_str(&tax_workspace_body()).expect("body");
        missing["context"]
            .as_object_mut()
            .expect("context")
            .remove("companyId");
        let port = tax_context_port(missing.to_string());
        assert_eq!(
            run(port.get_tax_workspace(None, None)).expect_err("missing company"),
            malformed
        );
        let mut foreign: Value = serde_json::from_str(&tax_workspace_body()).expect("body");
        foreign["data"]["packages"][0]["chart_id"] = serde_json::json!("chart-2");
        let port = tax_context_port(foreign.to_string());
        assert_eq!(
            run(port.get_tax_workspace(None, None)).expect_err("foreign package chart"),
            malformed
        );
    }

    #[test]
    fn tax_workspace_rejects_foreign_entry_and_correction_chart() {
        let malformed = FinanceError::Unavailable("malformed tax register".into());
        let mut foreign_entry: Value =
            serde_json::from_str(&tax_workspace_body()).expect("body");
        foreign_entry["data"]["entries"][0]["chart_id"] = serde_json::json!("chart-2");
        let port = tax_context_port(foreign_entry.to_string());
        assert_eq!(
            run(port.get_tax_workspace(None, None)).expect_err("foreign entry chart"),
            malformed
        );
        let mut foreign_correction: Value =
            serde_json::from_str(&tax_workspace_body()).expect("body");
        foreign_correction["data"]["corrections"][0]["chart_id"] =
            serde_json::json!("chart-2");
        let port = tax_context_port(foreign_correction.to_string());
        assert_eq!(
            run(port.get_tax_workspace(None, None)).expect_err("foreign correction chart"),
            malformed
        );
    }

    #[test]
    fn tax_entry_detail_parses_history_and_source_version() {
        let body = serde_json::json!({
            "data": {
                "entry": tax_entry_row("entry-1", "approved", 2),
                "history": [tax_entry_row("entry-0", "approved", 1), tax_entry_row("entry-1", "approved", 2)],
                "currentId": "entry-1",
                "currentSourceVersion": 3
            },
            "context": {"companyId": "co-1", "permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string();
        let port = tax_context_port(body);
        let detail = run(port.get_tax_entry_detail("entry-1"))
            .expect("read")
            .expect("found");
        assert_eq!(detail.entry.id, "entry-1");
        assert_eq!(detail.history.len(), 2);
        assert_eq!(detail.current_id.as_deref(), Some("entry-1"));
        assert_eq!(detail.current_source_version, Some(3));
        assert!(detail.access.read);
        assert!(!detail.access.can_write());
    }

    #[test]
    fn tax_package_detail_parses_snapshot_and_calls_package_route() {
        let body = serde_json::json!({
            "data": {
                "package": {"id":"pkg-1","filing_kind":"original","filing_month":"2026-02","chart_id":"chart-1","status":"prepared","version":1,"prepared_by":"user-1","reviewed_by":null,"approved_by":null,"review_reason":null,"filing_reference":null,"export_hash":null,"original_package_id":null,"evidence_json": serde_json::json!({"reason":"Monthly PP30 preparation"}).to_string()},
                "snapshot": {
                    "result": {"outputVatMinor":7000,"inputVatMinor":3500,"deductibleInputMinor":3500,"disallowedInputMinor":0,"netMinor":3500,"payableMinor":3500,"creditMinor":0},
                    "register": [tax_entry_row("entry-1", "prepared", 1)]
                },
                "events": [{"id":"evt-1","version":1,"action":"prepared","actor_id":"user-1"}],
                "currentRegisterMatches": true,
                "pendingCorrections": 0
            },
            "context": {"companyId": "co-1", "permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let detail = run(port.get_tax_package_detail("pkg-1"))
            .expect("read")
            .expect("found");
        assert_eq!(detail.package.id, "pkg-1");
        assert_eq!(detail.package.reason.as_deref(), Some("Monthly PP30 preparation"));
        assert_eq!(detail.result.payable_minor, 3500);
        assert_eq!(detail.register.len(), 1);
        assert_eq!(detail.register[0].id, "entry-1");
        assert_eq!(detail.events.len(), 1);
        assert!(detail.current_register_matches);
        assert_eq!(detail.pending_corrections, 0);
        assert_eq!(detail.viewer_id.as_deref(), Some("user-9"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/vat-packages/pkg-1"), "{}", calls[0]);
    }

    #[test]
    fn tax_detail_rejects_wrong_company_response() {
        let stale = FinanceError::Unavailable(STALE_SCOPE.into());
        let entry_body = serde_json::json!({
            "data": {
                "entry": tax_entry_row("entry-1", "approved", 2),
                "history": [tax_entry_row("entry-1", "approved", 2)],
                "currentId": "entry-1",
                "currentSourceVersion": 3
            },
            "context": {"companyId": "co-2", "permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string();
        let port = tax_context_port(entry_body);
        assert_eq!(
            run(port.get_tax_entry_detail("entry-1")).expect_err("foreign entry company"),
            stale
        );
        let correction_body = serde_json::json!({
            "data": {
                "correction": {"id":"corr-1","chart_id":"chart-1","root_entry_id":"entry-0","family_source_id":"inv-0","reason":"Correct the claim month","status":"prepared","version":1,"prepared_by":"user-2","reviewed_by":null,"review_reason":null},
                "entries": [{"previous": tax_entry_row("entry-0", "approved", 1), "replacement": tax_entry_row("entry-1", "prepared", 1)}]
            },
            "context": {"companyId": "co-2", "permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string();
        let port = tax_context_port(correction_body);
        assert_eq!(
            run(port.get_tax_correction_detail("corr-1")).expect_err("foreign correction company"),
            stale
        );
        let package_body = serde_json::json!({
            "data": {
                "package": {"id":"pkg-1","filing_kind":"original","filing_month":"2026-02","chart_id":"chart-1","status":"prepared","version":1,"prepared_by":"user-1","reviewed_by":null,"approved_by":null,"review_reason":null,"filing_reference":null,"export_hash":null,"original_package_id":null,"evidence_json": serde_json::json!({"reason":"Monthly PP30 preparation"}).to_string()},
                "snapshot": {
                    "result": {"outputVatMinor":7000,"inputVatMinor":3500,"deductibleInputMinor":3500,"disallowedInputMinor":0,"netMinor":3500,"payableMinor":3500,"creditMinor":0},
                    "register": [tax_entry_row("entry-1", "prepared", 1)]
                },
                "events": [{"id":"evt-1","version":1,"action":"prepared","actor_id":"user-1"}],
                "currentRegisterMatches": true,
                "pendingCorrections": 0
            },
            "context": {"companyId": "co-2", "permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string();
        let port = tax_context_port(package_body);
        assert_eq!(
            run(port.get_tax_package_detail("pkg-1")).expect_err("foreign package company"),
            stale
        );
    }

    #[test]
    fn prepare_tax_entry_posts_exact_shape_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"deductibleMinor":3500,"id":"entry-9","status":"prepared","taxMinor":3500,"version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = tax_entry_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_tax_entry(&tax_entry_input(), &key)).expect("prepared");
        assert_eq!(prepared.id, "entry-9");
        assert_eq!(prepared.tax_minor, 3500);
        {
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/tax-entries"));
            assert_eq!(calls[0].2, key);
        }
        let mut bad = tax_entry_input();
        bad.legal_basis = "short".to_owned();
        let err = run(port.prepare_tax_entry(&bad, &key)).expect_err("bad");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }
}
