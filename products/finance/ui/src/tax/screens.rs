use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, DecidedTax, ExportedTaxPackage, FinanceError, FinancePort, PreparedTaxCorrection,
    PreparedTaxEntry, PreparedTaxPackage, TaxCandidate, TaxCorrection, TaxCorrectionDetail,
    TaxCorrectionPrepareInput, TaxEntry, TaxEntryDetail, TaxEntryPrepareInput,
    TaxFilingInput, TaxPackage, TaxPackageDetail, TaxPackagePrepareInput, TaxWorkspace,
    tax_correction_decision_key, tax_correction_prepare_key,
    tax_entry_decision_key, tax_entry_prepare_key,
    tax_package_approve_key, tax_package_export_key, tax_package_file_key,
    tax_package_prepare_key, tax_package_supersede_key, validate_tax_correction,
    validate_tax_entry, validate_tax_filing, validate_tax_package, validate_tax_review,
    payment_create_amount_minor,
};

use super::{
    AppPort, CSS, Row, View, ctx_scope, error_line, fail_block, head, join_bits, money, not_found,
    record_section, thb, view,
};

#[cfg(test)]
use crate::port::{Invoice, InvoicePage, Journal, JournalPage};

pub fn tax_entry_row(entry: &TaxEntry) -> Row {
    Row {
        id: entry.id.clone(),
        title: format!(
            "{} · {}",
            entry.document_reference, entry.direction
        ),
        sub: join_bits(&[
            &entry.treatment,
            &entry.status,
            &entry.claim_month,
            &entry.tax_point_date,
        ]),
        amount: money(entry.tax_minor, "THB"),
    }
}

pub fn tax_entry_rows(workspace: &TaxWorkspace) -> Vec<Row> {
    workspace.entries.iter().map(tax_entry_row).collect()
}

pub fn tax_treatment_label(treatment: &str) -> &'static str {
    match treatment {
        "standard" => "Standard",
        "zero" => "Zero rated",
        "exempt" => "Exempt",
        "disallowed" => "Disallowed input VAT",
        "allocated" => "Allocated input VAT",
        _ => "Standard",
    }
}

pub fn tax_treatments_for(direction: &str) -> Vec<&'static str> {
    if direction == "input" {
        vec![
            "standard",
            "zero",
            "exempt",
            "disallowed",
            "allocated",
        ]
    } else {
        vec!["standard", "zero", "exempt"]
    }
}

pub fn tax_summary(workspace: &TaxWorkspace) -> String {
    join_bits(&[
        &format!("{} entries", workspace.entries.len()),
        &format!(
            "{} prepared",
            workspace
                .entries
                .iter()
                .filter(|item| item.status == "prepared")
                .count()
        ),
        &format!("{} candidates", workspace.candidates.len()),
        &format!("{} corrections", workspace.corrections.len()),
        &format!("{} packages", workspace.packages.len()),
    ])
}

pub fn tax_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view the VAT register but cannot prepare tax facts. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

fn tax_version_ok(version: i64) -> bool {
    (1..=9_007_199_254_740_990).contains(&version)
}

fn tax_same_user(current: Option<&str>, who: &str) -> bool {
    current.is_some_and(|viewer| viewer == who)
}

fn tax_bps(text: &str) -> Result<i64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Enter the entitlement as a whole number of basis points.".into());
    }
    trimmed
        .parse::<i64>()
        .map_err(|_| "Enter the entitlement as a whole number of basis points.".to_owned())
}

