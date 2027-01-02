//! Finance owner-write command model.
//!
//! A finance owner write is a typed `kind` discriminator plus an ordered array
//! of positional bind values. The kind allow-list is owned here, in the Finance
//! domain, and the matching SQL lives in the owner adapter crate. Values are
//! validated as bounded JSON scalars; the transport never accepts SQL text.
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const MAX_VALUES: usize = 8192;
pub const MAX_VALUE_BYTES: usize = 8 * 1024;
pub const MAX_KIND_BYTES: usize = 96;

/// Kind prefix for the native attachment version step. The suffix is an exact
/// allow-listed attachment target type resolved in the owner adapter; no
/// caller-supplied text ever becomes SQL.
pub const ATTACHMENT_VERSION_STEP_PREFIX: &str = "finance_attachment_version_step_";

#[derive(Clone, Debug, serde::Serialize)]
pub struct OwnerStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

/// Optional workflow-compatible receipt envelope. The statement kind still
/// selects the owner SQL; these fields carry the caller's replay identity so
/// one native command can write the same receipt shape as `executeCommand`.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct OwnerWriteEnvelope {
    pub operation: Option<String>,
    pub record_id: Option<String>,
    pub request_hash: Option<String>,
    pub result: Option<Value>,
    pub authority: Option<Value>,
}

impl OwnerWriteEnvelope {
    /// Whether any caller receipt fact is present.
    pub fn present(&self) -> bool {
        self.operation.is_some()
            || self.record_id.is_some()
            || self.request_hash.is_some()
            || self.result.is_some()
            || self.authority.is_some()
    }

    /// Enforce the same bounds the Commerce/People-Payroll envelope parsers use.
    /// Unknown or oversized identity facts fail closed before any I/O.
    pub fn validate(&self) -> Result<(), BusinessError> {
        if let Some(operation) = self.operation.as_deref()
            && (operation.is_empty()
                || operation.chars().count() > 180
                || !operation
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')))
        {
            return Err(invalid());
        }
        if let Some(record_id) = self.record_id.as_deref()
            && (record_id.is_empty()
                || record_id.chars().count() > 200
                || record_id.bytes().any(|b| b.is_ascii_control()))
        {
            return Err(invalid());
        }
        if let Some(hash) = self.request_hash.as_deref()
            && (hash.chars().count() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(invalid());
        }
        if let Some(result) = self.result.as_ref()
            && result.to_string().chars().count() > 64 * 1024
        {
            return Err(invalid());
        }
        if let Some(authority) = self.authority.as_ref()
            && (!authority.is_object() || authority.to_string().chars().count() > 16 * 1024)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FINANCE_OWNER_WRITE_INVALID",
        "Review the finance owner write request.",
    )
}

pub fn unsupported_kind() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FINANCE_OWNER_WRITE_KIND_UNSUPPORTED",
        "The finance owner write kind is not supported.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_OWNER_WRITE_UNAVAILABLE",
        "The native Finance owner write is unavailable.",
    )
}

pub const SERIALIZATION_RETRYABLE_CODE: &str = "FINANCE_OWNER_WRITE_SERIALIZATION_RETRYABLE";

pub fn serialization_retryable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        SERIALIZATION_RETRYABLE_CODE,
        "The native Finance owner write is unavailable.",
    )
}

