use erpx_client::wire::escape;
use erpx_client::{ContextIdentity, Transport};
use serde_json::Value;

use super::tax::{tax_context_of, tax_month_ok, tax_rows};
use super::{
    Access, FinanceError, HttpFinancePort, STALE_SCOPE, access_of_body, context_user_id, data_of,
    opt_text, req_minor, req_text, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiDocument {
    pub id: String,
    pub company_id: String,
    pub kind: String,
    pub document_number: String,
    pub issue_date: String,
    pub payment_id: Option<String>,
    pub invoice_id: Option<String>,
    pub assessment_id: Option<String>,
    pub previous_document_id: Option<String>,
    pub edition: i64,
    pub payer_identity_id: String,
    pub payee_identity_id: String,
    pub source_fingerprint: String,
    pub export_sha256: String,
    pub reason: String,
    pub issued_by: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiDocumentParty {
    pub id: String,
    pub legal_name: String,
    pub tax_id: String,
    pub address: String,
    pub branch_code: String,
    pub signer_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiDocumentItem {
    pub description: String,
    pub quantity: Option<String>,
    pub unit_price_minor: Option<i64>,
    pub income_minor: i64,
    pub tax_minor: i64,
    pub section: Option<String>,
    pub category: Option<String>,
    pub rate_bps: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiDocumentSnapshot {
    pub kind: String,
    pub document_number: String,
    pub issue_date: String,
    pub payment_date: Option<String>,
    pub form_kind: Option<String>,
    pub payer: ThaiDocumentParty,
    pub payee: ThaiDocumentParty,
    pub income_minor: i64,
    pub tax_minor: i64,
    pub gross_minor: i64,
    pub items: Vec<ThaiDocumentItem>,
    pub edition: i64,
    pub reason: String,
    pub previous_document_number: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiDocumentEvent {
    pub id: String,
    pub company_id: String,
    pub document_id: String,
    pub action: String,
    pub replacement_document_id: Option<String>,
    pub reason: String,
    pub actor_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiDocumentChange {
    pub id: String,
    pub company_id: String,
    pub document_id: String,
    pub corrected_payer_identity_id: String,
    pub corrected_payee_identity_id: String,
    pub issue_date: String,
    pub reason: String,
    pub status: String,
    pub replacement_document_id: Option<String>,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiDocumentIdentity {
    pub id: String,
    pub party_id: Option<String>,
    pub legal_name: String,
    pub tax_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiDocumentDetail {
    pub document: ThaiDocument,
    pub snapshot: ThaiDocumentSnapshot,
    pub source_party_id: Option<String>,
    pub events: Vec<ThaiDocumentEvent>,
    pub changes: Vec<ThaiDocumentChange>,
    pub identities: Vec<ThaiDocumentIdentity>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiTaxIdentity {
    pub id: String,
    pub party_id: Option<String>,
    pub legal_name: String,
    pub tax_id: String,
    pub address: String,
    pub branch_code: String,
    pub entity_kind: String,
    pub vat_registered: bool,
    pub vat_registration_evidence: Option<String>,
    pub effective_from: String,
    pub effective_to: String,
    pub previous_identity_id: Option<String>,
    pub signer_name: Option<String>,
    pub signer_authority: Option<String>,
    pub signature_link_id: Option<String>,
    pub signature_sha256: Option<String>,
    pub rule_pack_version: String,
    pub evidence_ref: String,
    pub status: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiTaxParty {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiTaxIdentityWorkspace {
    pub identities: Vec<ThaiTaxIdentity>,
    pub parties: Vec<ThaiTaxParty>,
    pub rule_pack_version: String,
    pub rule_pack_certified: bool,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingIdentity {
    pub id: String,
    pub party_id: Option<String>,
    pub legal_name: String,
    pub tax_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingAssessment {
    pub id: String,
    pub payment_id: String,
    pub payment_number: String,
    pub payment_status: String,
    pub payer_identity_id: String,
    pub payer_identity_version: i64,
    pub payee_identity_id: String,
    pub payee_identity_version: i64,
    pub liability_account_id: String,
    pub liability_account_version: i64,
    pub payment_date: String,
    pub form_kind: String,
    pub gross_minor: i64,
    pub income_minor: i64,
    pub tax_minor: i64,
    pub source_fingerprint: String,
    pub rule_pack_version: String,
    pub rule_pack_digest: String,
    pub status: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingDocument {
    pub id: String,
    pub document_number: String,
    pub document_kind: String,
    pub payment_id: Option<String>,
    pub invoice_id: Option<String>,
    pub issue_date: String,
    pub edition: i64,
    pub previous_document_id: Option<String>,
    pub export_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingAccount {
    pub id: String,
    pub code: String,
    pub name: String,
    pub chart_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingPayment {
    pub id: String,
    pub company_id: Option<String>,
    pub payment_number: String,
    pub party_id: String,
    pub amount_minor: i64,
    pub currency: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingInvoiceLine {
    pub id: String,
    pub description: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingInvoice {
    pub id: String,
    pub invoice_number: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub outstanding_minor: i64,
    pub line_revision: i64,
    pub lines: Vec<WithholdingInvoiceLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingWorkspace {
    pub identities: Vec<WithholdingIdentity>,
    pub assessments: Vec<WithholdingAssessment>,
    pub documents: Vec<WithholdingDocument>,
    pub accounts: Vec<WithholdingAccount>,
    pub payment: Option<WithholdingPayment>,
    pub invoices: Vec<WithholdingInvoice>,
    pub rule_pack_version: String,
    pub rule_pack_certified: bool,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingPackage {
    pub id: String,
    pub month: String,
    pub form_kind: String,
    pub previous_package_id: Option<String>,
    pub edition: i64,
    pub tax_minor: i64,
    pub monthly_tax_minor: i64,
    pub chart_id: String,
    pub source_fingerprint: String,
    pub status: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub remittance_id: Option<String>,
    pub remittance_version: Option<i64>,
    pub remittance_status: Option<String>,
    pub bank_transaction_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingBankCandidate {
    pub id: String,
    pub version: i64,
    pub transaction_date: String,
    pub external_id: String,
    pub amount_minor: i64,
    pub bank_account: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithholdingMonthWorkspace {
    pub packages: Vec<WithholdingPackage>,
    pub banks: Vec<WithholdingBankCandidate>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

fn thai_sha_ok(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn thai_tax_id_ok(value: &str) -> bool {
    value.len() == 13 && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn thai_document_of(row: &Value) -> Option<ThaiDocument> {
    let kind = req_text(row, "document_kind").filter(|value| {
        matches!(value.as_str(), "withholding_certificate" | "tax_invoice")
    })?;
    Some(ThaiDocument {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        company_id: req_text(row, "company_id").filter(|value| !value.is_empty())?,
        kind,
        document_number: req_text(row, "document_number").filter(|value| !value.is_empty())?,
        issue_date: req_text(row, "issue_date").filter(|value| valid_date(value))?,
        payment_id: opt_text(row, "payment_id")?,
        invoice_id: opt_text(row, "invoice_id")?,
        assessment_id: opt_text(row, "assessment_id")?,
        previous_document_id: opt_text(row, "previous_document_id")?,
        edition: req_minor(row, "edition").filter(|value| *value >= 1)?,
        payer_identity_id: req_text(row, "payer_identity_id").filter(|value| !value.is_empty())?,
        payee_identity_id: req_text(row, "payee_identity_id").filter(|value| !value.is_empty())?,
        source_fingerprint: req_text(row, "source_fingerprint")
            .filter(|value| thai_sha_ok(value))?,
        export_sha256: req_text(row, "export_sha256").filter(|value| thai_sha_ok(value))?,
        reason: req_text(row, "reason")?,
        issued_by: req_text(row, "issued_by").filter(|value| !value.is_empty())?,
        created_at: req_minor(row, "created_at").filter(|value| *value >= 0)?,
    })
}

fn thai_document_party_of(row: &Value) -> Option<ThaiDocumentParty> {
    Some(ThaiDocumentParty {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        legal_name: req_text(row, "legal_name").filter(|value| !value.is_empty())?,
        tax_id: req_text(row, "tax_id").filter(|value| thai_tax_id_ok(value))?,
        address: req_text(row, "address")?,
        branch_code: req_text(row, "branch_code").filter(|value| {
            value.len() == 5 && value.bytes().all(|byte| byte.is_ascii_digit())
        })?,
        signer_name: opt_text(row, "signer_name")?,
    })
}

fn thai_document_item_of(row: &Value) -> Option<ThaiDocumentItem> {
    let opt_minor = |key: &str| -> Option<Option<i64>> {
        match row.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(_) => req_minor(row, key).filter(|value| *value >= 0).map(Some),
        }
    };
    Some(ThaiDocumentItem {
        description: req_text(row, "description").filter(|value| !value.is_empty())?,
        quantity: opt_text(row, "quantity")?,
        unit_price_minor: opt_minor("unitPriceMinor")?,
        income_minor: req_minor(row, "incomeMinor").filter(|value| *value >= 0)?,
        tax_minor: req_minor(row, "taxMinor").filter(|value| *value >= 0)?,
        section: opt_text(row, "section")?,
        category: opt_text(row, "category")?,
        rate_bps: opt_minor("rateBps")?,
    })
}

fn thai_document_snapshot_of(row: &Value) -> Option<ThaiDocumentSnapshot> {
    if req_text(row, "schema").as_deref() != Some("finance.thai.document.v1") {
        return None;
    }
    let kind = req_text(row, "kind").filter(|value| {
        matches!(value.as_str(), "withholding_certificate" | "tax_invoice")
    })?;
    let form_kind = opt_text(row, "formKind")?;
    if form_kind.as_deref().is_some_and(|value| !matches!(value, "PND3" | "PND53")) {
        return None;
    }
    let payment_date = opt_text(row, "paymentDate")?;
    if payment_date.as_deref().is_some_and(|value| !valid_date(value)) {
        return None;
    }
    Some(ThaiDocumentSnapshot {
        kind,
        document_number: req_text(row, "documentNumber").filter(|value| !value.is_empty())?,
        issue_date: req_text(row, "issueDate").filter(|value| valid_date(value))?,
        payment_date,
        form_kind,
        payer: thai_document_party_of(row.get("payer")?)?,
        payee: thai_document_party_of(row.get("payee")?)?,
        income_minor: req_minor(row, "incomeMinor").filter(|value| *value >= 0)?,
        tax_minor: req_minor(row, "taxMinor").filter(|value| *value >= 0)?,
        gross_minor: req_minor(row, "grossMinor").filter(|value| *value >= 0)?,
        items: tax_rows(row, "items", thai_document_item_of)?,
        edition: req_minor(row, "edition").filter(|value| *value >= 1)?,
        reason: req_text(row, "reason")?,
        previous_document_number: opt_text(row, "previousDocumentNumber")?,
    })
}

fn thai_document_event_of(row: &Value) -> Option<ThaiDocumentEvent> {
    Some(ThaiDocumentEvent {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        company_id: req_text(row, "company_id").filter(|value| !value.is_empty())?,
        document_id: req_text(row, "document_id").filter(|value| !value.is_empty())?,
        action: req_text(row, "action")
            .filter(|value| matches!(value.as_str(), "issued" | "superseded" | "cancelled"))?,
        replacement_document_id: opt_text(row, "replacement_document_id")?,
        reason: req_text(row, "reason")?,
        actor_id: req_text(row, "actor_id").filter(|value| !value.is_empty())?,
        created_at: req_minor(row, "created_at").filter(|value| *value >= 0)?,
    })
}

fn thai_document_change_of(row: &Value) -> Option<ThaiDocumentChange> {
    let change = ThaiDocumentChange {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        company_id: req_text(row, "company_id").filter(|value| !value.is_empty())?,
        document_id: req_text(row, "document_id").filter(|value| !value.is_empty())?,
        corrected_payer_identity_id: req_text(row, "corrected_payer_identity_id")
            .filter(|value| !value.is_empty())?,
        corrected_payee_identity_id: req_text(row, "corrected_payee_identity_id")
            .filter(|value| !value.is_empty())?,
        issue_date: req_text(row, "issue_date").filter(|value| valid_date(value))?,
        reason: req_text(row, "reason")?,
        status: req_text(row, "status")
            .filter(|value| matches!(value.as_str(), "draft" | "issued" | "rejected" | "cancelled"))?,
        replacement_document_id: opt_text(row, "replacement_document_id")?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    };
    if change.status == "issued"
        && (change.replacement_document_id.is_none() || change.reviewed_by.is_none())
    {
        return None;
    }
    Some(change)
}

fn thai_document_identity_of(row: &Value) -> Option<ThaiDocumentIdentity> {
    Some(ThaiDocumentIdentity {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        party_id: opt_text(row, "party_id")?,
        legal_name: req_text(row, "legal_name").filter(|value| !value.is_empty())?,
        tax_id: req_text(row, "tax_id").filter(|value| thai_tax_id_ok(value))?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn thai_source_bound(row: &Value, key: &str, want: &Option<String>) -> bool {
    match row.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) if !value.is_empty() => want.as_deref() == Some(value.as_str()),
        Some(Value::String(_)) => true,
        Some(_) => false,
    }
}

fn thai_document_detail_of(
    data: &Value,
    id: &str,
    company: Option<&str>,
    access: Access,
    viewer_id: Option<String>,
) -> Result<ThaiDocumentDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed thai document detail".into());
    let document = thai_document_of(data.get("document").ok_or_else(malformed)?)
        .ok_or_else(malformed)?;
    if document.id != id {
        return Err(malformed());
    }
    if company.is_some_and(|want| want != document.company_id.as_str()) {
        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
    }
    let kind_ok = if document.kind == "withholding_certificate" {
        document.payment_id.is_some() && document.assessment_id.is_some()
    } else {
        document.invoice_id.is_some()
    };
    if !kind_ok {
        return Err(malformed());
    }
    let snapshot_raw = data.get("snapshot").ok_or_else(malformed)?;
    let snapshot = thai_document_snapshot_of(snapshot_raw).ok_or_else(malformed)?;
    if snapshot.kind != document.kind
        || snapshot.document_number != document.document_number
        || snapshot.issue_date != document.issue_date
        || snapshot.edition != document.edition
        || snapshot.payer.id != document.payer_identity_id
        || snapshot.payee.id != document.payee_identity_id
        || snapshot.items.is_empty()
        || document.previous_document_id.is_some() != snapshot.previous_document_number.is_some()
    {
        return Err(malformed());
    }
    let source = snapshot_raw.get("source").ok_or_else(malformed)?;
    if !thai_source_bound(source, "paymentId", &document.payment_id)
        || !thai_source_bound(source, "invoiceId", &document.invoice_id)
        || !thai_source_bound(source, "assessmentId", &document.assessment_id)
    {
        return Err(malformed());
    }
    let events = tax_rows(data, "events", thai_document_event_of).ok_or_else(malformed)?;
    if events
        .iter()
        .any(|event| event.document_id != id || event.company_id != document.company_id)
    {
        return Err(malformed());
    }
    let changes = tax_rows(data, "changes", thai_document_change_of).ok_or_else(malformed)?;
    if changes
        .iter()
        .any(|change| change.document_id != id || change.company_id != document.company_id)
    {
        return Err(malformed());
    }
    let identities = tax_rows(data, "identities", thai_document_identity_of)
        .ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if events.iter().any(|event| !seen.insert(event.id.clone()))
        || changes.iter().any(|change| !seen.insert(change.id.clone()))
        || identities.iter().any(|identity| !seen.insert(identity.id.clone()))
    {
        return Err(malformed());
    }
    let source_party_id = match data.get("sourcePartyId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(_) => return Err(malformed()),
    };
    Ok(ThaiDocumentDetail {
        document,
        snapshot,
        source_party_id,
        events,
        changes,
        identities,
        access,
        viewer_id,
    })
}

fn thai_rule_pack_of(data: &Value) -> Option<(String, bool)> {
    let pack = data.get("rulePack")?;
    if req_text(pack, "adapter").as_deref() != Some("thai-domestic-nonpayroll-wht-v1")
        || req_text(pack, "filingMode").as_deref() != Some("ordinary")
    {
        return None;
    }
    let version = req_text(pack, "version").filter(|value| !value.is_empty())?;
    let from = req_text(pack, "effectiveFrom").filter(|value| valid_date(value))?;
    let to = req_text(pack, "effectiveTo").filter(|value| valid_date(value))?;
    let currency = req_text(pack, "currency")
        .filter(|value| value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_alphabetic()))?;
    if from > to || currency != "THB" {
        return None;
    }
    Some((version, pack.get("certified")?.as_bool()?))
}

fn thai_tax_identity_status_ok(value: &str) -> bool {
    matches!(value, "draft" | "approved" | "rejected" | "cancelled" | "superseded")
}

fn thai_tax_identity_of(row: &Value) -> Option<ThaiTaxIdentity> {
    let branch = req_text(row, "branch_code")?;
    if !(branch.len() == 5 && branch.bytes().all(|byte| byte.is_ascii_digit())) {
        return None;
    }
    let effective_from = req_text(row, "effective_from").filter(|value| valid_date(value))?;
    let effective_to = req_text(row, "effective_to").filter(|value| valid_date(value))?;
    if effective_from > effective_to {
        return None;
    }
    let status = req_text(row, "status").filter(|value| thai_tax_identity_status_ok(value))?;
    let signature_sha256 = opt_text(row, "signature_sha256")?;
    if signature_sha256
        .as_deref()
        .is_some_and(|value| !thai_sha_ok(value))
    {
        return None;
    }
    let reviewed_by = opt_text(row, "reviewed_by")?;
    if matches!(status.as_str(), "approved" | "superseded") && reviewed_by.is_none() {
        return None;
    }
    Some(ThaiTaxIdentity {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        party_id: opt_text(row, "party_id")?,
        legal_name: req_text(row, "legal_name").filter(|value| !value.is_empty())?,
        tax_id: req_text(row, "tax_id").filter(|value| thai_tax_id_ok(value))?,
        address: req_text(row, "address").filter(|value| !value.is_empty())?,
        branch_code: branch,
        entity_kind: req_text(row, "entity_kind")
            .filter(|value| matches!(value.as_str(), "domestic_company" | "resident_individual"))?,
        vat_registered: row.get("vat_registered")?.as_bool()?,
        vat_registration_evidence: opt_text(row, "vat_registration_evidence")?,
        effective_from,
        effective_to,
        previous_identity_id: opt_text(row, "previous_identity_id")?,
        signer_name: opt_text(row, "signer_name")?,
        signer_authority: opt_text(row, "signer_authority")?,
        signature_link_id: opt_text(row, "signature_link_id")?,
        signature_sha256,
        rule_pack_version: req_text(row, "rule_pack_version")
            .filter(|value| !value.is_empty())?,
        evidence_ref: req_text(row, "evidence_ref").filter(|value| !value.is_empty())?,
        status,
        created_by: req_text(row, "created_by").filter(|value| !value.is_empty())?,
        reviewed_by,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn thai_tax_party_of(row: &Value) -> Option<ThaiTaxParty> {
    Some(ThaiTaxParty {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        kind: req_text(row, "kind").filter(|value| !value.is_empty())?,
    })
}

fn thai_tax_identity_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
    company: Option<&str>,
) -> Result<ThaiTaxIdentityWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed thai tax identities".into());
    let (rule_pack_version, rule_pack_certified) =
        thai_rule_pack_of(data).ok_or_else(malformed)?;
    let identities = tax_rows(data, "identities", thai_tax_identity_of).ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if identities.iter().any(|identity| !seen.insert(identity.id.as_str())) {
        return Err(malformed());
    }
    let parties = tax_rows(data, "parties", thai_tax_party_of).ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if parties.iter().any(|party| !seen.insert(party.id.as_str())) {
        return Err(malformed());
    }
    let _ = company;
    Ok(ThaiTaxIdentityWorkspace {
        identities,
        parties,
        rule_pack_version,
        rule_pack_certified,
        access,
        viewer_id,
    })
}

fn withholding_identity_of(row: &Value) -> Option<WithholdingIdentity> {
    Some(WithholdingIdentity {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        party_id: opt_text(row, "party_id")?,
        legal_name: req_text(row, "legal_name").filter(|value| !value.is_empty())?,
        tax_id: req_text(row, "tax_id").filter(|value| thai_tax_id_ok(value))?,
        status: req_text(row, "status").filter(|value| value == "approved")?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn withholding_assessment_of(row: &Value) -> Option<WithholdingAssessment> {
    let gross = req_minor(row, "gross_minor").filter(|value| *value > 0)?;
    let income = req_minor(row, "income_minor").filter(|value| *value > 0)?;
    let tax = req_minor(row, "tax_minor").filter(|value| *value >= 0 && *value < gross)?;
    if income > gross {
        return None;
    }
    Some(WithholdingAssessment {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        payment_id: req_text(row, "payment_id").filter(|value| !value.is_empty())?,
        payment_number: req_text(row, "payment_number")
            .filter(|value| !value.is_empty())?,
        payment_status: req_text(row, "payment_status")
            .filter(|value| !value.is_empty())?,
        payer_identity_id: req_text(row, "payer_identity_id")
            .filter(|value| !value.is_empty())?,
        payer_identity_version: req_minor(row, "payer_identity_version")
            .filter(|value| *value >= 1)?,
        payee_identity_id: req_text(row, "payee_identity_id")
            .filter(|value| !value.is_empty())?,
        payee_identity_version: req_minor(row, "payee_identity_version")
            .filter(|value| *value >= 1)?,
        liability_account_id: req_text(row, "liability_account_id")
            .filter(|value| !value.is_empty())?,
        liability_account_version: req_minor(row, "liability_account_version")
            .filter(|value| *value >= 1)?,
        payment_date: req_text(row, "payment_date").filter(|value| valid_date(value))?,
        form_kind: req_text(row, "form_kind")
            .filter(|value| matches!(value.as_str(), "PND3" | "PND53"))?,
        gross_minor: gross,
        income_minor: income,
        tax_minor: tax,
        source_fingerprint: req_text(row, "source_fingerprint")
            .filter(|value| thai_sha_ok(value))?,
        rule_pack_version: req_text(row, "rule_pack_version")
            .filter(|value| !value.is_empty())?,
        rule_pack_digest: req_text(row, "rule_pack_digest")
            .filter(|value| thai_sha_ok(value))?,
        status: req_text(row, "status").filter(|value| {
            matches!(
                value.as_str(),
                "draft" | "approved" | "rejected" | "cancelled" | "consumed" | "reversed"
            )
        })?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn withholding_document_of(row: &Value) -> Option<WithholdingDocument> {
    Some(WithholdingDocument {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        document_number: req_text(row, "document_number")
            .filter(|value| !value.is_empty())?,
        document_kind: req_text(row, "document_kind").filter(|value| {
            matches!(value.as_str(), "withholding_certificate" | "tax_invoice")
        })?,
        payment_id: opt_text(row, "payment_id")?,
        invoice_id: opt_text(row, "invoice_id")?,
        issue_date: req_text(row, "issue_date").filter(|value| valid_date(value))?,
        edition: req_minor(row, "edition").filter(|value| *value >= 1)?,
        previous_document_id: opt_text(row, "previous_document_id")?,
        export_sha256: req_text(row, "export_sha256").filter(|value| thai_sha_ok(value))?,
    })
}

fn withholding_account_of(row: &Value) -> Option<WithholdingAccount> {
    Some(WithholdingAccount {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
    })
}

fn withholding_payment_of(row: &Value) -> Option<WithholdingPayment> {
    Some(WithholdingPayment {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        company_id: opt_text(row, "company_id")?,
        payment_number: req_text(row, "payment_number")
            .filter(|value| !value.is_empty())?,
        party_id: req_text(row, "party_id").filter(|value| !value.is_empty())?,
        amount_minor: req_minor(row, "amount_minor").filter(|value| *value >= 1)?,
        currency: req_text(row, "currency")
            .filter(|value| value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_alphabetic()))?,
        status: req_text(row, "status").filter(|value| !value.is_empty())?,
    })
}

fn withholding_invoice_line_of(row: &Value) -> Option<WithholdingInvoiceLine> {
    Some(WithholdingInvoiceLine {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        description: req_text(row, "description")?,
        subtotal_minor: req_minor(row, "subtotal_minor")?,
        tax_minor: req_minor(row, "tax_minor")?,
    })
}

fn withholding_invoice_of(row: &Value) -> Option<WithholdingInvoice> {
    Some(WithholdingInvoice {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        invoice_number: req_text(row, "invoice_number")
            .filter(|value| !value.is_empty())?,
        subtotal_minor: req_minor(row, "subtotal_minor")?,
        tax_minor: req_minor(row, "tax_minor")?,
        total_minor: req_minor(row, "total_minor")?,
        outstanding_minor: req_minor(row, "outstanding_minor")?,
        line_revision: req_minor(row, "line_revision").filter(|value| *value >= 1)?,
        lines: tax_rows(row, "lines", withholding_invoice_line_of)?,
    })
}

fn withholding_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
    company: Option<&str>,
    payment_id: Option<&str>,
) -> Result<WithholdingWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed withholding workspace".into());
    let (rule_pack_version, rule_pack_certified) =
        thai_rule_pack_of(data).ok_or_else(malformed)?;
    let identities =
        tax_rows(data, "identities", withholding_identity_of).ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if identities.iter().any(|row| !seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    let raw_assessments = data
        .get("assessments")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    for row in raw_assessments {
        let owner = req_text(row, "company_id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?;
        if company != Some(owner.as_str()) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
    }
    let assessments =
        tax_rows(data, "assessments", withholding_assessment_of).ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if assessments.iter().any(|row| !seen.insert(row.id.as_str()))
        || assessments.iter().any(|row| {
            payment_id.is_some_and(|want| row.payment_id != want)
        })
    {
        return Err(malformed());
    }
    let documents =
        tax_rows(data, "documents", withholding_document_of).ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if documents.iter().any(|row| !seen.insert(row.id.as_str()))
        || documents.iter().any(|row| {
            payment_id.is_some_and(|want| row.payment_id.as_deref() != Some(want))
        })
    {
        return Err(malformed());
    }
    let accounts = tax_rows(data, "accounts", withholding_account_of).ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if accounts.iter().any(|row| !seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    let payment = match data.get("payment") {
        None | Some(Value::Null) => {
            if payment_id.is_some() {
                return Err(malformed());
            }
            None
        }
        Some(row) => Some(withholding_payment_of(row).ok_or_else(malformed)?),
    };
    if let Some(found) = &payment {
        if payment_id != Some(found.id.as_str())
            || found
                .company_id
                .as_deref()
                .is_some_and(|owner| company.is_some_and(|want| want != owner))
        {
            return Err(malformed());
        }
    }
    let invoices =
        tax_rows(data, "invoices", withholding_invoice_of).ok_or_else(malformed)?;
    if payment.is_none() && !invoices.is_empty() {
        return Err(malformed());
    }
    let mut seen = std::collections::HashSet::new();
    if invoices.iter().any(|row| !seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    Ok(WithholdingWorkspace {
        identities,
        assessments,
        documents,
        accounts,
        payment,
        invoices,
        rule_pack_version,
        rule_pack_certified,
        access,
        viewer_id,
    })
}

fn withholding_package_of(row: &Value) -> Option<WithholdingPackage> {
    let tax_minor = req_minor(row, "tax_minor").filter(|value| *value > 0)?;
    let monthly = req_minor(row, "monthly_tax_minor").filter(|value| *value >= tax_minor)?;
    let remittance_id = opt_text(row, "remittance_id")?;
    let remittance_version = match row.get("remittance_version") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().filter(|number| *number >= 1)?),
    };
    let remittance_status = opt_text(row, "remittance_status")?;
    let bank_transaction_id = opt_text(row, "bank_transaction_id")?;
    let remitted = [
        remittance_id.is_some(),
        remittance_version.is_some(),
        remittance_status.is_some(),
        bank_transaction_id.is_some(),
    ];
    if remitted.iter().any(|flag| *flag) && !remitted.iter().all(|flag| *flag) {
        return None;
    }
    if remittance_status
        .as_deref()
        .is_some_and(|status| !matches!(status, "confirmed" | "reversed"))
    {
        return None;
    }
    Some(WithholdingPackage {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        month: req_text(row, "month").filter(|value| tax_month_ok(value))?,
        form_kind: req_text(row, "form_kind")
            .filter(|value| matches!(value.as_str(), "PND3" | "PND53"))?,
        previous_package_id: opt_text(row, "previous_package_id")?,
        edition: req_minor(row, "edition").filter(|value| *value >= 1)?,
        tax_minor,
        monthly_tax_minor: monthly,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        source_fingerprint: req_text(row, "source_fingerprint")
            .filter(|value| thai_sha_ok(value))?,
        status: req_text(row, "status").filter(|value| {
            matches!(
                value.as_str(),
                "draft" | "approved" | "rejected" | "cancelled" | "settled" | "reversed"
            )
        })?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        remittance_id,
        remittance_version,
        remittance_status,
        bank_transaction_id,
    })
}

fn withholding_bank_candidate_of(row: &Value) -> Option<WithholdingBankCandidate> {
    Some(WithholdingBankCandidate {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        transaction_date: req_text(row, "transaction_date")
            .filter(|value| valid_date(value))?,
        external_id: req_text(row, "external_id")?,
        amount_minor: req_minor(row, "amount_minor")?,
        bank_account: req_text(row, "bank_account")
            .filter(|value| !value.is_empty())?,
    })
}

fn withholding_month_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
    company: Option<&str>,
) -> Result<WithholdingMonthWorkspace, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed withholding month workspace".into());
    let raw_packages = data
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    for row in raw_packages {
        let owner = req_text(row, "company_id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?;
        if company != Some(owner.as_str()) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
    }
    let packages =
        tax_rows(data, "packages", withholding_package_of).ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if packages.iter().any(|row| !seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    let banks = tax_rows(data, "banks", withholding_bank_candidate_of).ok_or_else(malformed)?;
    let mut seen = std::collections::HashSet::new();
    if banks.iter().any(|row| !seen.insert(row.id.as_str())) {
        return Err(malformed());
    }
    Ok(WithholdingMonthWorkspace {
        packages,
        banks,
        access,
        viewer_id,
    })
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn thai_document_detail(
        &self,
        id: &str,
    ) -> Result<Option<ThaiDocumentDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("thai document id is required".into()));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let suffix = format!("/thai-documents/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["THAI_DOCUMENT_NOT_FOUND"])? else {
            if !self.stamp_live(&stamp) {
                return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
            }
            return Ok(None);
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        tax_context_of(&reply.body, company.as_deref(), self.context_user.as_deref())?;
        Ok(Some(thai_document_detail_of(
            &data_of(&reply.body)?,
            id,
            company.as_deref(),
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    pub(super) fn thai_tax_identity_workspace(
        &self,
    ) -> Result<ThaiTaxIdentityWorkspace, FinanceError> {
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let reply = self.get("/tax-identities")?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        tax_context_of(&reply.body, company.as_deref(), self.context_user.as_deref())?;
        thai_tax_identity_workspace_of(
            &data_of(&reply.body)?,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
            company.as_deref(),
        )
    }

    pub(super) fn withholding_workspace(
        &self,
        payment_id: Option<&str>,
    ) -> Result<WithholdingWorkspace, FinanceError> {
        let payment_id = payment_id.map(str::trim).filter(|value| !value.is_empty());
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let suffix = match payment_id {
            Some(payment) => format!("/withholding?paymentId={}", escape(payment)),
            None => "/withholding".to_owned(),
        };
        let reply = self.get(&suffix)?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        tax_context_of(&reply.body, company.as_deref(), self.context_user.as_deref())?;
        withholding_workspace_of(
            &data_of(&reply.body)?,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
            company.as_deref(),
            payment_id,
        )
    }

    pub(super) fn withholding_month_workspace(
        &self,
    ) -> Result<WithholdingMonthWorkspace, FinanceError> {
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let reply = self.get("/withholding-months")?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        tax_context_of(&reply.body, company.as_deref(), self.context_user.as_deref())?;
        withholding_month_workspace_of(
            &data_of(&reply.body)?,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
            company.as_deref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{FinancePort, Fut, Invoice, InvoicePage, Journal, JournalPage};
    use erpx_client::{Context, Transport, TransportResponse};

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

    fn thai_document_body() -> String {
        serde_json::json!({
            "data": {
                "document": {
                    "id": "doc-1",
                    "company_id": "co-1",
                    "document_kind": "withholding_certificate",
                    "document_number": "WHT-2026-1",
                    "issue_date": "2026-02-01",
                    "payment_id": "pay-1",
                    "invoice_id": serde_json::Value::Null,
                    "assessment_id": "assess-1",
                    "previous_document_id": serde_json::Value::Null,
                    "edition": 1,
                    "payer_identity_id": "identity-payer",
                    "payee_identity_id": "identity-payee",
                    "source_fingerprint": "a".repeat(64),
                    "snapshot_json": "{}",
                    "export_sha256": "b".repeat(64),
                    "reason": "Monthly withholding",
                    "issued_by": "user-1",
                    "command_id": "cmd-1",
                    "created_at": 1700000000
                },
                "snapshot": {
                    "schema": "finance.thai.document.v1",
                    "kind": "withholding_certificate",
                    "documentNumber": "WHT-2026-1",
                    "issueDate": "2026-02-01",
                    "paymentDate": "2026-02-01",
                    "formKind": "PND53",
                    "payer": {"id": "identity-payer", "legal_name": "Acme Co", "tax_id": "1234567890123", "address": "1 Road", "branch_code": "00000", "signer_name": "Ada"},
                    "payee": {"id": "identity-payee", "legal_name": "Bee Co", "tax_id": "1098765432109", "address": "2 Road", "branch_code": "00001", "signer_name": serde_json::Value::Null},
                    "incomeMinor": 100000,
                    "taxMinor": 3000,
                    "grossMinor": 103000,
                    "items": [{"description": "Service fee", "incomeMinor": 100000, "taxMinor": 3000, "section": "40(8)", "category": "service", "rateBps": 300}],
                    "source": {"paymentId": "pay-1", "assessmentId": "assess-1", "rulePackVersion": "TH-WHT-2026-10-03-r1", "rulePackDigest": "abc"},
                    "edition": 1,
                    "reason": "Monthly withholding"
                },
                "sourcePartyId": "party-1",
                "events": [{"id": "evt-1", "document_id": "doc-1", "company_id": "co-1", "action": "issued", "replacement_document_id": serde_json::Value::Null, "reason": "Issued", "actor_id": "user-1", "command_id": "cmd-1", "created_at": 1700000000}],
                "changes": [{"id": "change-1", "company_id": "co-1", "document_id": "doc-1", "corrected_payer_identity_id": "identity-payer", "corrected_payee_identity_id": "identity-payee", "issue_date": "2026-02-02", "reason": "Correct identity", "source_fingerprint": "a".repeat(64), "source_snapshot_json": "{}", "status": "draft", "replacement_document_id": serde_json::Value::Null, "prepared_by": "user-1", "reviewed_by": serde_json::Value::Null, "reviewed_at": serde_json::Value::Null, "version": 1, "created_at": 1700000001, "updated_at": 1700000001}],
                "identities": [
                    {"id": "identity-payer", "party_id": serde_json::Value::Null, "legal_name": "Acme Co", "tax_id": "1234567890123", "version": 2},
                    {"id": "identity-payee", "party_id": "party-1", "legal_name": "Bee Co", "tax_id": "1098765432109", "version": 1}
                ]
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9", "companyId": "co-1", "role": "accountant"}
        })
        .to_string()
    }

    fn thai_context_port(body: String) -> HttpFinancePort<QueueFake> {
        let (port, _seen) = get_port(vec![reply(&body)]);
        port.with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9")
    }

    #[test]
    fn thai_document_detail_parses_and_binds_identity_and_context() {
        let (port, seen) = get_port(vec![reply(&thai_document_body())]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let detail = run(port.get_thai_document_detail("doc-1"))
            .expect("read")
            .expect("found");
        assert_eq!(detail.document.id, "doc-1");
        assert_eq!(detail.document.company_id, "co-1");
        assert_eq!(detail.document.kind, "withholding_certificate");
        assert_eq!(detail.document.document_number, "WHT-2026-1");
        assert_eq!(detail.document.edition, 1);
        assert_eq!(detail.document.export_sha256.len(), 64);
        assert_eq!(detail.snapshot.payer.legal_name, "Acme Co");
        assert_eq!(detail.snapshot.payee.tax_id, "1098765432109");
        assert_eq!(detail.snapshot.items.len(), 1);
        assert_eq!(detail.snapshot.items[0].description, "Service fee");
        assert_eq!(detail.snapshot.items[0].rate_bps, Some(300));
        assert_eq!(detail.snapshot.form_kind.as_deref(), Some("PND53"));
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.events[0].action, "issued");
        assert_eq!(detail.changes.len(), 1);
        assert_eq!(detail.changes[0].status, "draft");
        assert_eq!(detail.identities.len(), 2);
        assert_eq!(detail.identities[1].party_id.as_deref(), Some("party-1"));
        assert_eq!(detail.source_party_id.as_deref(), Some("party-1"));
        assert!(detail.access.read);
        assert!(!detail.access.can_write());
        assert_eq!(detail.viewer_id.as_deref(), Some("user-9"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/thai-documents/doc-1"), "{}", calls[0]);
    }

    #[test]
    fn thai_document_detail_not_found_denied_and_blank_stays_local() {
        let (port, _seen) = get_port(vec![err_reply(404, "THAI_DOCUMENT_NOT_FOUND", "Not found.")]);
        assert_eq!(run(port.get_thai_document_detail("doc-9")).expect("read"), None);
        let (port, _seen) = get_port(vec![err_reply(
            403,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        )]);
        assert_eq!(
            run(port.get_thai_document_detail("doc-1")).expect_err("denied"),
            FinanceError::Forbidden("Finance read permission is required.".to_owned())
        );
        let (port, seen) = get_port(vec![reply(&thai_document_body())]);
        assert_eq!(
            run(port.get_thai_document_detail("  ")).expect_err("blank"),
            FinanceError::Invalid("thai document id is required".into())
        );
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn thai_document_detail_mismatched_identity_and_context_fail_closed() {
        let malformed = FinanceError::Unavailable("malformed thai document detail".into());
        let mut wrong_id: Value = serde_json::from_str(&thai_document_body()).expect("body");
        wrong_id["data"]["document"]["id"] = serde_json::json!("doc-2");
        let port = thai_context_port(wrong_id.to_string());
        assert_eq!(run(port.get_thai_document_detail("doc-1")).expect_err("wrong id"), malformed);
        let mut wrong_number: Value = serde_json::from_str(&thai_document_body()).expect("body");
        wrong_number["data"]["snapshot"]["documentNumber"] = serde_json::json!("WHT-2026-9");
        let port = thai_context_port(wrong_number.to_string());
        assert_eq!(
            run(port.get_thai_document_detail("doc-1")).expect_err("wrong number"),
            malformed
        );
        let mut wrong_source: Value = serde_json::from_str(&thai_document_body()).expect("body");
        wrong_source["data"]["snapshot"]["source"]["paymentId"] = serde_json::json!("pay-2");
        let port = thai_context_port(wrong_source.to_string());
        assert_eq!(
            run(port.get_thai_document_detail("doc-1")).expect_err("wrong source"),
            malformed
        );
        let mut foreign_event: Value = serde_json::from_str(&thai_document_body()).expect("body");
        foreign_event["data"]["events"][0]["company_id"] = serde_json::json!("co-2");
        let port = thai_context_port(foreign_event.to_string());
        assert_eq!(
            run(port.get_thai_document_detail("doc-1")).expect_err("foreign event"),
            malformed
        );
        let mut foreign: Value = serde_json::from_str(&thai_document_body()).expect("body");
        foreign["data"]["document"]["company_id"] = serde_json::json!("co-2");
        let port = thai_context_port(foreign.to_string());
        assert_eq!(
            run(port.get_thai_document_detail("doc-1")).expect_err("foreign company"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        let mut wrong_user: Value = serde_json::from_str(&thai_document_body()).expect("body");
        wrong_user["context"]["userId"] = serde_json::json!("user-2");
        let port = thai_context_port(wrong_user.to_string());
        assert_eq!(
            run(port.get_thai_document_detail("doc-1")).expect_err("wrong user"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        let mut wrong_company: Value = serde_json::from_str(&thai_document_body()).expect("body");
        wrong_company["context"]["companyId"] = serde_json::json!("co-2");
        let port = thai_context_port(wrong_company.to_string());
        assert_eq!(
            run(port.get_thai_document_detail("doc-1")).expect_err("wrong envelope company"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        let mut missing_user: Value = serde_json::from_str(&thai_document_body()).expect("body");
        missing_user["context"].as_object_mut().expect("context").remove("userId");
        let port = thai_context_port(missing_user.to_string());
        assert_eq!(
            run(port.get_thai_document_detail("doc-1")).expect_err("missing envelope user"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
    }

    fn thai_rule_pack_json() -> serde_json::Value {
        serde_json::json!({
            "adapter": "thai-domestic-nonpayroll-wht-v1",
            "version": "TH-WHT-2026-10-03-r1",
            "effectiveFrom": "2026-01-01",
            "effectiveTo": "2026-12-31",
            "currency": "THB",
            "filingMode": "ordinary",
            "certified": false,
            "sources": [],
            "ordinaryVat": {"effectiveFrom": "2025-10-01", "effectiveTo": "2027-09-30", "rateBps": 700},
            "rates": {}
        })
    }

    fn thai_tax_identity_body() -> String {
        serde_json::json!({
            "data": {
                "identities": [{
                    "id": "identity-1", "party_id": null, "legal_name": "Acme Co",
                    "tax_id": "1234567890123", "address": "1 Road", "branch_code": "00000",
                    "entity_kind": "domestic_company", "vat_registered": true,
                    "vat_registration_evidence": null, "effective_from": "2026-01-01",
                    "effective_to": "2026-12-31", "previous_identity_id": null,
                    "signer_name": null, "signer_authority": null, "signature_link_id": null,
                    "signature_sha256": null, "rule_pack_version": "TH-WHT-2026-10-03-r1",
                    "evidence_ref": "ev-1", "status": "approved", "created_by": "user-1",
                    "reviewed_by": "user-2", "version": 2
                }],
                "parties": [{"id": "party-1", "name": "Bee Co", "kind": "supplier"}],
                "signatures": [],
                "rulePack": thai_rule_pack_json()
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9", "companyId": "co-1", "role": "accountant"}
        })
        .to_string()
    }

    fn withholding_body(payment_scoped: bool) -> String {
        let sha = "a".repeat(64);
        let payment = if payment_scoped {
            serde_json::json!({
                "id": "pay-1", "company_id": "co-1", "payment_number": "PAY-1",
                "party_id": "party-1", "amount_minor": 103000, "currency": "THB",
                "status": "approved"
            })
        } else {
            serde_json::Value::Null
        };
        let invoices = if payment_scoped {
            serde_json::json!([{
                "id": "inv-1", "invoice_number": "INV-1", "subtotal_minor": 100000,
                "tax_minor": 7000, "total_minor": 107000, "outstanding_minor": 107000,
                "line_revision": 2,
                "lines": [{"id": "line-1", "description": "Service", "subtotal_minor": 100000, "tax_minor": 7000}]
            }])
        } else {
            serde_json::json!([])
        };
        serde_json::json!({
            "data": {
                "identities": [{
                    "id": "identity-1", "party_id": null, "legal_name": "Acme Co",
                    "tax_id": "1234567890123", "status": "approved", "version": 2
                }],
                "assessments": [{
                    "id": "assess-1", "company_id": "co-1", "payment_id": "pay-1",
                    "payment_version": 3, "payer_identity_id": "identity-1",
                    "payer_identity_version": 2, "payee_identity_id": "identity-2",
                    "payee_identity_version": 1, "liability_account_id": "acct-1",
                    "liability_account_version": 1, "payment_date": "2026-02-01",
                    "form_kind": "PND53", "gross_minor": 103000, "income_minor": 100000,
                    "tax_minor": 3000, "source_fingerprint": sha,
                    "source_snapshot_json": "{}", "rule_pack_version": "TH-WHT-2026-10-03-r1",
                    "rule_pack_digest": sha, "classification_evidence": "ev",
                    "status": "draft", "prepared_by": "user-1", "reviewed_by": null,
                    "version": 1, "payment_number": "PAY-1", "payment_status": "approved"
                }],
                "documents": [{
                    "id": "doc-1", "document_number": "WHT-2026-1",
                    "document_kind": "withholding_certificate", "payment_id": "pay-1",
                    "invoice_id": null, "issue_date": "2026-02-02", "edition": 1,
                    "previous_document_id": null, "export_sha256": sha
                }],
                "accounts": [{"id": "acct-1", "code": "2100", "name": "WHT payable", "chart_id": "chart-1"}],
                "payment": payment,
                "invoices": invoices,
                "rulePack": thai_rule_pack_json()
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9", "companyId": "co-1", "role": "accountant"}
        })
        .to_string()
    }

    fn withholding_month_body() -> String {
        let sha = "b".repeat(64);
        serde_json::json!({
            "data": {
                "packages": [{
                    "id": "pkg-1", "company_id": "co-1", "month": "2026-02",
                    "form_kind": "PND53", "previous_package_id": null, "edition": 1,
                    "tax_minor": 3000, "monthly_tax_minor": 3000, "chart_id": "chart-1",
                    "source_fingerprint": sha, "snapshot_json": "{}", "export_csv": "x",
                    "export_sha256": sha, "status": "draft", "prepared_by": "user-1",
                    "reviewed_by": null, "reason": "Monthly", "version": 1,
                    "remittance_id": null, "remittance_version": null,
                    "remittance_status": null, "bank_transaction_id": null
                }],
                "banks": [{
                    "id": "txn-1", "version": 1, "transaction_date": "2026-02-03",
                    "external_id": "EXT-1", "amount_minor": -3000, "bank_account": "acct-bank"
                }]
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9", "companyId": "co-1", "role": "accountant"}
        })
        .to_string()
    }

    #[test]
    fn thai_tax_workspaces_parse_and_bind_context() {
        let (port, seen) = get_port(vec![reply(&thai_tax_identity_body())]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let ws = run(port.get_thai_tax_identity_workspace()).expect("identities");
        assert_eq!(ws.identities.len(), 1);
        assert_eq!(ws.identities[0].tax_id, "1234567890123");
        assert!(ws.identities[0].vat_registered);
        assert_eq!(ws.identities[0].status, "approved");
        assert_eq!(ws.parties.len(), 1);
        assert_eq!(ws.rule_pack_version, "TH-WHT-2026-10-03-r1");
        assert!(!ws.rule_pack_certified);
        assert!(ws.access.read);
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        assert!(seen.lock().expect("lock")[0].ends_with("/finance/tax-identities"));
        let (port, seen) = get_port(vec![reply(&withholding_body(false))]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let ws = run(port.get_withholding_workspace(None)).expect("withholding");
        assert_eq!(ws.assessments[0].payment_number, "PAY-1");
        assert_eq!(ws.assessments[0].tax_minor, 3000);
        assert_eq!(ws.documents[0].document_kind, "withholding_certificate");
        assert!(ws.payment.is_none());
        assert!(seen.lock().expect("lock")[0].ends_with("/finance/withholding"));
        let (port, seen) = get_port(vec![reply(&withholding_body(true))]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let ws = run(port.get_withholding_workspace(Some("  pay-1  "))).expect("scoped");
        assert_eq!(ws.payment.expect("payment").party_id, "party-1");
        assert_eq!(ws.invoices[0].lines[0].description, "Service");
        assert!(seen.lock().expect("lock")[0]
            .ends_with("/finance/withholding?paymentId=pay-1"));
        let (port, seen) = get_port(vec![reply(&withholding_month_body())]);
        let port = port
            .with_context(Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"))
            .with_context_user("user-9");
        let ws = run(port.get_withholding_month_workspace()).expect("months");
        assert_eq!(ws.packages[0].month, "2026-02");
        assert!(ws.packages[0].remittance_id.is_none());
        assert_eq!(ws.banks[0].amount_minor, -3000);
        assert!(seen.lock().expect("lock")[0].ends_with("/finance/withholding-months"));
    }

    #[test]
    fn thai_tax_workspaces_fail_closed_on_context_and_shape() {
        let stale = FinanceError::Unavailable(STALE_SCOPE.into());
        let mut wrong_company: Value =
            serde_json::from_str(&thai_tax_identity_body()).expect("body");
        wrong_company["context"]["companyId"] = serde_json::json!("co-2");
        let port = thai_context_port(wrong_company.to_string());
        assert_eq!(
            run(port.get_thai_tax_identity_workspace()).expect_err("wrong company"),
            stale
        );
        let mut duplicate: Value =
            serde_json::from_str(&thai_tax_identity_body()).expect("body");
        let copy = duplicate["data"]["identities"][0].clone();
        duplicate["data"]["identities"]
            .as_array_mut()
            .expect("identities")
            .push(copy);
        let port = thai_context_port(duplicate.to_string());
        assert_eq!(
            run(port.get_thai_tax_identity_workspace()).expect_err("duplicate"),
            FinanceError::Unavailable("malformed thai tax identities".into())
        );
        let port = thai_context_port(withholding_body(false));
        assert_eq!(
            run(port.get_withholding_workspace(Some("pay-1"))).expect_err("missing payment"),
            FinanceError::Unavailable("malformed withholding workspace".into())
        );
        let mut foreign: Value =
            serde_json::from_str(&withholding_month_body()).expect("body");
        foreign["data"]["packages"][0]["company_id"] = serde_json::json!("co-2");
        let port = thai_context_port(foreign.to_string());
        assert_eq!(
            run(port.get_withholding_month_workspace()).expect_err("foreign package"),
            stale
        );
        let mut partial: Value =
            serde_json::from_str(&withholding_month_body()).expect("body");
        partial["data"]["packages"][0]["remittance_id"] = serde_json::json!("remit-1");
        let port = thai_context_port(partial.to_string());
        assert_eq!(
            run(port.get_withholding_month_workspace()).expect_err("partial remittance"),
            FinanceError::Unavailable("malformed withholding month workspace".into())
        );
        let mut duplicate_identity: Value =
            serde_json::from_str(&withholding_body(false)).expect("body");
        let copy = duplicate_identity["data"]["identities"][0].clone();
        duplicate_identity["data"]["identities"]
            .as_array_mut()
            .expect("identities")
            .push(copy);
        let port = thai_context_port(duplicate_identity.to_string());
        assert_eq!(
            run(port.get_withholding_workspace(None)).expect_err("duplicate identity"),
            FinanceError::Unavailable("malformed withholding workspace".into())
        );
        let mut foreign_assessment: Value =
            serde_json::from_str(&withholding_body(false)).expect("body");
        foreign_assessment["data"]["assessments"][0]["company_id"] = serde_json::json!("co-2");
        let port = thai_context_port(foreign_assessment.to_string());
        assert_eq!(
            run(port.get_withholding_workspace(None)).expect_err("foreign assessment"),
            stale
        );
        let mut bad_signature: Value =
            serde_json::from_str(&thai_tax_identity_body()).expect("body");
        bad_signature["data"]["identities"][0]["signature_sha256"] =
            serde_json::json!("not-a-sha-64");
        let port = thai_context_port(bad_signature.to_string());
        assert_eq!(
            run(port.get_thai_tax_identity_workspace()).expect_err("bad signature sha"),
            FinanceError::Unavailable("malformed thai tax identities".into())
        );
        assert!(matches!(
            run(SummaryOnly.get_thai_tax_identity_workspace()),
            Err(FinanceError::Unavailable(_))
        ));
        assert!(matches!(
            run(SummaryOnly.get_withholding_workspace(None)),
            Err(FinanceError::Unavailable(_))
        ));
        assert!(matches!(
            run(SummaryOnly.get_withholding_month_workspace()),
            Err(FinanceError::Unavailable(_))
        ));
    }
}