pub fn tax_percent_bps(text: &str) -> Result<i64, String> {
    payment_create_amount_minor(text.trim())
        .filter(|bps| (0..=10_000).contains(bps))
        .ok_or_else(|| {
            "Enter the input VAT entitlement as a percentage between 0 and 100.".to_owned()
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEntryPrepareDraft {
    pub input: TaxEntryPrepareInput,
    pub candidate_id: String,
}

pub fn build_tax_entry_prepare(
    access: &Access,
    candidate: &TaxCandidate,
    tax_point_date: &str,
    claim_month: &str,
    document_reference: &str,
    treatment: &str,
    deductible_bps: &str,
    legal_basis: &str,
    tax_point_evidence: &str,
    document_evidence: &str,
) -> Result<TaxEntryPrepareDraft, String> {
    if let Some(note) = tax_write_note(access) {
        return Err(note);
    }
    let direction = if candidate.kind == "receivable" {
        "output"
    } else {
        "input"
    };
    if !tax_treatments_for(direction).contains(&treatment.trim()) {
        return Err(
            "This treatment does not apply to this document direction. Choose another treatment."
                .into(),
        );
    }
    let input = TaxEntryPrepareInput {
        source_type: candidate.source_type.clone(),
        source_id: candidate.id.clone(),
        expected_source_version: candidate.version,
        tax_point_date: tax_point_date.trim().to_owned(),
        claim_month: claim_month.trim().to_owned(),
        document_reference: document_reference.trim().to_owned(),
        treatment: treatment.trim().to_owned(),
        deductible_bps: tax_bps(deductible_bps)?,
        legal_basis: legal_basis.trim().to_owned(),
        tax_point_evidence: tax_point_evidence.trim().to_owned(),
        document_evidence: document_evidence.trim().to_owned(),
    };
    validate_tax_entry(&input)?;
    Ok(TaxEntryPrepareDraft {
        candidate_id: candidate.id.clone(),
        input,
    })
}

pub fn tax_entry_prepare_notice(
    prepared: &PreparedTaxEntry,
    draft: &TaxEntryPrepareDraft,
) -> String {
    format!(
        "Tax entry prepared for source {} — server confirms status {} (version {}), VAT {}, deductible {}.",
        draft.candidate_id,
        prepared.status,
        prepared.version,
        money(prepared.tax_minor, "THB"),
        money(prepared.deductible_minor, "THB")
    )
}

pub fn confirm_tax_entry_prepare(
    prepared: &PreparedTaxEntry,
    draft: &TaxEntryPrepareDraft,
    found: &TaxWorkspace,
) -> Result<(), String> {
    let Some(item) = found.entries.iter().find(|entry| entry.id == prepared.id) else {
        return Err("Confirmation mismatch: the tax entry was not found on re-read.".into());
    };
    if item.status != prepared.status || item.version != prepared.version {
        return Err("Confirmation mismatch: the tax entry status or version differs.".into());
    }
    if item.source_id != draft.input.source_id {
        return Err("Confirmation mismatch: the tax entry source differs.".into());
    }
    if item.tax_minor != prepared.tax_minor
        || item.deductible_minor != prepared.deductible_minor
    {
        return Err("Confirmation mismatch: the tax entry amounts differ.".into());
    }
    Ok(())
}

pub fn tax_entry_decide_basis(entry: &TaxEntry) -> Option<i64> {
    if entry.status != "prepared"
        || entry.correction_id.is_some()
        || !tax_version_ok(entry.version)
    {
        return None;
    }
    Some(entry.version)
}

pub fn can_decide_tax_entry(
    entry: &TaxEntry,
    access: &Access,
    viewer_id: Option<&str>,
) -> bool {
    tax_entry_decide_basis(entry).is_some()
        && access.can_write()
        && access.can_approve()
        && !tax_same_user(viewer_id, &entry.prepared_by)
}

pub fn tax_entry_decide_note(
    entry: &TaxEntry,
    access: &Access,
    viewer_id: Option<&str>,
) -> Option<String> {
    if can_decide_tax_entry(entry, access, viewer_id) {
        None
    } else if entry.status == "prepared" && entry.correction_id.is_some() {
        Some(
            "Review the complete linked correction together; individual replacement review is unavailable."
                .to_owned(),
        )
    } else if entry.status == "prepared"
        && tax_same_user(viewer_id, &entry.prepared_by)
    {
        Some(
            "Waiting for independent accountancy review. You prepared this entry, so another finance reviewer must approve or reject it."
                .to_owned(),
        )
    } else if entry.status == "prepared" && !access.can_write() {
        Some(
            "Your role can view this entry but cannot review it. Reviewing needs the finance.write and finance.approve permissions."
                .to_owned(),
        )
    } else if entry.status == "prepared" && !access.can_approve() {
        Some(
            "Your role can view this entry but cannot review it. Reviewing needs the finance.approve permission."
                .to_owned(),
        )
    } else if entry.status == "prepared" {
        Some("Only a prepared entry with a recorded version can be reviewed here.".to_owned())
    } else {
        Some("This tax entry is already decided.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEntryDecideDraft {
    pub entry_id: String,
    pub approve: bool,
    pub expected_version: i64,
    pub reason: String,
    pub document_reference: String,
}

pub fn build_tax_entry_decide(
    entry: &TaxEntry,
    access: &Access,
    viewer_id: Option<&str>,
    approve: bool,
    reason: &str,
) -> Result<TaxEntryDecideDraft, String> {
    if !can_decide_tax_entry(entry, access, viewer_id) {
        return Err(tax_entry_decide_note(entry, access, viewer_id)
            .unwrap_or_else(|| "Refresh the tax entry, then review it again.".to_owned()));
    }
    let version = tax_entry_decide_basis(entry)
        .ok_or_else(|| "Refresh the tax entry, then review it again.".to_owned())?;
    validate_tax_review(version, reason)?;
    Ok(TaxEntryDecideDraft {
        entry_id: entry.id.clone(),
        approve,
        expected_version: version,
        reason: reason.trim().to_owned(),
        document_reference: entry.document_reference.clone(),
    })
}

pub fn tax_entry_decide_notice(
    decided: &DecidedTax,
    draft: &TaxEntryDecideDraft,
) -> String {
    format!(
        "Tax entry {} {} — server confirms status {} (version {}).",
        draft.document_reference,
        if draft.approve { "approved" } else { "returned" },
        decided.status,
        decided.version
    )
}

pub fn confirm_tax_entry_decide(
    decided: &DecidedTax,
    draft: &TaxEntryDecideDraft,
    found: &TaxEntryDetail,
) -> Result<(), String> {
    let entry = &found.entry;
    if entry.id != draft.entry_id {
        return Err("Confirmation mismatch: the re-read entry is a different entry.".into());
    }
    if entry.status != decided.status || entry.version != decided.version {
        return Err("Confirmation mismatch: the tax entry status or version differs.".into());
    }
    Ok(())
}

pub fn tax_correction_prepare_basis(detail: &TaxEntryDetail) -> Option<(i64, i64)> {
    let entry = &detail.entry;
    if entry.status != "approved" || !tax_version_ok(entry.version) {
        return None;
    }
    let source_version = detail.current_source_version?;
    if !tax_version_ok(source_version) {
        return None;
    }
    Some((entry.version, source_version))
}

pub fn can_prepare_tax_correction(detail: &TaxEntryDetail, access: &Access) -> bool {
    tax_correction_prepare_basis(detail).is_some() && access.can_write()
}

pub fn tax_correction_prepare_note(
    detail: &TaxEntryDetail,
    access: &Access,
) -> Option<String> {
    if can_prepare_tax_correction(detail, access) {
        None
    } else if detail.entry.status == "approved" && !access.can_write() {
        Some(
            "Your role can view this entry but cannot prepare a correction. Preparing needs the finance.write permission."
                .to_owned(),
        )
    } else if detail.entry.status == "approved" {
        Some("Refresh the source document, then prepare the correction again.".to_owned())
    } else {
        Some("Only an approved tax entry can be corrected here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrectionPrepareDraft {
    pub input: TaxCorrectionPrepareInput,
    pub entry_id: String,
}

pub fn build_tax_correction_prepare(
    detail: &TaxEntryDetail,
    access: &Access,
    tax_point_date: &str,
    claim_month: &str,
    document_reference: &str,
    treatment: &str,
    percent: &str,
    legal_basis: &str,
    tax_point_evidence: &str,
    document_evidence: &str,
    reason: &str,
) -> Result<TaxCorrectionPrepareDraft, String> {
    if !can_prepare_tax_correction(detail, access) {
        return Err(tax_correction_prepare_note(detail, access)
            .unwrap_or_else(|| "Refresh the tax entry, then prepare the correction again.".to_owned()));
    }
    let (entry_version, source_version) = tax_correction_prepare_basis(detail)
        .ok_or_else(|| "Refresh the tax entry, then prepare the correction again.".to_owned())?;
    if !tax_treatments_for(&detail.entry.direction).contains(&treatment.trim()) {
        return Err(
            "This treatment does not apply to this document direction. Choose another treatment."
                .into(),
        );
    }
    let input = TaxCorrectionPrepareInput {
        expected_entry_version: entry_version,
        expected_source_version: source_version,
        tax_point_date: tax_point_date.trim().to_owned(),
        claim_month: claim_month.trim().to_owned(),
        document_reference: document_reference.trim().to_owned(),
        treatment: treatment.trim().to_owned(),
        deductible_bps: tax_percent_bps(percent)?,
        legal_basis: legal_basis.trim().to_owned(),
        tax_point_evidence: tax_point_evidence.trim().to_owned(),
        document_evidence: document_evidence.trim().to_owned(),
        reason: reason.trim().to_owned(),
    };
    validate_tax_correction(&input)?;
    Ok(TaxCorrectionPrepareDraft {
        input,
        entry_id: detail.entry.id.clone(),
    })
}

pub fn tax_correction_prepare_notice(
    prepared: &PreparedTaxCorrection,
    draft: &TaxCorrectionPrepareDraft,
) -> String {
    format!(
        "Correction set prepared for entry {} — server confirms status {} (version {}), {} replacement entries.",
        draft.entry_id, prepared.status, prepared.version, prepared.entry_count
    )
}

pub fn confirm_tax_correction_prepare(
    prepared: &PreparedTaxCorrection,
    draft: &TaxCorrectionPrepareDraft,
    found: &TaxCorrectionDetail,
) -> Result<(), String> {
    let correction = &found.correction;
    if correction.status != prepared.status || correction.version != prepared.version {
        return Err("Confirmation mismatch: the correction status or version differs.".into());
    }
    if correction.root_entry_id != draft.entry_id {
        return Err("Confirmation mismatch: the correction belongs to a different entry.".into());
    }
    if found.entries.len() as i64 != prepared.entry_count {
        return Err("Confirmation mismatch: the correction entry count differs.".into());
    }
    Ok(())
}

pub fn tax_correction_decide_basis(correction: &TaxCorrection) -> Option<i64> {
    if correction.status != "prepared" || !tax_version_ok(correction.version) {
        return None;
    }
    Some(correction.version)
}

pub fn can_decide_tax_correction(
    correction: &TaxCorrection,
    access: &Access,
    viewer_id: Option<&str>,
) -> bool {
    tax_correction_decide_basis(correction).is_some()
        && access.can_write()
        && access.can_approve()
        && !tax_same_user(viewer_id, &correction.prepared_by)
}

pub fn tax_correction_decide_note(
    correction: &TaxCorrection,
    access: &Access,
    viewer_id: Option<&str>,
) -> Option<String> {
    if can_decide_tax_correction(correction, access, viewer_id) {
        None
    } else if correction.status == "prepared"
        && tax_same_user(viewer_id, &correction.prepared_by)
    {
        Some(
            "Waiting for independent accountancy review. You prepared this correction set, so another finance reviewer must decide it."
                .to_owned(),
        )
    } else if correction.status == "prepared" && !access.can_write() {
        Some(
            "Your role can view this correction but cannot review it. Reviewing needs the finance.write and finance.approve permissions."
                .to_owned(),
        )
    } else if correction.status == "prepared" && !access.can_approve() {
        Some(
            "Your role can view this correction but cannot review it. Reviewing needs the finance.approve permission."
                .to_owned(),
        )
    } else if correction.status == "prepared" {
        Some("Only a prepared correction with a recorded version can be reviewed here.".to_owned())
    } else {
        Some("This correction set is already decided.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrectionDecideDraft {
    pub correction_id: String,
    pub approve: bool,
    pub expected_version: i64,
    pub reason: String,
}

pub fn build_tax_correction_decide(
    correction: &TaxCorrection,
    access: &Access,
    viewer_id: Option<&str>,
    approve: bool,
    reason: &str,
) -> Result<TaxCorrectionDecideDraft, String> {
    if !can_decide_tax_correction(correction, access, viewer_id) {
        return Err(tax_correction_decide_note(correction, access, viewer_id)
            .unwrap_or_else(|| "Refresh the correction, then review it again.".to_owned()));
    }
    let version = tax_correction_decide_basis(correction)
        .ok_or_else(|| "Refresh the correction, then review it again.".to_owned())?;
    validate_tax_review(version, reason)?;
    Ok(TaxCorrectionDecideDraft {
        correction_id: correction.id.clone(),
        approve,
        expected_version: version,
        reason: reason.trim().to_owned(),
    })
}

pub fn tax_correction_decide_notice(
    decided: &PreparedTaxCorrection,
    draft: &TaxCorrectionDecideDraft,
) -> String {
    format!(
        "Correction set {} — server confirms status {} (version {}), {} entries.",
        if draft.approve { "approved" } else { "returned" },
        decided.status,
        decided.version,
        decided.entry_count
    )
}

pub fn confirm_tax_correction_decide(
    decided: &PreparedTaxCorrection,
    draft: &TaxCorrectionDecideDraft,
    found: &TaxCorrectionDetail,
) -> Result<(), String> {
    let correction = &found.correction;
    if correction.id != draft.correction_id {
        return Err("Confirmation mismatch: the re-read correction is a different set.".into());
    }
    if correction.status != decided.status || correction.version != decided.version {
        return Err("Confirmation mismatch: the correction status or version differs.".into());
    }
    Ok(())
}

pub fn tax_correction_entry_kind(source_type: &str) -> &'static str {
    if source_type == "invoice" {
        "Original document"
    } else {
        "Return linked to original"
    }
}

pub struct TaxCorrectionPairLine {
    pub label: String,
    pub previous: String,
    pub replacement: String,
}

pub fn tax_bps_percent(bps: i64) -> String {
    let sign = if bps < 0 { "-" } else { "" };
    let value = bps.unsigned_abs();
    let whole = value / 100;
    let rest = value % 100;
    if rest == 0 {
        format!("{sign}{whole}")
    } else if rest % 10 == 0 {
        format!("{sign}{whole}.{}", rest / 10)
    } else {
        format!("{sign}{whole}.{rest:02}")
    }
}

pub fn tax_correction_pair_lines(
    previous: &TaxEntry,
    replacement: &TaxEntry,
) -> Vec<TaxCorrectionPairLine> {
    let mut lines = vec![
        TaxCorrectionPairLine {
            label: "Document reference".to_owned(),
            previous: previous.document_reference.clone(),
            replacement: replacement.document_reference.clone(),
        },
        TaxCorrectionPairLine {
            label: "Tax-point date".to_owned(),
            previous: previous.tax_point_date.clone(),
            replacement: replacement.tax_point_date.clone(),
        },
        TaxCorrectionPairLine {
            label: "Claim month".to_owned(),
            previous: previous.claim_month.clone(),
            replacement: replacement.claim_month.clone(),
        },
        TaxCorrectionPairLine {
            label: "VAT treatment".to_owned(),
            previous: tax_treatment_label(&previous.treatment).to_owned(),
            replacement: tax_treatment_label(&replacement.treatment).to_owned(),
        },
        TaxCorrectionPairLine {
            label: "Taxable amount (THB)".to_owned(),
            previous: thb(previous.taxable_minor),
            replacement: thb(replacement.taxable_minor),
        },
        TaxCorrectionPairLine {
            label: "VAT (THB)".to_owned(),
            previous: thb(previous.tax_minor),
            replacement: thb(replacement.tax_minor),
        },
    ];
    if replacement.direction == "input" {
        lines.push(TaxCorrectionPairLine {
            label: "Deductible input VAT (THB)".to_owned(),
            previous: format!(
                "{} ({}%)",
                thb(previous.deductible_minor),
                tax_bps_percent(previous.deductible_bps)
            ),
            replacement: format!(
                "{} ({}%)",
                thb(replacement.deductible_minor),
                tax_bps_percent(replacement.deductible_bps)
            ),
        });
    }
    lines
}

pub fn tax_reconciliation_ready(workspace: &TaxWorkspace) -> bool {
    workspace
        .reconciliation
        .as_ref()
        .is_some_and(|recon| recon.ready)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackagePrepareDraft {
    pub input: TaxPackagePrepareInput,
}

pub fn build_tax_package_prepare(
    workspace: &TaxWorkspace,
    filing_kind: &str,
    original_package_id: &str,
    reason: &str,
) -> Result<TaxPackagePrepareDraft, String> {
    if let Some(note) = tax_write_note(&workspace.access) {
        return Err(note);
    }
    if !tax_reconciliation_ready(workspace) {
        return Err(
            "Reconcile the register to the GL first. The workpaper can only be prepared from a ready reconciliation."
                .into(),
        );
    }
    let original = original_package_id.trim();
    if filing_kind.trim() == "additional" {
        let ok = workspace.packages.iter().any(|package| {
            package.id == original
                && package.filing_kind == "original"
                && matches!(package.status.as_str(), "filed" | "paid")
        });
        if !ok {
            return Err("Choose the filed original package for an additional filing.".into());
        }
    }
    let input = TaxPackagePrepareInput {
        chart_id: workspace.chart_id.clone(),
        filing_month: workspace.filing_month.clone(),
        filing_kind: filing_kind.trim().to_owned(),
        original_package_id: if original.is_empty() {
            None
        } else {
            Some(original.to_owned())
        },
        reason: reason.trim().to_owned(),
    };
    validate_tax_package(&input)?;
    Ok(TaxPackagePrepareDraft { input })
}

pub fn tax_package_prepare_notice(
    prepared: &PreparedTaxPackage,
    draft: &TaxPackagePrepareDraft,
) -> String {
    format!(
        "VAT workpaper package prepared for {} — server confirms status {} (version {}), payable {}, credit {}.",
        draft.input.filing_month,
        prepared.status,
        prepared.version,
        money(prepared.result.payable_minor, "THB"),
        money(prepared.result.credit_minor, "THB")
    )
}

pub fn confirm_tax_package_prepare(
    prepared: &PreparedTaxPackage,
    draft: &TaxPackagePrepareDraft,
    found: &TaxWorkspace,
) -> Result<(), String> {
    let Some(item) = found.packages.iter().find(|package| package.id == prepared.id) else {
        return Err("Confirmation mismatch: the package was not found on re-read.".into());
    };
    if item.status != prepared.status || item.version != prepared.version {
        return Err("Confirmation mismatch: the package status or version differs.".into());
    }
    if item.filing_month.as_deref() != Some(draft.input.filing_month.as_str()) {
        return Err("Confirmation mismatch: the package filing month differs.".into());
    }
    Ok(())
}

pub fn tax_package_approve_basis(package: &TaxPackage) -> Option<i64> {
    if package.status != "prepared" || !tax_version_ok(package.version) {
        return None;
    }
    Some(package.version)
}

pub fn can_approve_tax_package(
    package: &TaxPackage,
    access: &Access,
    viewer_id: Option<&str>,
    ready: bool,
) -> bool {
    tax_package_approve_basis(package).is_some()
        && ready
        && access.can_write()
        && access.can_approve()
        && !tax_same_user(viewer_id, &package.prepared_by)
}

pub fn tax_package_approve_note(
    package: &TaxPackage,
    access: &Access,
    viewer_id: Option<&str>,
    ready: bool,
) -> Option<String> {
    if can_approve_tax_package(package, access, viewer_id, ready) {
        None
    } else if package.status == "prepared"
        && tax_same_user(viewer_id, &package.prepared_by)
    {
        Some(
            "You prepared this workpaper, so another finance reviewer must approve it."
                .to_owned(),
        )
    } else if package.status == "prepared" && !ready {
        Some(
            "The register no longer reconciles to the GL. Prepare and review a replacement package instead."
                .to_owned(),
        )
    } else if package.status == "prepared" && !access.can_approve() {
        Some(
            "Your role can view this package but cannot approve it. Approval needs the finance.approve permission."
                .to_owned(),
        )
    } else if package.status == "prepared" {
        Some("Only a prepared package with a recorded version can be approved here.".to_owned())
    } else {
        Some("This workpaper already moved past approval.".to_owned())
    }
}

pub fn can_export_tax_package(
    package: &TaxPackage,
    access: &Access,
    ready: bool,
) -> bool {
    package.status == "approved_for_export"
        && tax_version_ok(package.version)
        && ready
        && access.can_write()
}

pub fn tax_package_export_note(
    package: &TaxPackage,
    access: &Access,
    ready: bool,
) -> Option<String> {
    if can_export_tax_package(package, access, ready) {
        None
    } else if package.status == "approved_for_export" && !ready {
        Some(
            "The register no longer reconciles to the GL. Prepare and review a replacement package instead."
                .to_owned(),
        )
    } else if package.status == "approved_for_export" && !access.can_write() {
        Some(
            "Your role can view this package but cannot export it. Exporting needs the finance.write permission."
                .to_owned(),
        )
    } else if package.status == "approved_for_export" {
        Some("Only an approved package with a recorded version can be exported here.".to_owned())
    } else {
        None
    }
}

pub fn can_supersede_tax_package(
    package: &TaxPackage,
    access: &Access,
    viewer_id: Option<&str>,
) -> bool {
    matches!(
        package.status.as_str(),
        "prepared" | "approved_for_export" | "exported"
    ) && tax_version_ok(package.version)
        && access.can_write()
        && (tax_same_user(viewer_id, &package.prepared_by) || access.can_approve())
}

pub fn tax_package_supersede_note(
    package: &TaxPackage,
    access: &Access,
    viewer_id: Option<&str>,
) -> Option<String> {
    if can_supersede_tax_package(package, access, viewer_id) {
        None
    } else if matches!(
        package.status.as_str(),
        "prepared" | "approved_for_export" | "exported"
    ) && !access.can_write()
    {
        Some(
            "Your role can view this package but cannot supersede it. Superseding needs the finance.write permission."
                .to_owned(),
        )
    } else if matches!(
        package.status.as_str(),
        "prepared" | "approved_for_export" | "exported"
    ) {
        Some(
            "Only the preparer, or a finance approver, can supersede this package."
                .to_owned(),
        )
    } else {
        None
    }
}

pub fn can_file_tax_package(package: &TaxPackage, access: &Access) -> bool {
    package.status == "exported"
        && tax_version_ok(package.version)
        && access.can_write()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackageActionDraft {
    pub package_id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
}

pub fn build_tax_package_action(
    package: &TaxPackage,
    access: &Access,
    viewer_id: Option<&str>,
    ready: bool,
    action: &str,
    reason: &str,
) -> Result<TaxPackageActionDraft, String> {
    let allowed = match action {
        "approve" => can_approve_tax_package(package, access, viewer_id, ready),
        "export" => can_export_tax_package(package, access, ready),
        "supersede" => can_supersede_tax_package(package, access, viewer_id),
        _ => false,
    };
    if !allowed {
        let note = match action {
            "approve" => tax_package_approve_note(package, access, viewer_id, ready),
            "export" => tax_package_export_note(package, access, ready),
            _ => tax_package_supersede_note(package, access, viewer_id),
        };
        return Err(
            note.unwrap_or_else(|| "Refresh the package, then decide it again.".to_owned())
        );
    }
    validate_tax_review(package.version, reason)?;
    Ok(TaxPackageActionDraft {
        package_id: package.id.clone(),
        action: action.to_owned(),
        expected_version: package.version,
        reason: reason.trim().to_owned(),
    })
}

pub fn tax_package_action_notice(
    decided: &DecidedTax,
    draft: &TaxPackageActionDraft,
) -> String {
    let verb = match draft.action.as_str() {
        "approve" => "approved for export",
        "supersede" => "superseded",
        _ => "decided",
    };
    format!(
        "Workpaper package {} — server confirms status {} (version {}).",
        verb, decided.status, decided.version
    )
}

pub fn tax_package_export_notice(
    exported: &ExportedTaxPackage,
    _draft: &TaxPackageActionDraft,
) -> String {
    format!(
        "Workpaper exported as {} — server confirms status {} (version {}), hash {}.",
        exported.filename, exported.status, exported.version, exported.export_hash
    )
}

pub fn confirm_tax_package_action(
    decided: &DecidedTax,
    draft: &TaxPackageActionDraft,
    found: &TaxPackageDetail,
) -> Result<(), String> {
    let package = &found.package;
    if package.id != draft.package_id {
        return Err("Confirmation mismatch: the re-read package is a different package.".into());
    }
    if package.status != decided.status || package.version != decided.version {
        return Err("Confirmation mismatch: the package status or version differs.".into());
    }
    Ok(())
}

pub fn confirm_tax_package_export(
    exported: &ExportedTaxPackage,
    draft: &TaxPackageActionDraft,
    found: &TaxPackageDetail,
) -> Result<(), String> {
    let package = &found.package;
    if package.id != draft.package_id {
        return Err("Confirmation mismatch: the re-read package is a different package.".into());
    }
    if package.status != exported.status || package.version != exported.version {
        return Err("Confirmation mismatch: the package status or version differs.".into());
    }
    if package.export_hash.as_deref() != Some(exported.export_hash.as_str()) {
        return Err("Confirmation mismatch: the export hash differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxFilingDraft {
    pub input: TaxFilingInput,
    pub package_id: String,
}

pub fn build_tax_filing(
    package: &TaxPackage,
    access: &Access,
    reason: &str,
    filing_reference: &str,
    filed_date: &str,
    receipt_evidence: &str,
) -> Result<TaxFilingDraft, String> {
    if !can_file_tax_package(package, access) {
        if package.status == "exported" && !access.can_write() {
            return Err(
                "Your role can view this package but cannot record a filing. Recording needs the finance.write permission."
                    .into(),
            );
        }
        return Err("Record a filing receipt against the exported package.".into());
    }
    let input = TaxFilingInput {
        expected_version: package.version,
        reason: reason.trim().to_owned(),
        filing_reference: filing_reference.trim().to_owned(),
        filed_date: filed_date.trim().to_owned(),
        receipt_evidence: receipt_evidence.trim().to_owned(),
    };
    validate_tax_filing(&input)?;
    Ok(TaxFilingDraft {
        input,
        package_id: package.id.clone(),
    })
}

pub fn tax_filing_notice(decided: &DecidedTax, draft: &TaxFilingDraft) -> String {
    format!(
        "Filing {} recorded — server confirms status {} (version {}).",
        draft.input.filing_reference, decided.status, decided.version
    )
}

pub fn confirm_tax_filing(
    decided: &DecidedTax,
    draft: &TaxFilingDraft,
    found: &TaxPackageDetail,
) -> Result<(), String> {
    let package = &found.package;
    if package.id != draft.package_id {
        return Err("Confirmation mismatch: the re-read package is a different package.".into());
    }
    if package.status != decided.status || package.version != decided.version {
        return Err("Confirmation mismatch: the package status or version differs.".into());
    }
    if package.filing_reference.as_deref() != Some(draft.input.filing_reference.as_str()) {
        return Err("Confirmation mismatch: the filing reference differs.".into());
    }
    Ok(())
}

#[allow(non_snake_case)]
pub fn TaxRegister(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            TaxRegisterBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn TaxRegisterBodyView(port: AppPort, holding_slug: String) -> Element {
    TaxRegisterBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn TaxRegisterBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let mut chart_sel = use_signal(String::new);
    let mut month_in = use_signal(String::new);
    let chart_sig = chart_sel;
    let month_sig = month_in;
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move {
            let chart = chart_sig.read().clone();
            let month = month_sig.read().clone();
            p.get_tax_workspace(
                if chart.is_empty() { None } else { Some(chart.as_str()) },
                if month.is_empty() { None } else { Some(month.as_str()) },
            )
            .await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let entry_detail_res = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_tax_entry_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = workspace_res.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(ws) => (tax_entry_rows(ws), Some(ws.clone()), None),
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
        let mut d = entry_detail_res;
        d.restart();
    });
    let apply_cb = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let chart_now = chart_sel.read().clone();
    let month_now = month_in.read().clone();
    let got_entry = entry_detail_res.read();
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("VAT register", &holding_slug)}
            if let Some(ws) = &data {
                section { class: "fin-card", aria_label: "Register scope",
                    h2 { class: "fin-h2", "VAT register" }
                    p { class: "fin-muted", "{tax_summary(ws)}" }
                    label { class: "fin-label", r#for: "fin-tax-chart", "Statutory chart" }
                    select { id: "fin-tax-chart", class: "fin-select", value: "{chart_now}",
                        onchange: move |event| { chart_sel.set(event.value()); apply_cb.call(()); },
                        option { value: "", "Default statutory chart" }
                        for profile in ws.profiles.clone() {
                            option { key: "{profile.statutory_chart_id}", value: "{profile.statutory_chart_id}", "{profile.statutory_chart_id} · from {profile.effective_date}" }
                        }
                    }
                    label { class: "fin-label", r#for: "fin-tax-month", "Filing month (YYYY-MM)" }
                    input { id: "fin-tax-month", class: "fin-input", value: "{month_now}", placeholder: "{ws.filing_month}", oninput: move |event| month_in.set(event.value()) }
                    div { class: "fin-void-actions",
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| apply_cb.call(()), "Load register" }
                    }
                    match &ws.reconciliation {
                        Some(recon) => rsx! {
                            p { class: "fin-muted",
                                if recon.ready { "Ready: the register reconciles to the GL with no missing sources or pending corrections." }
                                else { "Not ready: missing {recon.missing} · pending corrections {recon.pending_corrections}." }
                            }
                            for row in recon.rows.clone() {
                                p { class: "fin-muted", key: "{row.account_id}", "{row.code} · {row.name} · {row.direction} · ledger {thb(row.ledger_minor)} · register {thb(row.register_minor)}" }
                            }
                        },
                        None => rsx! {
                            p { class: "fin-muted", "No approved statutory profile covers this month, so no reconciliation is available." }
                        },
                    }
                }
            }
            section { class: "fin-card", aria_label: "Tax entries",
                h2 { class: "fin-h2", "Tax entries" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No tax entries for this month" }
                        p { class: "fin-muted", "Prepared VAT entries will appear here as soon as they are recorded." }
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
                section { class: "fin-card", aria_label: "Tax entry record",
                    h2 { class: "fin-h2", "Tax entry {id}" }
                    match view((*got_entry).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(err) => fail_block(err, done),
                        View::Ready(Some(detail)) => rsx! {
                            if detail.entry.id == *id {
                                div { key: "{detail.entry.id}", {TaxEntryDetailView(port.clone(), detail.clone(), done)} }
                            } else {
                                p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                            }
                        },
                        View::Ready(None) => not_found("Tax entry not found"),
                    }
                }
            }
            if let Some(ws) = &data {
                section { class: "fin-card", aria_label: "Prepare VAT entry",
                    h2 { class: "fin-h2", "Prepare VAT entry from source" }
                    {TaxEntryPrepareView(port.clone(), ws.clone(), done)}
                }
                section { class: "fin-card", aria_label: "VAT corrections",
                    h2 { class: "fin-h2", "VAT corrections" }
                    if ws.corrections.is_empty() {
                        p { class: "fin-muted", "No corrections have been prepared yet." }
                    }
                    for correction in ws.corrections.clone() {
                        {TaxCorrectionSummaryView(port.clone(), ws.clone(), correction, done)}
                    }
                }
                section { class: "fin-card", aria_label: "VAT workpaper packages",
                    h2 { class: "fin-h2", "VAT workpaper (PP30)" }
                    {TaxPackagePrepareView(port.clone(), ws.clone(), done)}
                    if ws.packages.is_empty() {
                        p { class: "fin-muted", "No workpaper packages have been prepared yet." }
                    }
                    for package in ws.packages.clone() {
                        {TaxPackageSummaryView(port.clone(), ws.clone(), package, done)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TaxEntries(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    TaxRegister(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn TaxCorrections(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    TaxRegister(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn TaxPackages(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    TaxRegister(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn TaxEntryRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            TaxEntryRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[allow(non_snake_case)]
pub fn TaxEntryRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Tax entry", &holding_slug)}
                section { class: "fin-card", aria_label: "Tax entry record",
                    {not_found("Tax entry not found")}
                }
            }
        }
    } else {
        TaxEntryRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn TaxEntryRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    TaxEntryRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn TaxEntryRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Tax entry", &holding_slug)}
                section { class: "fin-card", aria_label: "Tax entry record",
                    {not_found("Tax entry not found")}
                }
            }
        }
    } else {
        TaxEntryRecordPane(port, holding_slug, id)
    }
}

#[component]
fn TaxEntryRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    TaxEntryRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn TaxEntryRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let detail_res = use_resource(move || {
        let p = first.clone();
        let want = want.trim().to_owned();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_tax_entry_detail(&want).await
            }
        }
    });
    let got = detail_res.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Tax entry", &holding_slug)}
            section { class: "fin-card", aria_label: "Tax entry record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div { key: "{detail.entry.id}", {TaxEntryDetailView(port.clone(), detail.clone(), refreshed)} }
                    },
                    View::Ready(None) => not_found("Tax entry not found"),
                }
            }
        }
    }
}

fn TaxEntryDetailView(
    port: Arc<dyn FinancePort>,
    detail: TaxEntryDetail,
    done: Callback<()>,
) -> Element {
    let entry = &detail.entry;
    let reviewed = entry.reviewed_by.as_deref().unwrap_or("Not reviewed");
    let review_reason = entry.review_reason.as_deref().unwrap_or("—");
    let correction_id = entry.correction_id.as_deref().unwrap_or("—");
    let replaces = entry.replaces_entry_id.as_deref().unwrap_or("—");
    let current = detail.current_id.as_deref().unwrap_or("—");
    let source_version = detail
        .current_source_version
        .map(|value| value.to_string())
        .unwrap_or_else(|| "Not recorded".to_owned());
    rsx! {
        div {
            h2 { class: "fin-h2", "{entry.document_reference} · {entry.direction} VAT" }
            p { class: "fin-muted", "{tax_treatment_label(&entry.treatment)} · {entry.status} · version {entry.version} · claim month {entry.claim_month}" }
            dl { class: "fin-fields",
                div { class: "fin-field", dt { "Source" } dd { "{entry.source_type} {entry.source_id}" } }
                div { class: "fin-field", dt { "Source version" } dd { "{entry.source_version}" } }
                div { class: "fin-field", dt { "Current source version" } dd { "{source_version}" } }
                div { class: "fin-field", dt { "Current entry" } dd { "{current}" } }
                div { class: "fin-field", dt { "Document date" } dd { "{entry.document_date}" } }
                div { class: "fin-field", dt { "Accounting date" } dd { "{entry.accounting_date}" } }
                div { class: "fin-field", dt { "Tax-point date" } dd { "{entry.tax_point_date}" } }
                div { class: "fin-field", dt { "Taxable base" } dd { "{thb(entry.taxable_minor)}" } }
                div { class: "fin-field", dt { "VAT" } dd { "{thb(entry.tax_minor)}" } }
                div { class: "fin-field", dt { "Deductible VAT" } dd { "{thb(entry.deductible_minor)}" } }
                div { class: "fin-field", dt { "Entitlement" } dd { "{entry.deductible_bps} bps" } }
                div { class: "fin-field", dt { "Legal basis" } dd { "{entry.evidence.legal_basis}" } }
                div { class: "fin-field", dt { "Tax-point evidence" } dd { "{entry.evidence.tax_point_evidence}" } }
                div { class: "fin-field", dt { "Document evidence" } dd { "{entry.evidence.document_evidence}" } }
                div { class: "fin-field", dt { "Prepared by" } dd { "{entry.prepared_by}" } }
                div { class: "fin-field", dt { "Reviewed by" } dd { "{reviewed}" } }
                div { class: "fin-field", dt { "Review reason" } dd { "{review_reason}" } }
                div { class: "fin-field", dt { "Correction set" } dd { "{correction_id}" } }
                div { class: "fin-field", dt { "Replaces" } dd { "{replaces}" } }
            }
            {TaxEntryDecideView(port.clone(), detail.clone(), done)}
            {TaxCorrectionPrepareView(port.clone(), detail.clone(), done)}
            h2 { class: "fin-h2", "Source family history" }
            if detail.history.is_empty() {
                p { class: "fin-muted", "No retained history yet." }
            }
            for item in detail.history.clone() {
                p { class: "fin-muted", key: "{item.id}", "{item.document_reference} · {tax_treatment_label(&item.treatment)} · {item.status} · version {item.version} · VAT {thb(item.tax_minor)}" }
            }
        }
    }
}

fn TaxEntryPrepareView(
    port: Arc<dyn FinancePort>,
    workspace: TaxWorkspace,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        TaxEntryPrepareForm(port, workspace, done)
    } else {
        match tax_write_note(&workspace.access) {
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
struct PreparedTaxEntryForm {
    input: TaxEntryPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxEntryAttemptForm {
    key: String,
    input: TaxEntryPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxEntryReceiptForm {
    prepared: PreparedTaxEntry,
    input: TaxEntryPrepareDraft,
}

fn held_tax_entry_uncertain(
    held: Option<&PreparedTaxEntryForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_tax_entry_line(held: &PreparedTaxEntryForm) -> String {
    format!(
        "Result unknown: a tax entry for source {} may already have been prepared. Try again resends exactly this entry under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the register, or reload, to see whether it landed before changing anything.",
        held.input.candidate_id
    )
}

#[allow(non_snake_case)]
fn TaxEntryPrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: TaxWorkspace,
    done: Callback<()>,
) -> Element {
    let mut candidate_in = use_signal(String::new);
    let mut point_in = use_signal(String::new);
    let mut month_in = use_signal(String::new);
    let mut reference_in = use_signal(String::new);
    let mut treatment_in = use_signal(String::new);
    let mut bps_in = use_signal(|| "10000".to_owned());
    let mut legal_in = use_signal(String::new);
    let mut point_evidence_in = use_signal(String::new);
    let mut doc_evidence_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedTaxEntryForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<TaxEntryAttemptForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<TaxEntryReceiptForm>);
    let prep_port = port.clone();
    let prep_res = use_resource(move || {
        let p = prep_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_tax_entry(&a.input.input, &a.key).await,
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
                receipt.set(Some(TaxEntryReceiptForm {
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
    let receipt_chart = workspace.chart_id.clone();
    let receipt_month = workspace.filing_month.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let chart = receipt_chart.clone();
        let month = receipt_month.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_tax_workspace(Some(&chart), Some(&month)).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_prepare = workspace.access.clone();
    let candidates_prepare = workspace.candidates.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_tax_entry_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_tax_entry_line(held_item)));
            }
            return;
        }
        let selected = candidate_in.read().clone();
        let candidate = candidates_prepare
            .iter()
            .find(|item| item.id == selected);
        if candidate.is_none() {
            prep_error.set(Some("Choose the source document.".to_owned()));
            prepared.set(None);
            return;
        }
        match build_tax_entry_prepare(
            &access_prepare,
            candidate.expect("candidate"),
            &point_in.read().clone(),
            &month_in.read().clone(),
            &reference_in.read().clone(),
            &treatment_in.read().clone(),
            &bps_in.read().clone(),
            &legal_in.read().clone(),
            &point_evidence_in.read().clone(),
            &doc_evidence_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| tax_entry_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedTaxEntryForm { input, key }));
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
        attempt.set(Some(TaxEntryAttemptForm {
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
    let candidate_now = candidate_in.read().clone();
    let source = workspace
        .candidates
        .iter()
        .find(|item| item.id == candidate_now);
    let direction = source
        .map(|item| {
            if item.kind == "receivable" {
                "output"
            } else {
                "input"
            }
        })
        .unwrap_or("input");
    let treatments = tax_treatments_for(direction);
    let point_now = point_in.read().clone();
    let month_now = month_in.read().clone();
    let reference_now = reference_in.read().clone();
    let treatment_now = treatment_in.read().clone();
    let bps_now = bps_in.read().clone();
    let legal_now = legal_in.read().clone();
    let point_evidence_now = point_evidence_in.read().clone();
    let doc_evidence_now = doc_evidence_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_tax_entry_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare VAT entry" }
            p { class: "fin-muted", "Use this when the whole document has one tax point. Amounts come from the source and GL. A different reviewer confirms the tax point and input VAT entitlement." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This entry was prepared below." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-tax-entry-candidate", "Source document" }
                if workspace.candidates.is_empty() {
                    p { class: "fin-muted", "No source documents are waiting for tax facts." }
                } else {
                    select { id: "fin-tax-entry-candidate", class: "fin-select", value: "{candidate_now}", disabled: busy || locked,
                        onchange: move |event| { candidate_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Select document" }
                        for candidate in workspace.candidates.clone() {
                            option { key: "{candidate.id}", value: "{candidate.id}", "{candidate.document_number} · {candidate.party_name} · VAT {thb(candidate.tax_minor)}" }
                        }
                    }
                }
                if let Some(found) = source {
                    p { class: "fin-muted", "Document date {found.document_date} · Accounting date {found.accounting_date} · Taxable {thb(found.subtotal_minor)} · VAT {thb(found.tax_minor)} THB" }
                }
                label { class: "fin-label", r#for: "fin-tax-entry-reference", "Tax document reference in evidence" }
                input { id: "fin-tax-entry-reference", class: "fin-input", value: "{reference_now}", disabled: busy || locked, oninput: move |event| { reference_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-tax-entry-point", "Tax-point date" }
                input { id: "fin-tax-entry-point", class: "fin-input", value: "{point_now}", disabled: busy || locked, oninput: move |event| { point_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-tax-entry-month", "Reporting / claim month" }
                input { id: "fin-tax-entry-month", class: "fin-input", value: "{month_now}", disabled: busy || locked, oninput: move |event| { month_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-tax-entry-treatment", "VAT treatment" }
                select { id: "fin-tax-entry-treatment", class: "fin-select", value: "{treatment_now}", disabled: busy || locked,
                    onchange: move |event| { treatment_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose treatment" }
                    for treatment in treatments.clone() {
                        option { key: "{treatment}", value: "{treatment}", "{tax_treatment_label(treatment)}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-tax-entry-bps", "Input VAT entitlement, basis points (10,000 = 100%)" }
                input { id: "fin-tax-entry-bps", class: "fin-input", value: "{bps_now}", disabled: busy || locked, oninput: move |event| { bps_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-tax-entry-legal", "Applicable tax rules and legal sources" }
                textarea { id: "fin-tax-entry-legal", class: "fin-input", value: "{legal_now}", disabled: busy || locked, oninput: move |event| { legal_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-tax-entry-point-evidence", "Tax-point facts and evidence" }
                textarea { id: "fin-tax-entry-point-evidence", class: "fin-input", value: "{point_evidence_now}", disabled: busy || locked, oninput: move |event| { point_evidence_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-tax-entry-doc-evidence", "Supplier document / tax invoice evidence" }
                textarea { id: "fin-tax-entry-doc-evidence", class: "fin-input", value: "{doc_evidence_now}", disabled: busy || locked, oninput: move |event| { doc_evidence_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare entry" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending prepare request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared entry" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Source" } dd { "{current.input.candidate_id}" } }
                            div { class: "fin-field", dt { "Reference" } dd { "{current.input.input.document_reference}" } }
                            div { class: "fin-field", dt { "Treatment" } dd { "{tax_treatment_label(&current.input.input.treatment)}" } }
                            div { class: "fin-field", dt { "Claim month" } dd { "{current.input.input.claim_month}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this entry. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Save draft for review" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh register" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_tax_entry_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this entry, so nothing was prepared. Try again resends exactly this entry under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh register" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Entry prepared" }
                    p { class: "fin-balance-ok", role: "status", "{tax_entry_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the register…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The entry was prepared, but the register could not be re-read ({error_line(error)}). Reopen this entry before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_tax_entry_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the register carries this entry." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this entry before doing anything else with it." }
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

fn TaxEntryDecideView(
    port: Arc<dyn FinancePort>,
    detail: TaxEntryDetail,
    done: Callback<()>,
) -> Element {
    if can_decide_tax_entry(&detail.entry, &detail.access, detail.viewer_id.as_deref()) {
        TaxEntryDecideForm(port, detail, done)
    } else {
        match tax_entry_decide_note(&detail.entry, &detail.access, detail.viewer_id.as_deref()) {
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
struct PreparedTaxEntryDecide {
    input: TaxEntryDecideDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxEntryDecideAttempt {
    key: String,
    input: TaxEntryDecideDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxEntryDecideReceipt {
    decided: DecidedTax,
    input: TaxEntryDecideDraft,
}

fn held_tax_entry_decide_uncertain(
    held: Option<&PreparedTaxEntryDecide>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_tax_entry_decide_line(held: &PreparedTaxEntryDecide) -> String {
    format!(
        "Result unknown: this review decision for tax entry {} may already have landed. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — reopen the entry, or reload, to see whether it landed before changing anything.",
        held.input.document_reference
    )
}

#[allow(non_snake_case)]
fn TaxEntryDecideForm(
    port: Arc<dyn FinancePort>,
    detail: TaxEntryDetail,
    done: Callback<()>,
) -> Element {
    let reason_id = format!("fin-tax-entry-decide-{}-reason", detail.entry.id);
    let version = detail.entry.version;
    let reference = detail.entry.document_reference.clone();
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedTaxEntryDecide>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<TaxEntryDecideAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<TaxEntryDecideReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_tax_entry(
                        &a.input.entry_id,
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
                receipt.set(Some(TaxEntryDecideReceipt {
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
    let receipt_entry = detail.entry.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let entry_id = receipt_entry.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_tax_entry_detail(&entry_id)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the tax entry was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let entry_prepare = detail.entry.clone();
    let access_prepare = detail.access.clone();
    let viewer_prepare = detail.viewer_id.clone();
    let prepare_cb = Callback::new(move |approve: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_tax_entry_decide_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_tax_entry_decide_line(held_item)));
            }
            return;
        }
        match build_tax_entry_decide(
            &entry_prepare,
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
                    .and_then(|nonce| tax_entry_decision_key(approve, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedTaxEntryDecide { input, key }));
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
        attempt.set(Some(TaxEntryDecideAttempt {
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
        || held_tax_entry_decide_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Record accountancy review decision" }
            p { class: "fin-muted", "This decision applies to tax entry {reference} (version {version}). Reviewing needs finance.write and finance.approve from a reviewer other than the preparer." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This entry was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{reason_id}", "Review reason" }
                textarea { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(true), "Approve VAT entry" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call(false), "Return with reason" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending review decision…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.approve { "Approve" } else { "Return" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Recording…" } else if current.input.approve { "Approve VAT entry" } else { "Return with reason" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh entry" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_tax_entry_decide_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the draft is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh entry" }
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
                    p { class: "fin-balance-ok", role: "status", "{tax_entry_decide_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the tax entry record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The entry was decided, but it could not be re-read ({error_line(error)}). Reopen this entry before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_tax_entry_decide(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the tax entry record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this entry before doing anything else with it." }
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

fn TaxCorrectionPrepareView(
    port: Arc<dyn FinancePort>,
    detail: TaxEntryDetail,
    done: Callback<()>,
) -> Element {
    if can_prepare_tax_correction(&detail, &detail.access) {
        TaxCorrectionPrepareForm(port, detail, done)
    } else {
        match tax_correction_prepare_note(&detail, &detail.access) {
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
struct PreparedTaxCorrectionForm {
    input: TaxCorrectionPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxCorrectionAttemptForm {
    key: String,
    input: TaxCorrectionPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxCorrectionReceiptForm {
    prepared: PreparedTaxCorrection,
    input: TaxCorrectionPrepareDraft,
}

fn held_tax_correction_uncertain(
    held: Option<&PreparedTaxCorrectionForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_tax_correction_line(held: &PreparedTaxCorrectionForm) -> String {
    format!(
        "Result unknown: a correction set for entry {} may already have been prepared. Try again resends exactly this correction under the same reference, so it cannot prepare twice. Terms are locked until this resolves — reopen the entry, or reload, to see whether it landed before changing anything.",
        held.input.entry_id
    )
}

#[allow(non_snake_case)]
fn TaxCorrectionPrepareForm(
    port: Arc<dyn FinancePort>,
    detail: TaxEntryDetail,
    done: Callback<()>,
) -> Element {
    let prefix = format!("fin-tax-correction-{}", detail.entry.id);
    let mut point_in = use_signal(|| detail.entry.tax_point_date.clone());
    let mut month_in = use_signal(|| detail.entry.claim_month.clone());
    let mut reference_in = use_signal(|| detail.entry.document_reference.clone());
    let mut treatment_in = use_signal(|| detail.entry.treatment.clone());
    let mut percent_in = use_signal(String::new);
    let mut legal_in = use_signal(String::new);
    let mut point_evidence_in = use_signal(String::new);
    let mut doc_evidence_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedTaxCorrectionForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<TaxCorrectionAttemptForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<TaxCorrectionReceiptForm>);
    let prep_port = port.clone();
    let prep_res = use_resource(move || {
        let p = prep_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_tax_correction(&a.input.entry_id, &a.input.input, &a.key)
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
                receipt.set(Some(TaxCorrectionReceiptForm {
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
                Some(current) => {
                    let id = current.prepared.id.clone();
                    Some(
                        p.get_tax_correction_detail(&id)
                            .await
                            .and_then(|found| {
                                found.ok_or_else(|| {
                                    FinanceError::Unavailable(
                                        "the correction was not found on re-read".to_owned(),
                                    )
                                })
                            }),
                    )
                }
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let detail_prepare = detail.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_tax_correction_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_tax_correction_line(held_item)));
            }
            return;
        }
        match build_tax_correction_prepare(
            &detail_prepare,
            &detail_prepare.access,
            &point_in.read().clone(),
            &month_in.read().clone(),
            &reference_in.read().clone(),
            &treatment_in.read().clone(),
            &percent_in.read().clone(),
            &legal_in.read().clone(),
            &point_evidence_in.read().clone(),
            &doc_evidence_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| tax_correction_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedTaxCorrectionForm { input, key }));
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
        attempt.set(Some(TaxCorrectionAttemptForm {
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
    let treatments = tax_treatments_for(&detail.entry.direction);
    let point_now = point_in.read().clone();
    let month_now = month_in.read().clone();
    let reference_now = reference_in.read().clone();
    let treatment_now = treatment_in.read().clone();
    let percent_now = percent_in.read().clone();
    let legal_now = legal_in.read().clone();
    let point_evidence_now = point_evidence_in.read().clone();
    let doc_evidence_now = doc_evidence_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_tax_correction_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let point_id = format!("{prefix}-point");
    let month_id = format!("{prefix}-month");
    let reference_id = format!("{prefix}-reference");
    let treatment_id = format!("{prefix}-treatment");
    let percent_id = format!("{prefix}-percent");
    let legal_id = format!("{prefix}-legal");
    let point_evidence_id = format!("{prefix}-point-evidence");
    let doc_evidence_id = format!("{prefix}-doc-evidence");
    let reason_id = format!("{prefix}-reason");
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare a Vat correction" }
            p { class: "fin-muted", "This keeps the approved entry and drafts its replacement as one source-family set. The original tax facts start the form; amount and source changes come from the current source." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This correction set was prepared below." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{point_id}", "Tax-point date" }
                input { id: "{point_id}", class: "fin-input", value: "{point_now}", disabled: busy || locked, oninput: move |event| { point_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{month_id}", "Corrected claim month" }
                input { id: "{month_id}", class: "fin-input", value: "{month_now}", disabled: busy || locked, oninput: move |event| { month_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{reference_id}", "Tax document reference" }
                input { id: "{reference_id}", class: "fin-input", value: "{reference_now}", disabled: busy || locked, oninput: move |event| { reference_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{treatment_id}", "VAT treatment" }
                select { id: "{treatment_id}", class: "fin-select", value: "{treatment_now}", disabled: busy || locked,
                    onchange: move |event| {
                        let next = event.value();
                        treatment_in.set(next.clone());
                        percent_in.set(match next.as_str() {
                            "disallowed" => "0".to_owned(),
                            "allocated" => String::new(),
                            _ => "100".to_owned(),
                        });
                        reset_prepared.call(());
                    },
                    for treatment in treatments.clone() {
                        option { key: "{treatment}", value: "{treatment}", "{tax_treatment_label(treatment)}" }
                    }
                }
                label { class: "fin-label", r#for: "{percent_id}", "Input VAT entitlement, percent" }
                input { id: "{percent_id}", class: "fin-input", value: "{percent_now}", disabled: busy || locked, oninput: move |event| { percent_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{legal_id}", "Applicable tax rules and legal sources" }
                textarea { id: "{legal_id}", class: "fin-input", value: "{legal_now}", disabled: busy || locked, oninput: move |event| { legal_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{point_evidence_id}", "Tax-point facts and evidence" }
                textarea { id: "{point_evidence_id}", class: "fin-input", value: "{point_evidence_now}", disabled: busy || locked, oninput: move |event| { point_evidence_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{doc_evidence_id}", "Supplier document / tax invoice evidence" }
                textarea { id: "{doc_evidence_id}", class: "fin-input", value: "{doc_evidence_now}", disabled: busy || locked, oninput: move |event| { doc_evidence_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{reason_id}", "Correction reason" }
                textarea { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare correction set" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending correction request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared correction set" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Claim month" } dd { "{current.input.input.claim_month}" } }
                            div { class: "fin-field", dt { "Treatment" } dd { "{tax_treatment_label(&current.input.input.treatment)}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this correction. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Save correction set for review" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh entry" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_tax_correction_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this correction, so nothing was prepared. Try again resends exactly this correction under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh entry" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Correction set prepared" }
                    p { class: "fin-balance-ok", role: "status", "{tax_correction_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the correction record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The correction was prepared, but it could not be re-read ({error_line(error)}). Reopen this entry before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_tax_correction_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the correction record carries this set." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this entry before doing anything else with it." }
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

pub fn tax_correction_is(detail: &TaxCorrectionDetail, id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && detail.correction.id == id
}

pub fn tax_correction_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this VAT correction.".to_owned())
    }
}

#[allow(non_snake_case)]
pub fn TaxCorrectionRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            TaxCorrectionRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[allow(non_snake_case)]
pub fn TaxCorrectionRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("VAT correction", &holding_slug)}
                section { class: "fin-card", aria_label: "VAT correction record",
                    {not_found("VAT correction not found")}
                }
            }
        }
    } else {
        TaxCorrectionRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn TaxCorrectionRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    TaxCorrectionRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn TaxCorrectionRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("VAT correction", &holding_slug)}
                section { class: "fin-card", aria_label: "VAT correction record",
                    {not_found("VAT correction not found")}
                }
            }
        }
    } else {
        TaxCorrectionRecordPane(port, holding_slug, id)
    }
}

#[component]
fn TaxCorrectionRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    TaxCorrectionRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn TaxCorrectionRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let detail_res = use_resource(move || {
        let p = first.clone();
        let want = want.trim().to_owned();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_tax_correction_detail(&want).await
            }
        }
    });
    let got = detail_res.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("VAT correction", &holding_slug)}
            section { class: "fin-card", aria_label: "VAT correction record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => match (tax_correction_is(detail, &id), tax_correction_denied_note(&detail.access)) {
                        (false, _) => rsx! {
                            p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                        },
                        (true, Some(note)) => rsx! { p { class: "fin-error", role: "alert", "{note}" } },
                        (true, None) => rsx! {
                            div { key: "{detail.correction.id}", {TaxCorrectionDetailView(port.clone(), detail.clone(), refreshed)} }
                        },
                    },
                    View::Ready(None) => not_found("VAT correction not found"),
                }
            }
        }
    }
}

fn TaxCorrectionDetailView(
    port: Arc<dyn FinancePort>,
    detail: TaxCorrectionDetail,
    done: Callback<()>,
) -> Element {
    let correction = &detail.correction;
    let reviewed = correction.reviewed_by.as_deref().unwrap_or("Not reviewed");
    rsx! {
        div {
            h2 { class: "fin-h2", "VAT correction · {correction.status}" }
            p { class: "fin-muted", "Version {correction.version} · prepared by {correction.prepared_by}" }
            dl { class: "fin-fields",
                div { class: "fin-field", dt { "Root entry" } dd { "{correction.root_entry_id}" } }
                div { class: "fin-field", dt { "Source family" } dd { "{correction.family_source_id}" } }
                div { class: "fin-field", dt { "Reason" } dd { "{correction.reason}" } }
                if let Some(decision) = &correction.review_reason {
                    div { class: "fin-field", dt { "Review decision" } dd { "{decision}" } }
                }
                div { class: "fin-field", dt { "Reviewed by" } dd { "{reviewed}" } }
            }
            p { class: "fin-muted", "Review the complete correction set. Original entries and prior exports remain retained. Approval does not file externally or create another journal." }
            for pair in detail.entries.clone() {
                article { key: "{pair.replacement.id}",
                    h3 { class: "fin-h2", "{pair.previous.document_reference} · {tax_correction_entry_kind(&pair.replacement.source_type)}" }
                    dl { class: "fin-fields",
                        for line in tax_correction_pair_lines(&pair.previous, &pair.replacement) {
                            div { class: "fin-field", key: "{line.label}", dt { "{line.label}" } dd { "{line.previous} → {line.replacement}" } }
                        }
                        div { class: "fin-field", dt { "Tax rules and legal sources" } dd { "{pair.replacement.evidence.legal_basis}" } }
                        div { class: "fin-field", dt { "Tax-point evidence" } dd { "{pair.replacement.evidence.tax_point_evidence}" } }
                        div { class: "fin-field", dt { "Document evidence" } dd { "{pair.replacement.evidence.document_evidence}" } }
                    }
                }
            }
            {TaxCorrectionDecideView(port.clone(), detail.access.clone(), detail.viewer_id.clone(), correction.clone(), done)}
        }
    }
}

fn TaxCorrectionSummaryView(
    port: Arc<dyn FinancePort>,
    workspace: TaxWorkspace,
    correction: TaxCorrection,
    done: Callback<()>,
) -> Element {
    rsx! {
        article {
            dl { class: "fin-fields",
                div { class: "fin-field", dt { "Status" } dd { "{correction.status}" } }
                div { class: "fin-field", dt { "Root entry" } dd { "{correction.root_entry_id}" } }
                div { class: "fin-field", dt { "Reason" } dd { "{correction.reason}" } }
                div { class: "fin-field", dt { "Prepared by" } dd { "{correction.prepared_by}" } }
            }
            {TaxCorrectionDecideView(port.clone(), workspace.access.clone(), workspace.viewer_id.clone(), correction.clone(), done)}
        }
    }
}

fn TaxCorrectionDecideView(
    port: Arc<dyn FinancePort>,
    access: Access,
    viewer_id: Option<String>,
    correction: TaxCorrection,
    done: Callback<()>,
) -> Element {
    if can_decide_tax_correction(&correction, &access, viewer_id.as_deref()) {
        TaxCorrectionDecideForm(port, access, viewer_id, correction, done)
    } else {
        match tax_correction_decide_note(&correction, &access, viewer_id.as_deref()) {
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
struct PreparedTaxCorrectionDecide {
    input: TaxCorrectionDecideDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxCorrectionDecideAttempt {
    key: String,
    input: TaxCorrectionDecideDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxCorrectionDecideReceipt {
    decided: PreparedTaxCorrection,
    input: TaxCorrectionDecideDraft,
}

fn held_tax_correction_decide_uncertain(
    held: Option<&PreparedTaxCorrectionDecide>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_tax_correction_decide_line(_held: &PreparedTaxCorrectionDecide) -> String {
    format!(
        "Result unknown: this correction review may already have landed. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — reopen the correction, or reload, to see whether it landed before changing anything."
    )
}

#[allow(non_snake_case)]
fn TaxCorrectionDecideForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    viewer_id: Option<String>,
    correction: TaxCorrection,
    done: Callback<()>,
) -> Element {
    let reason_id = format!("fin-tax-correction-decide-{}-reason", correction.id);
    let version = correction.version;
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedTaxCorrectionDecide>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<TaxCorrectionDecideAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<TaxCorrectionDecideReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_tax_correction(
                        &a.input.correction_id,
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
                receipt.set(Some(TaxCorrectionDecideReceipt {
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
    let receipt_correction = correction.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let correction_id = receipt_correction.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_tax_correction_detail(&correction_id)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the correction was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let correction_prepare = correction.clone();
    let access_prepare = access.clone();
    let viewer_prepare = viewer_id.clone();
    let prepare_cb = Callback::new(move |approve: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_tax_correction_decide_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_tax_correction_decide_line(held_item)));
            }
            return;
        }
        match build_tax_correction_decide(
            &correction_prepare,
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
                    .and_then(|nonce| tax_correction_decision_key(approve, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedTaxCorrectionDecide { input, key }));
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
        attempt.set(Some(TaxCorrectionDecideAttempt {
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
        || held_tax_correction_decide_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let _ = viewer_id;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Record correction review decision" }
            p { class: "fin-muted", "This decision applies to the prepared correction set (version {version}). Reviewing needs finance.write and finance.approve from a reviewer other than the preparer." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This correction was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{reason_id}", "Review reason" }
                textarea { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(true), "Approve correction set" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call(false), "Return correction set" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending correction decision…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.approve { "Approve" } else { "Return" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Recording…" } else if current.input.approve { "Approve correction set" } else { "Return correction set" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh correction" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_tax_correction_decide_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the correction is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh correction" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Correction decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{tax_correction_decide_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the correction record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The correction was decided, but it could not be re-read ({error_line(error)}). Reopen this correction before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_tax_correction_decide(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the correction record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this correction before doing anything else with it." }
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

fn TaxPackagePrepareView(
    port: Arc<dyn FinancePort>,
    workspace: TaxWorkspace,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        TaxPackagePrepareForm(port, workspace, done)
    } else {
        match tax_write_note(&workspace.access) {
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
struct PreparedTaxPackageForm {
    input: TaxPackagePrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxPackageAttemptForm {
    key: String,
    input: TaxPackagePrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxPackageReceiptForm {
    prepared: PreparedTaxPackage,
    input: TaxPackagePrepareDraft,
}

fn held_tax_package_uncertain(
    held: Option<&PreparedTaxPackageForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_tax_package_line(held: &PreparedTaxPackageForm) -> String {
    format!(
        "Result unknown: a workpaper package for {} may already have been prepared. Try again resends exactly this package under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the register, or reload, to see whether it landed before changing anything.",
        held.input.input.filing_month
    )
}

#[allow(non_snake_case)]
fn TaxPackagePrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: TaxWorkspace,
    done: Callback<()>,
) -> Element {
    let mut kind_in = use_signal(|| "original".to_owned());
    let mut original_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedTaxPackageForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<TaxPackageAttemptForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<TaxPackageReceiptForm>);
    let prep_port = port.clone();
    let prep_res = use_resource(move || {
        let p = prep_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_tax_package(&a.input.input, &a.key).await,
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
                receipt.set(Some(TaxPackageReceiptForm {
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
    let receipt_chart = workspace.chart_id.clone();
    let receipt_month = workspace.filing_month.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let chart = receipt_chart.clone();
        let month = receipt_month.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_tax_workspace(Some(&chart), Some(&month)).await),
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
        if held_tax_package_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_tax_package_line(held_item)));
            }
            return;
        }
        match build_tax_package_prepare(
            &workspace_prepare,
            &kind_in.read().clone(),
            &original_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| tax_package_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedTaxPackageForm { input, key }));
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
        attempt.set(Some(TaxPackageAttemptForm {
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
    let original_now = original_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_tax_package_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let filed_originals: Vec<TaxPackage> = workspace
        .packages
        .iter()
        .filter(|package| {
            package.filing_kind == "original"
                && matches!(package.status.as_str(), "filed" | "paid")
        })
        .cloned()
        .collect();
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare the PP30 workpaper" }
            p { class: "fin-muted", "This snapshots the approved register and the GL count for the selected month. The server refuses to prepare unless it is ready." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This package was prepared below." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-tax-package-kind", "Filing kind" }
                select { id: "fin-tax-package-kind", class: "fin-select", value: "{kind_now}", disabled: busy || locked,
                    onchange: move |event| { kind_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "original", "Original filing" }
                    option { value: "additional", "Additional filing (after the original)" }
                }
                if kind_now == "additional" {
                    label { class: "fin-label", r#for: "fin-tax-package-original", "Filed original package" }
                    if filed_originals.is_empty() {
                        p { class: "fin-muted", "No filed original package is available for this month." }
                    } else {
                        select { id: "fin-tax-package-original", class: "fin-select", value: "{original_now}", disabled: busy || locked,
                            onchange: move |event| { original_in.set(event.value()); reset_prepared.call(()); },
                            option { value: "", "Choose the filed original" }
                            for package in filed_originals.clone() {
                                option { key: "{package.id}", value: "{package.id}", "{package.filing_kind} · {package.status} · version {package.version}" }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-tax-package-reason", "Preparation reason" }
                textarea { id: "fin-tax-package-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare workpaper package" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending prepare request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared package" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Filing month" } dd { "{current.input.input.filing_month}" } }
                            div { class: "fin-field", dt { "Kind" } dd { "{current.input.input.filing_kind}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this package. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare workpaper package" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh register" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_tax_package_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this package, so nothing was prepared. Try again resends exactly this package under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh register" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Package prepared" }
                    p { class: "fin-balance-ok", role: "status", "{tax_package_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the register…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The package was prepared, but the register could not be re-read ({error_line(error)}). Reopen this package before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_tax_package_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the register carries this package." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this package before doing anything else with it." }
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

fn tax_package_fields(package: &TaxPackage) -> Element {
    let month = package.filing_month.as_deref().unwrap_or("—");
    let reference = package.filing_reference.as_deref().unwrap_or("Not filed");
    let hash = package.export_hash.as_deref().unwrap_or("Not exported");
    let reviewed = package.reviewed_by.as_deref().unwrap_or("Not reviewed");
    let approved = package.approved_by.as_deref().unwrap_or("Not approved");
    let reason = package.reason.as_deref().unwrap_or("—");
    let review_reason = package.review_reason.as_deref().unwrap_or("—");
    rsx! {
        article {
            dl { class: "fin-fields",
                div { class: "fin-field", dt { "Filing" } dd { "{package.filing_kind} · {month} · {package.status}" } }
                div { class: "fin-field", dt { "Version" } dd { "{package.version}" } }
                div { class: "fin-field", dt { "Prepared by" } dd { "{package.prepared_by}" } }
                div { class: "fin-field", dt { "Reviewed by" } dd { "{reviewed}" } }
                div { class: "fin-field", dt { "Approved by" } dd { "{approved}" } }
                div { class: "fin-field", dt { "Reason" } dd { "{reason}" } }
                div { class: "fin-field", dt { "Review reason" } dd { "{review_reason}" } }
                div { class: "fin-field", dt { "Filing reference" } dd { "{reference}" } }
                div { class: "fin-field", dt { "Export hash" } dd { "{hash}" } }
            }
        }
    }
}

fn TaxPackageSummaryView(
    port: Arc<dyn FinancePort>,
    workspace: TaxWorkspace,
    package: TaxPackage,
    done: Callback<()>,
) -> Element {
    let ready = tax_reconciliation_ready(&workspace);
    rsx! {
        div {
            {tax_package_fields(&package)}
            {TaxPackageActionView(port.clone(), workspace.access.clone(), workspace.viewer_id.clone(), package.clone(), ready, done)}
            {TaxPackageExportView(port.clone(), workspace.access.clone(), package.clone(), ready, done)}
            {TaxFilingView(port.clone(), workspace.access.clone(), package.clone(), done)}
        }
    }
}

pub fn tax_package_is(detail: &TaxPackageDetail, id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && detail.package.id == id
}

pub fn tax_package_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this tax package.".to_owned())
    }
}

#[allow(non_snake_case)]
pub fn TaxPackageRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            TaxPackageRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[allow(non_snake_case)]
pub fn TaxPackageRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("VAT workpaper package", &holding_slug)}
                section { class: "fin-card", aria_label: "VAT workpaper package record",
                    {not_found("VAT workpaper package not found")}
                }
            }
        }
    } else {
        TaxPackageRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn TaxPackageRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    TaxPackageRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn TaxPackageRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("VAT workpaper package", &holding_slug)}
                section { class: "fin-card", aria_label: "VAT workpaper package record",
                    {not_found("VAT workpaper package not found")}
                }
            }
        }
    } else {
        TaxPackageRecordPane(port, holding_slug, id)
    }
}

#[component]
fn TaxPackageRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    TaxPackageRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn TaxPackageRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.trim().to_owned();
    let detail_res = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_tax_package_detail(&want).await
            }
        }
    });
    let got = detail_res.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("VAT workpaper package", &holding_slug)}
            section { class: "fin-card", aria_label: "VAT workpaper package record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => match (tax_package_is(detail, &id), tax_package_denied_note(&detail.access)) {
                        (false, _) => rsx! {
                            p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                        },
                        (true, Some(note)) => rsx! { p { class: "fin-error", role: "alert", "{note}" } },
                        (true, None) => rsx! {
                            div { key: "{detail.package.id}", {TaxPackageDetailView(port.clone(), detail.clone(), refreshed)} }
                        },
                    },
                    View::Ready(None) => not_found("VAT workpaper package not found"),
                }
            }
        }
    }
}

fn TaxPackageDetailView(
    port: Arc<dyn FinancePort>,
    detail: TaxPackageDetail,
    done: Callback<()>,
) -> Element {
    let package = &detail.package;
    let ready = detail.current_register_matches && detail.pending_corrections == 0;
    rsx! {
        div {
            h2 { class: "fin-h2", "PP30 workpaper · {package.filing_kind} · {package.status}" }
            {tax_package_fields(package)}
            dl { class: "fin-fields",
                div { class: "fin-field", dt { "Output VAT" } dd { "{thb(detail.result.output_vat_minor)}" } }
                div { class: "fin-field", dt { "Input VAT" } dd { "{thb(detail.result.input_vat_minor)}" } }
                div { class: "fin-field", dt { "Deductible input VAT" } dd { "{thb(detail.result.deductible_input_minor)}" } }
                div { class: "fin-field", dt { "Disallowed input VAT" } dd { "{thb(detail.result.disallowed_input_minor)}" } }
                div { class: "fin-field", dt { "Net VAT" } dd { "{thb(detail.result.net_minor)}" } }
                div { class: "fin-field", dt { "Payable" } dd { "{thb(detail.result.payable_minor)}" } }
                div { class: "fin-field", dt { "Credit" } dd { "{thb(detail.result.credit_minor)}" } }
                div { class: "fin-field", dt { "Register still current" } dd { if detail.current_register_matches { "Yes" } else { "No" } } }
                div { class: "fin-field", dt { "Pending corrections" } dd { "{detail.pending_corrections}" } }
            }
            h2 { class: "fin-h2", "Frozen register snapshot" }
            if detail.register.is_empty() {
                p { class: "fin-muted", "No entries were frozen into this package." }
            }
            for entry in detail.register.clone() {
                p { class: "fin-muted", key: "{entry.id}", "{entry.document_reference} · {entry.direction} · {tax_treatment_label(&entry.treatment)} · claim {entry.claim_month} · VAT {thb(entry.tax_minor)} · deductible {thb(entry.deductible_minor)}" }
            }
            h2 { class: "fin-h2", "Package events" }
            for event in detail.events.clone() {
                p { class: "fin-muted", key: "{event.id}", "Version {event.version} · {event.action} · {event.actor_id}" }
            }
            {TaxPackageActionView(port.clone(), detail.access.clone(), detail.viewer_id.clone(), package.clone(), ready, done)}
            {TaxPackageExportView(port.clone(), detail.access.clone(), package.clone(), ready, done)}
            {TaxFilingView(port.clone(), detail.access.clone(), package.clone(), done)}
        }
    }
}

fn TaxPackageActionView(
    port: Arc<dyn FinancePort>,
    access: Access,
    viewer_id: Option<String>,
    package: TaxPackage,
    ready: bool,
    done: Callback<()>,
) -> Element {
    let can_approve = can_approve_tax_package(&package, &access, viewer_id.as_deref(), ready);
    let can_supersede = can_supersede_tax_package(&package, &access, viewer_id.as_deref());
    if can_approve || can_supersede {
        TaxPackageActionForm(port, access, viewer_id, package, ready, done)
    } else {
        rsx! {
            div { class: "fin-void",
                if let Some(note) = tax_package_approve_note(&package, &access, viewer_id.as_deref(), ready) {
                    if package.status == "prepared" {
                        p { class: "fin-muted", "{note}" }
                    }
                }
                if let Some(note) = tax_package_supersede_note(&package, &access, viewer_id.as_deref()) {
                    p { class: "fin-muted", "{note}" }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedTaxPackageAction {
    input: TaxPackageActionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxPackageActionAttempt {
    key: String,
    input: TaxPackageActionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxPackageActionReceipt {
    decided: DecidedTax,
    input: TaxPackageActionDraft,
}

fn held_tax_package_action_uncertain(
    held: Option<&PreparedTaxPackageAction>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_tax_package_action_line(held: &PreparedTaxPackageAction) -> String {
    format!(
        "Result unknown: this {} decision for the workpaper package may already have landed. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — reopen the package, or reload, to see whether it landed before changing anything.",
        held.input.action
    )
}

#[allow(non_snake_case)]
fn TaxPackageActionForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    viewer_id: Option<String>,
    package: TaxPackage,
    ready: bool,
    done: Callback<()>,
) -> Element {
    let reason_id = format!("fin-tax-package-action-{}-reason", package.id);
    let version = package.version;
    let can_approve = can_approve_tax_package(&package, &access, viewer_id.as_deref(), ready);
    let can_supersede = can_supersede_tax_package(&package, &access, viewer_id.as_deref());
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedTaxPackageAction>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<TaxPackageActionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<TaxPackageActionReceipt>);
    let action_port = port.clone();
    let action_res = use_resource(move || {
        let p = action_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    match a.input.action.as_str() {
                        "approve" => p
                            .approve_tax_package(
                                &a.input.package_id,
                                a.input.expected_version,
                                &a.input.reason,
                                &a.key,
                            )
                            .await,
                        _ => p
                            .supersede_tax_package(
                                &a.input.package_id,
                                a.input.expected_version,
                                &a.input.reason,
                                &a.key,
                            )
                            .await,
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
        let outcome = (*action_res.read()).clone().flatten();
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
                receipt.set(Some(TaxPackageActionReceipt {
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
    let receipt_package = package.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let package_id = receipt_package.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_tax_package_detail(&package_id)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the package was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let package_prepare = package.clone();
    let access_prepare = access.clone();
    let viewer_prepare = viewer_id.clone();
    let prepare_cb = Callback::new(move |action: String| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_tax_package_action_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_tax_package_action_line(held_item)));
            }
            return;
        }
        match build_tax_package_action(
            &package_prepare,
            &access_prepare,
            viewer_prepare.as_deref(),
            ready,
            &action,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                let key = erpx_client::new_intent_nonce().and_then(|nonce| {
                    if action == "approve" {
                        tax_package_approve_key(&nonce)
                    } else {
                        tax_package_supersede_key(&nonce)
                    }
                });
                match key {
                    Some(key) => {
                        prepared.set(Some(PreparedTaxPackageAction { input, key }));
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
        attempt.set(Some(TaxPackageActionAttempt {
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
        || held_tax_package_action_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide the workpaper package" }
            p { class: "fin-muted", "This decision applies to the frozen package (version {version}). Approval needs finance.write and finance.approve from a reviewer other than the preparer; superseding needs the preparer or a finance approver." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This package was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{reason_id}", "Decision reason" }
                textarea { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if can_approve {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("approve".to_owned()), "Approve for export" }
                        }
                        if can_supersede {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("supersede".to_owned()), "Supersede package" }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending package decision…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Action" } dd { "{current.input.action}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Recording…" } else if current.input.action == "approve" { "Approve for export" } else { "Supersede package" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh package" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_tax_package_action_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the package is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh package" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Package decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{tax_package_action_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the package record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The package was decided, but it could not be re-read ({error_line(error)}). Reopen this package before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_tax_package_action(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the package record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this package before doing anything else with it." }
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

fn TaxPackageExportView(
    port: Arc<dyn FinancePort>,
    access: Access,
    package: TaxPackage,
    ready: bool,
    done: Callback<()>,
) -> Element {
    if can_export_tax_package(&package, &access, ready) {
        TaxPackageExportForm(port, access, package, ready, done)
    } else {
        match tax_package_export_note(&package, &access, ready) {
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
struct PreparedTaxExport {
    input: TaxPackageActionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxExportAttempt {
    key: String,
    input: TaxPackageActionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxExportReceipt {
    exported: ExportedTaxPackage,
    input: TaxPackageActionDraft,
}

fn held_tax_export_uncertain(
    held: Option<&PreparedTaxExport>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_tax_export_line(_held: &PreparedTaxExport) -> String {
    "Result unknown: this export may already have landed. Try again resends exactly this export under the same reference, so it cannot export twice. Terms are locked until this resolves — reopen the package, or reload, to see whether it landed before changing anything.".to_owned()
}

#[allow(non_snake_case)]
fn TaxPackageExportForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    package: TaxPackage,
    ready: bool,
    done: Callback<()>,
) -> Element {
    let reason_id = format!("fin-tax-package-export-{}-reason", package.id);
    let version = package.version;
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedTaxExport>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<TaxExportAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<TaxExportReceipt>);
    let export_port = port.clone();
    let export_res = use_resource(move || {
        let p = export_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.export_tax_package(
                        &a.input.package_id,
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
        let outcome = (*export_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(exported) => {
                latched_uncertain.set(false);
                receipt.set(Some(TaxExportReceipt {
                    exported,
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
    let receipt_package = package.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let package_id = receipt_package.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_tax_package_detail(&package_id)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the package was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let package_prepare = package.clone();
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_tax_export_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_tax_export_line(held_item)));
            }
            return;
        }
        match build_tax_package_action(
            &package_prepare,
            &access_prepare,
            None,
            ready,
            "export",
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| tax_package_export_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedTaxExport { input, key }));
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
        attempt.set(Some(TaxExportAttempt {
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
        || held_tax_export_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Export the PP30 workpaper" }
            p { class: "fin-muted", "Export issues the frozen package CSV (version {version}). The exported content stays on this package; filing records the portal receipt against it." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This package was exported below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{reason_id}", "Export reason" }
                textarea { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare export" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending export request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared export" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Exporting uses the secure reference held for this export. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Exporting…" } else { "Export workpaper CSV" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh package" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_tax_export_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this export, so the package is unchanged. Try again resends exactly this export under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh package" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Export confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{tax_package_export_notice(&current_receipt.exported, &current_receipt.input)}" }
                    for line in current_receipt.exported.content.lines().take(5) {
                        p { class: "fin-muted", "{line}" }
                    }
                    p { class: "fin-muted", "File {current_receipt.exported.filename} · {current_receipt.exported.content.lines().count()} lines." }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the package record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The package was exported, but it could not be re-read ({error_line(error)}). Reopen this package before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_tax_package_export(&current_receipt.exported, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the package record carries this export." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this package before doing anything else with it." }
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

fn TaxFilingView(
    port: Arc<dyn FinancePort>,
    access: Access,
    package: TaxPackage,
    done: Callback<()>,
) -> Element {
    if can_file_tax_package(&package, &access) {
        TaxFilingForm(port, access, package, done)
    } else if package.status == "exported" && !access.can_write() {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-muted", "Your role can view this package but cannot record a filing. Recording needs the finance.write permission." }
            }
        }
    } else {
        rsx! {}
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedTaxFilingForm {
    input: TaxFilingDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxFilingAttemptForm {
    key: String,
    input: TaxFilingDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TaxFilingReceiptForm {
    decided: DecidedTax,
    input: TaxFilingDraft,
}

fn held_tax_filing_uncertain(
    held: Option<&PreparedTaxFilingForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_tax_filing_line(held: &PreparedTaxFilingForm) -> String {
    format!(
        "Result unknown: filing {} may already have been recorded. Try again resends exactly this filing under the same reference, so it cannot record twice. Terms are locked until this resolves — reopen the package, or reload, to see whether it landed before changing anything.",
        held.input.input.filing_reference
    )
}

#[allow(non_snake_case)]
fn TaxFilingForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    package: TaxPackage,
    done: Callback<()>,
) -> Element {
    let prefix = format!("fin-tax-filing-{}", package.id);
    let version = package.version;
    let mut reason_in = use_signal(String::new);
    let mut reference_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut receipt_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedTaxFilingForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<TaxFilingAttemptForm>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<TaxFilingReceiptForm>);
    let file_port = port.clone();
    let file_res = use_resource(move || {
        let p = file_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.file_tax_package(&a.input.package_id, &a.input.input, &a.key).await,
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
        let outcome = (*file_res.read()).clone().flatten();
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
                receipt.set(Some(TaxFilingReceiptForm {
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
    let receipt_package = package.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let package_id = receipt_package.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_tax_package_detail(&package_id)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the package was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let package_prepare = package.clone();
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_tax_filing_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_tax_filing_line(held_item)));
            }
            return;
        }
        match build_tax_filing(
            &package_prepare,
            &access_prepare,
            &reason_in.read().clone(),
            &reference_in.read().clone(),
            &date_in.read().clone(),
            &receipt_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| tax_package_file_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedTaxFilingForm { input, key }));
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
        attempt.set(Some(TaxFilingAttemptForm {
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
    let reference_now = reference_in.read().clone();
    let date_now = date_in.read().clone();
    let receipt_now_text = receipt_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_tax_filing_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let reason_id = format!("{prefix}-reason");
    let reference_id = format!("{prefix}-reference");
    let date_id = format!("{prefix}-date");
    let receipt_id = format!("{prefix}-receipt");
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Record the filing receipt" }
            p { class: "fin-muted", "This records the portal receipt against the exported package (version {version}). It needs the finance.write permission." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This filing was recorded below. Reopen the package to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{reason_id}", "Filing reason" }
                textarea { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{reference_id}", "Filing / receipt reference" }
                input { id: "{reference_id}", class: "fin-input", value: "{reference_now}", disabled: busy || locked, oninput: move |event| { reference_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{date_id}", "Filed date" }
                input { id: "{date_id}", class: "fin-input", value: "{date_now}", disabled: busy || locked, oninput: move |event| { date_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "{receipt_id}", "Filing receipt evidence" }
                textarea { id: "{receipt_id}", class: "fin-input", value: "{receipt_now_text}", disabled: busy || locked, oninput: move |event| { receipt_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare filing receipt" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending filing request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared filing" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Reference" } dd { "{current.input.input.filing_reference}" } }
                            div { class: "fin-field", dt { "Filed date" } dd { "{current.input.input.filed_date}" } }
                            div { class: "fin-field", dt { "Receipt evidence" } dd { "{current.input.input.receipt_evidence}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Recording uses the secure reference held for this filing. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Recording…" } else { "Record filing receipt" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh package" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_tax_filing_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this filing, so the package is unchanged. Try again resends exactly this filing under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh package" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Filing confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{tax_filing_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the package record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The filing was recorded, but the package could not be re-read ({error_line(error)}). Reopen this package before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_tax_filing(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the package record carries this filing." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this package before doing anything else with it." }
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
mod tax_correction_record_section_tests {
    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
    use dioxus::prelude::{Element, Props};

    use super::*;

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

        fn get_tax_correction_detail<'a>(
            &'a self,
            id: &'a str,
        ) -> crate::port::Fut<'a, Option<TaxCorrectionDetail>> {
            self.seen
                .lock()
                .expect("seen lock")
                .push(id.to_owned());
            let denied = self.denied;
            Box::pin(async move {
                if denied {
                    Err(FinanceError::Forbidden(
                        "VAT corrections are denied for this holding".to_owned(),
                    ))
                } else {
                    Ok(None)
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
            TaxCorrectionRecordPaneSection(
                props.port.0.clone(),
                "acme".to_owned(),
                "correction-1".to_owned(),
                props.section,
            )
        } else {
            TaxCorrectionRecordSection(
                props.port.0.clone(),
                "acme".to_owned(),
                "correction-1".to_owned(),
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
    fn tax_correction_bogus_section_denies_without_load() {
        for pane in [false, true] {
            let (texts, seen) =
                render_section(false, Some("history".to_owned()), pane);
            assert!(has(&texts, "VAT correction not found"), "{texts:?}");
            assert!(seen.is_empty(), "{seen:?}");
        }
    }

    #[test]
    fn tax_correction_overview_section_loads_record() {
        for section in [None, Some("overview".to_owned())] {
            let (texts, seen) = render_section(false, section, false);
            assert_eq!(seen, vec!["correction-1".to_owned()]);
            assert!(has(&texts, "VAT correction not found"), "{texts:?}");
        }
    }

    #[test]
    fn tax_correction_overview_section_surfaces_forbidden() {
        let (texts, seen) = render_section(true, Some("overview".to_owned()), true);
        assert_eq!(seen, vec!["correction-1".to_owned()]);
        assert!(
            has(&texts, "VAT corrections are denied for this holding"),
            "{texts:?}"
        );
    }
}

#[cfg(test)]
mod tax_entry_record_section_tests {
    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
    use dioxus::prelude::{Element, Props};

    use super::*;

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

        fn get_tax_entry_detail<'a>(
            &'a self,
            id: &'a str,
        ) -> crate::port::Fut<'a, Option<TaxEntryDetail>> {
            self.seen
                .lock()
                .expect("seen lock")
                .push(id.to_owned());
            let denied = self.denied;
            Box::pin(async move {
                if denied {
                    Err(FinanceError::Forbidden(
                        "Tax entries are denied for this holding".to_owned(),
                    ))
                } else {
                    Ok(None)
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
            TaxEntryRecordPaneSection(
                props.port.0.clone(),
                "acme".to_owned(),
                "entry-1".to_owned(),
                props.section,
            )
        } else {
            TaxEntryRecordSection(
                props.port.0.clone(),
                "acme".to_owned(),
                "entry-1".to_owned(),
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
    fn tax_entry_bogus_section_denies_without_load() {
        for pane in [false, true] {
            let (texts, seen) =
                render_section(false, Some("history".to_owned()), pane);
            assert!(has(&texts, "Tax entry not found"), "{texts:?}");
            assert!(seen.is_empty(), "{seen:?}");
        }
    }

    #[test]
    fn tax_entry_overview_section_loads_record() {
        for section in [None, Some("overview".to_owned())] {
            let (texts, seen) = render_section(false, section, false);
            assert_eq!(seen, vec!["entry-1".to_owned()]);
            assert!(has(&texts, "Tax entry not found"), "{texts:?}");
        }
    }

    #[test]
    fn tax_entry_overview_section_surfaces_forbidden() {
        let (texts, seen) = render_section(true, Some("overview".to_owned()), true);
        assert_eq!(seen, vec!["entry-1".to_owned()]);
        assert!(
            has(&texts, "Tax entries are denied for this holding"),
            "{texts:?}"
        );
    }
}

#[cfg(test)]
mod tax_package_record_section_tests {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
    use dioxus::prelude::{Element, Props};
    use std::sync::Arc;

    use super::*;

    struct SectionFake;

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
        id: String,
        section: Option<String>,
        pane: bool,
    }

    fn root(props: SectionProps) -> Element {
        if props.pane {
            TaxPackageRecordPaneSection(
                props.port.0.clone(),
                "acme".to_owned(),
                props.id,
                props.section,
            )
        } else {
            TaxPackageRecordSection(
                props.port.0.clone(),
                "acme".to_owned(),
                props.id,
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

    fn render_section(id: &str, section: Option<String>, pane: bool) -> Vec<String> {
        let port: Arc<dyn FinancePort> = Arc::new(SectionFake);
        let mut dom = VirtualDom::new_with_props(
            root,
            SectionProps {
                port: TestPort(port),
                id: id.to_owned(),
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
        texts
    }

    fn has(texts: &[String], want: &str) -> bool {
        texts.iter().any(|text| text.contains(want))
    }

    #[test]
    fn tax_package_bogus_section_denies_without_load() {
        for pane in [false, true] {
            for section in ["history", "overview/extra", " overview", "register"] {
                let texts = render_section("pkg-1", Some(section.to_owned()), pane);
                assert!(has(&texts, "VAT workpaper package not found"), "{texts:?}");
                assert!(
                    !has(&texts, "tax package detail is not available on this connection"),
                    "{texts:?}"
                );
            }
        }
    }

    #[test]
    fn tax_package_overview_section_loads_record() {
        for pane in [false, true] {
            for section in [None, Some("overview".to_owned())] {
                let texts = render_section("pkg-1", section, pane);
                assert!(
                    has(&texts, "tax package detail is not available on this connection"),
                    "{texts:?}"
                );
                assert!(!has(&texts, "VAT workpaper package not found"), "{texts:?}");
            }
        }
    }
}