/// Every statement kind this owner will serve. The HTTP ingress rejects any
/// other kind before it reaches a backend, so no caller-supplied SQL is ever
/// interpreted.
pub const SUPPORTED_KINDS: &[&str] = &[
    "acquisition_decide",
    "acquisition_insert",
    "acquisition_supersede",
    "ai_stmt_1",
    "ai_stmt_10",
    "ai_stmt_11",
    "ai_stmt_12",
    "ai_stmt_13",
    "ai_stmt_14",
    "ai_stmt_15",
    "ai_stmt_16",
    "ai_stmt_17",
    "ai_stmt_18",
    "ai_stmt_2",
    "ai_stmt_3",
    "ai_stmt_4",
    "ai_stmt_5",
    "ai_stmt_6",
    "ai_stmt_7",
    "ai_stmt_8",
    "ai_stmt_9",
    "approve_no_charge",
    "asset_depreciation_event",
    "bump_policy_edition",
    "collab_accrual_run_post",
    "collab_accrual_run_prepare",
    "collab_accrual_schedule",
    "collab_accrual_schedule_decision",
    "collab_ai_dismiss",
    "collab_ai_policy",
    "collab_ai_reserve_new",
    "collab_ai_reserve_retry",
    "collab_asset_activate",
    "collab_asset_cancel",
    "collab_asset_create",
    "collab_asset_depreciate",
    "collab_asset_disposal_decide",
    "collab_asset_disposal_prepare",
    "collab_asset_edit",
    "collab_bank_csv_mapping_insert",
    "collab_bank_import",
    "collab_bank_import_file_insert",
    "collab_bank_match_group_decide",
    "collab_bank_match_group_propose",
    "collab_billing_correction_post",
    "collab_billing_correction_post_refund",
    "collab_billing_correction_prepare",
    "collab_billing_correction_reject",
    "collab_books_dimension",
    "collab_books_rule",
    "collab_calc_run_approve",
    "collab_calc_run_prepare",
    "collab_calc_run_review",
    "collab_finance_accounting_profile_create",
    "collab_finance_accounting_profile_decide",
    "collab_finance_collection_decide",
    "collab_finance_collection_deliver",
    "collab_finance_collection_prepare",
    "collab_finance_collection_revise",
    "collab_finance_company_tool_set",
    "collab_finance_group_entity",
    "collab_finance_intercompany_create",
    "collab_finance_intercompany_decide",
    "collab_finance_tax_identity_approve",
    "collab_finance_tax_identity_decide",
    "collab_finance_tax_identity_insert",
    "collab_finance_tax_identity_update",
    "collab_hospitality_tax_doc_decide_verified",
    "collab_hospitality_tax_doc_decide_voided",
    "collab_hospitality_tax_doc_record",
    "collab_instrument_edition_decision",
    "collab_instrument_edition_insert",
    "collab_instrument_run_decision",
    "collab_instrument_run_insert",
    "collab_instrument_run_reverse",
    "collab_intercompany_pair_confirm",
    "collab_intercompany_pair_create",
    "collab_intercompany_pair_void",
    "collab_payment_allocate",
    "collab_plan_edition_create",
    "collab_plan_edition_review",
    "collab_plan_snapshot",
    "collab_refund_approve",
    "collab_refund_exception",
    "collab_refund_export",
    "collab_refund_prepare",
    "collab_statement_package",
    "collab_statement_package_decision",
    "collab_tax_entry_decision",
    "collab_tax_entry_insert",
    "collab_tax_package_approve",
    "collab_tax_package_export",
    "collab_tax_package_file",
    "collab_tax_package_prepare",
    "collab_tax_package_supersede",
    "collab_thai_doc_change_insert",
    "collab_vat_correction_decide",
    "collab_vat_correction_prepare",
    "collab_wh_assessment_approve",
    "collab_wh_assessment_decision",
    "collab_wh_assessment_insert",
    "collab_wh_package_decision",
    "collab_wh_package_insert",
    "collab_year_closing",
    "collab_year_closing_decision",
    "commerce_allocation_insert",
    "commerce_invoice_adjust",
    "commerce_invoice_insert",
    "commerce_invoice_outstanding",
    "commerce_journal_insert",
    "commerce_journal_lines_insert",
    "commerce_party_insert",
    "commerce_party_update",
    "commerce_payment_insert",
    "commerce_refund_obligation_insert",
    "consolidation_run_update_approve",
    "consolidation_run_update_publish",
    "consolidation_run_update_review",
    "currency_preference_insert",
    "currency_scale_insert",
    "decide_contract",
    "decide_policy_edition",
    "decide_policy_run",
    "decide_recognition",
    "elimination_approve",
    "elimination_event_decide",
    "elimination_event_prepare",
    "elimination_insert",
    "elimination_post",
    "expense_employee_party",
    "expense_invoice_voided",
    "expense_journal_reversed",
    "expense_payable_invoice",
    "expense_reversal_journal",
    "expense_reversal_lines",
    "finance_command_receipt",
    "finance_stmt_1",
    "finance_stmt_10",
    "finance_stmt_11",
    "finance_stmt_12",
    "finance_stmt_13",
    "finance_stmt_14",
    "finance_stmt_15",
    "finance_stmt_16",
    "finance_stmt_17",
    "finance_stmt_18",
    "finance_stmt_19",
    "finance_stmt_2",
    "finance_stmt_20",
    "finance_stmt_21",
    "finance_stmt_22",
    "finance_stmt_23",
    "finance_stmt_24",
    "finance_stmt_25",
    "finance_stmt_26",
    "finance_stmt_27",
    "finance_stmt_28",
    "finance_stmt_29",
    "finance_stmt_3",
    "finance_stmt_30",
    "finance_stmt_31",
    "finance_stmt_32",
    "finance_stmt_33",
    "finance_stmt_34",
    "finance_stmt_35",
    "finance_stmt_36",
    "finance_stmt_37",
    "finance_stmt_38",
    "finance_stmt_39",
    "finance_stmt_4",
    "finance_stmt_40",
    "finance_stmt_41",
    "finance_stmt_42",
    "finance_stmt_43",
    "finance_stmt_44",
    "finance_stmt_45",
    "finance_stmt_46",
    "finance_stmt_47",
    "finance_stmt_48",
    "finance_stmt_49",
    "finance_stmt_5",
    "finance_stmt_6",
    "finance_stmt_7",
    "finance_stmt_8",
    "finance_stmt_9",
    "fx_rate_insert",
    "group_calc_event_decide",
    "group_calc_event_prepare",
    "group_calc_run_decide",
    "group_calc_run_insert",
    "journal_insert",
    "journal_lines_credit",
    "journal_lines_debit",
    "journal_post",
    "money_snapshot_batch_insert",
    "money_snapshot_insert",
    "money_snapshot_insert2",
    "money_snapshot_insert3",
    "ownership_interest_decide",
    "ownership_interest_insert",
    "ownership_interest_retire",
    "pos_account_insert",
    "pos_allocation_insert",
    "pos_bank_match",
    "pos_bank_match_payout",
    "pos_invoice_insert",
    "pos_journal_insert",
    "pos_journal_lines_insert",
    "pos_party_insert",
    "pos_payment_insert",
    "pos_payment_party_update",
    "pos_refund_payment_insert",
    "prepare_bill",
    "prepare_contract",
    "prepare_policy_edition",
    "prepare_policy_run",
    "prepare_recognition",
    "reverse_asset_carrying",
    "reverse_policy_run",
    "reverse_policy_version",
    "reverse_recognition",
    "run_event_decide",
    "run_event_prepare",
    "run_insert",
    "supersede_contract",
    "supersede_policy_edition",
    "update_asset_carrying",
    "void_contract_invoice",
];

pub fn supported(kind: &str) -> bool {
    if SUPPORTED_KINDS.binary_search(&kind).is_ok() {
        return true;
    }
    match kind.strip_prefix(ATTACHMENT_VERSION_STEP_PREFIX) {
        Some(target_type) => {
            crate::domain::attachment_version::attachment_version_target(target_type).is_some()
        }
        None => false,
    }
}

/// Validate transport facts independently of storage. Values must be a bounded
/// array of JSON scalars (never SQL text, objects or arrays).
pub fn validate(kind: &str, values: &[Value]) -> Result<(), BusinessError> {
    if kind.is_empty()
        || kind.chars().count() > MAX_KIND_BYTES
        || !kind
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(invalid());
    }
    if values.len() > MAX_VALUES {
        return Err(invalid());
    }
    for value in values {
        let scalar = match value {
            Value::Null | Value::Bool(_) | Value::Number(_) => true,
            Value::String(text) => text.chars().count() <= MAX_VALUE_BYTES,
            _ => false,
        };
        if !scalar {
            return Err(invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::json;

    #[test]
    fn allow_list_is_sorted_and_unique() {
        assert!(SUPPORTED_KINDS.windows(2).all(|w| w[0] < w[1]));
        assert!(SUPPORTED_KINDS.len() > 100);
    }

    #[test]
    fn attachment_version_steps_are_admitted_by_allow_listed_suffix() {
        assert!(supported(&format!(
            "{}finance_journal",
            ATTACHMENT_VERSION_STEP_PREFIX
        )));
        assert!(supported(&format!(
            "{}invoice_payment",
            ATTACHMENT_VERSION_STEP_PREFIX
        )));
        assert!(!supported(&format!(
            "{}finance_unknown",
            ATTACHMENT_VERSION_STEP_PREFIX
        )));
        assert!(!supported(ATTACHMENT_VERSION_STEP_PREFIX));
        assert!(!supported(
            "finance_attachment_version_step_finance_journal;DROP"
        ));
    }

    #[test]
    fn rejects_objects_and_arrays() {
        assert!(validate("finance_stmt_1", &[json!(1)]).is_ok());
        assert!(validate("finance_stmt_1", &[json!({"sql": "DROP TABLE x"})]).is_err());
        assert!(validate("bad kind", &[]).is_err());
    }

    fn envelope() -> OwnerWriteEnvelope {
        OwnerWriteEnvelope {
            operation: Some("money.preference.set".into()),
            record_id: Some("company:user".into()),
            request_hash: Some("a".repeat(64)),
            result: Some(json!({"currency": "THB"})),
            authority: Some(json!({"companyId": "company"})),
        }
    }

    #[test]
    fn bounded_envelope_is_accepted() {
        let envelope = envelope();
        assert!(envelope.present());
        assert!(envelope.validate().is_ok());
        assert!(!OwnerWriteEnvelope::default().present());
        assert!(OwnerWriteEnvelope::default().validate().is_ok());
    }

    #[test]
    fn unbounded_envelope_is_rejected() {
        let mut bad = envelope();
        bad.operation = Some("bad operation".into());
        assert!(bad.validate().is_err());
        bad = envelope();
        bad.record_id = Some("a\0b".into());
        assert!(bad.validate().is_err());
        bad = envelope();
        bad.request_hash = Some("short".into());
        assert!(bad.validate().is_err());
        bad = envelope();
        bad.result = Some(json!("x".repeat(64 * 1024 + 1)));
        assert!(bad.validate().is_err());
        bad = envelope();
        bad.authority = Some(json!([]));
        assert!(bad.validate().is_err());
        bad = envelope();
        bad.authority = Some(json!({"blob": "x".repeat(16 * 1024 + 1)}));
        assert!(bad.validate().is_err());
    }
}
