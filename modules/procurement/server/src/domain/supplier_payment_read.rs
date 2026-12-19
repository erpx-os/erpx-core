use super::valid_date;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use serde::Serialize;
use std::collections::HashSet;

pub const MAX_SAFE: i64 = 9_007_199_254_740_991;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLIER_PAYMENT_INVALID",
        "The current supplier payment source is invalid.",
    )
}

fn bad_input() -> BusinessError {
    BusinessError::invalid(
        "SUPPLIER_PAYMENT_INVALID",
        "Use a valid supplier payment request.",
    )
}

#[derive(Clone, Debug)]
pub struct SupplierPaymentActor {
    pub user_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub permissions: Vec<String>,
    pub same_person_ids: Vec<String>,
    pub expires_at: i64,
}

impl SupplierPaymentActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn can_read(&self) -> bool {
        self.has("finance.read")
    }

    pub fn can_write(&self) -> bool {
        self.has("finance.write")
    }

    pub fn can_approve(&self) -> bool {
        self.has("finance.approve")
    }

    pub fn can_pay(&self) -> bool {
        self.has("finance.pay")
    }

    pub fn same_person(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| {
            id == self.user_id || self.same_person_ids.iter().any(|value| value == id)
        })
    }

    pub fn require_read(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.can_read() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant Finance read access.",
            ));
        }
        if now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }

    pub fn require_company_treasury(&self) -> Result<(), BusinessError> {
        if self.branch_id.is_some() || self.department_id.is_some() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "COMPANY_TREASURY_REQUIRED",
                "Use a Company finance assignment for supplier bank batches.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct BatchRow {
    pub id: String,
    pub company_id: String,
    pub currency: String,
    pub bank_account_id: String,
    pub planned_date: String,
    pub status: String,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub approval_reason: Option<String>,
    pub exported_by: Option<String>,
    pub export_command_id: Option<String>,
    pub export_hash: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown_count: Option<i64>,
}

impl BatchRow {
    pub fn validate_source(&self, company: &CompanyId) -> Result<(), BusinessError> {
        let counts_ok = [self.pending_count, self.failed_count, self.unknown_count]
            .iter()
            .all(|count| count.is_none_or(|value| (0..=MAX_SAFE).contains(&value)));
        if self.company_id != company.as_str()
            || !matches!(
                self.status.as_str(),
                "draft" | "approved" | "exported" | "cancelled"
            )
            || !(1..=MAX_SAFE).contains(&self.version)
            || !valid_date(&self.planned_date)
            || !counts_ok
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn pending_count(&self) -> i64 {
        self.pending_count.unwrap_or(0)
    }

    pub fn failed_count(&self) -> i64 {
        self.failed_count.unwrap_or(0)
    }

    pub fn unknown_count(&self) -> i64 {
        self.unknown_count.unwrap_or(0)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct InstructionRow {
    pub id: String,
    pub batch_id: String,
    pub invoice_id: String,
    pub invoice_version: i64,
    pub amount_minor: i64,
    pub beneficiary_name: String,
    pub beneficiary_account: String,
    pub status: String,
    pub evidence: Option<String>,
    pub resolved_by: Option<String>,
    pub bank_reference: Option<String>,
    pub payment_id: Option<String>,
    pub bank_transaction_id: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub invoice_number: String,
    pub currency: String,
}

impl InstructionRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if !matches!(
            self.status.as_str(),
            "reserved" | "exported" | "unknown" | "failed" | "confirmed" | "cancelled"
        ) || self.amount_minor <= 0
            || !(1..=MAX_SAFE).contains(&self.version)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct InvoiceOptionRow {
    pub id: String,
    pub company_id: String,
    pub party_id: String,
    pub party_name: String,
    pub kind: String,
    pub invoice_number: String,
    pub invoice_date: String,
    pub due_date: String,
    pub currency: String,
    pub outstanding_minor: i64,
    pub available_minor: i64,
    pub source_type: String,
    pub status: String,
    pub version: i64,
}

impl InvoiceOptionRow {
    pub fn validate_source(&self, company: &CompanyId) -> Result<(), BusinessError> {
        if self.company_id != company.as_str()
            || self.kind != "payable"
            || !matches!(self.status.as_str(), "posted" | "partially_paid")
            || self.available_minor < 0
            || !(1..=MAX_SAFE).contains(&self.version)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AccountRow {
    pub id: String,
    pub code: String,
    pub name: String,
    pub currency: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PeriodRow {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct BankRow {
    pub id: String,
    pub company_id: String,
    pub transaction_date: String,
    pub description: Option<String>,
    pub amount_minor: i64,
    pub currency: String,
    pub match_status: String,
    pub bank_account: String,
}

impl BankRow {
    pub fn validate_source(&self, company: &CompanyId) -> Result<(), BusinessError> {
        if self.company_id != company.as_str()
            || !matches!(self.match_status.as_str(), "unmatched" | "proposed")
            || !valid_date(&self.transaction_date)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchWorkItem {
    pub id: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub action_kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub responsible_queue: String,
    pub next_action: String,
    pub relationships: Vec<String>,
}

pub fn batch_work_item(row: &BatchRow, actor: &SupplierPaymentActor) -> BatchWorkItem {
    let needs_retry = row.failed_count() > 0;
    let completed = row.status == "cancelled"
        || (row.status == "exported" && row.pending_count() == 0 && !needs_retry);
    let can_act = !completed
        && ((needs_retry && actor.can_write())
            || if row.status == "draft" {
                actor.can_approve() && !actor.same_person(Some(&row.created_by))
            } else {
                (actor.can_pay()
                    && !actor.same_person(Some(&row.created_by))
                    && !actor.same_person(row.approved_by.as_deref()))
                    || (row.status == "exported"
                        && actor.can_approve()
                        && !actor.same_person(row.exported_by.as_deref()))
            });
    let mut detail = format!(
        "{} · {} · {} pending · {} failed with an unpaid source",
        row.planned_date,
        row.currency,
        row.pending_count(),
        row.failed_count()
    );
    if row.unknown_count() > 0 {
        detail.push_str(" · Bank result uncertain");
    }
    BatchWorkItem {
        id: row.id.clone(),
        item_type: "supplier_batch".to_owned(),
        action_kind: if row.status == "draft" && !needs_retry && can_act {
            "approval".to_owned()
        } else {
            "work".to_owned()
        },
        title: "Supplier payment batch".to_owned(),
        detail,
        href: format!("/finance/supplier-batches/{}", row.id),
        status: if completed {
            "completed".to_owned()
        } else {
            row.status.clone()
        },
        updated_at: row.updated_at,
        queue: if completed {
            "completed".to_owned()
        } else if can_act {
            "todo".to_owned()
        } else {
            "waiting".to_owned()
        }
        .to_owned(),
        can_act,
        responsible_queue: if needs_retry {
            "Company Finance preparer".to_owned()
        } else if row.status == "draft" {
            "Independent Finance approver".to_owned()
        } else {
            "Company Treasury / Finance review".to_owned()
        },
        next_action: if needs_retry {
            "Review failed instructions and prepare payment for the remaining source balance"
                .to_owned()
        } else if row.status == "draft" {
            "Review invoices, amounts and beneficiary details".to_owned()
        } else {
            "Review export and each bank result".to_owned()
        },
        relationships: vec![if can_act { "approval" } else { "team" }.to_owned()],
    }
}

pub fn batch_work_items(rows: &[BatchRow], actor: &SupplierPaymentActor) -> Vec<BatchWorkItem> {
    rows.iter().map(|row| batch_work_item(row, actor)).collect()
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn trimmed_len_ok(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if (min..=max).contains(&utf16_len(trimmed)) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn version_ok(value: i64) -> bool {
    (1..=MAX_SAFE).contains(&value)
}

pub fn decimal_to_minor(value: &str) -> Result<i64, BusinessError> {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (value, ""),
    };
    if fraction.is_empty() && value.ends_with('.') {
        return Err(bad_input());
    }
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.chars().count() > 2
    {
        return Err(bad_input());
    }
    let whole_minor: i64 = whole.parse().map_err(|_| bad_input())?;
    let fraction_minor: i64 = match fraction.chars().count() {
        0 => 0,
        1 => fraction.parse::<i64>().map_err(|_| bad_input())? * 10,
        _ => fraction.parse().map_err(|_| bad_input())?,
    };
    whole_minor
        .checked_mul(100)
        .and_then(|minor| minor.checked_add(fraction_minor))
        .ok_or_else(bad_input)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchItemInput {
    pub invoice_id: String,
    pub expected_version: i64,
    pub amount_minor: i64,
    pub beneficiary_name: String,
    pub beneficiary_account: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchInput {
    pub bank_account_id: String,
    pub planned_date: String,
    pub items: Vec<BatchItemInput>,
}

pub fn prepare_batch_input(
    bank_account_id: &str,
    planned_date: &str,
    items: &[BatchItemDraft],
) -> Result<BatchInput, BusinessError> {
    if bank_account_id.is_empty()
        || !valid_date(planned_date)
        || items.is_empty()
        || items.len() > 50
    {
        return Err(bad_input());
    }
    let mut seen = HashSet::new();
    let mut prepared = Vec::with_capacity(items.len());
    for item in items {
        if item.invoice_id.is_empty() || !version_ok(item.expected_version) {
            return Err(bad_input());
        }
        if !seen.insert(item.invoice_id.clone()) {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "DUPLICATE_INVOICE",
                "Select each invoice once.",
            ));
        }
        let amount_minor = decimal_to_minor(&item.amount)?;
        if amount_minor <= 0 {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "INVALID_AMOUNT",
                "Use a positive payment amount.",
            ));
        }
        let beneficiary_name =
            trimmed_len_ok(&item.beneficiary_name, 2, 160).ok_or_else(bad_input)?;
        let beneficiary_account =
            trimmed_len_ok(&item.beneficiary_account, 3, 160).ok_or_else(bad_input)?;
        prepared.push(BatchItemInput {
            invoice_id: item.invoice_id.clone(),
            expected_version: item.expected_version,
            amount_minor,
            beneficiary_name,
            beneficiary_account,
        });
    }
    Ok(BatchInput {
        bank_account_id: bank_account_id.to_owned(),
        planned_date: planned_date.to_owned(),
        items: prepared,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchItemDraft {
    pub invoice_id: String,
    pub expected_version: i64,
    pub amount: String,
    pub beneficiary_name: String,
    pub beneficiary_account: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

pub fn prepare_decision_input(
    expected_version: i64,
    reason: &str,
) -> Result<DecisionInput, BusinessError> {
    if !version_ok(expected_version) {
        return Err(bad_input());
    }
    Ok(DecisionInput {
        expected_version,
        reason: trimmed_len_ok(reason, 3, 1000).ok_or_else(bad_input)?,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportInput {
    pub expected_version: i64,
}

pub fn prepare_export_input(expected_version: i64) -> Result<ExportInput, BusinessError> {
    if !version_ok(expected_version) {
        return Err(bad_input());
    }
    Ok(ExportInput { expected_version })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResultOutcome {
    Unknown,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResultInput {
    pub expected_version: i64,
    pub outcome: ResultOutcome,
    pub evidence: String,
}

pub fn prepare_result_input(
    expected_version: i64,
    outcome: &str,
    evidence: &str,
) -> Result<ResultInput, BusinessError> {
    let outcome = match outcome {
        "unknown" => ResultOutcome::Unknown,
        "failed" => ResultOutcome::Failed,
        _ => return Err(bad_input()),
    };
    if !version_ok(expected_version) {
        return Err(bad_input());
    }
    Ok(ResultInput {
        expected_version,
        outcome,
        evidence: trimmed_len_ok(evidence, 3, 1000).ok_or_else(bad_input)?,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmInput {
    pub expected_version: i64,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub period_id: String,
    pub bank_reference: String,
    pub evidence: String,
    pub attachment_set_ids: Vec<String>,
}

pub fn prepare_confirm_input(
    expected_version: i64,
    bank_transaction_id: &str,
    bank_version: i64,
    period_id: &str,
    bank_reference: &str,
    evidence: &str,
    attachment_set_ids: &[String],
) -> Result<ConfirmInput, BusinessError> {
    if !version_ok(expected_version)
        || !version_ok(bank_version)
        || bank_transaction_id.is_empty()
        || period_id.is_empty()
        || attachment_set_ids.len() > 20
        || attachment_set_ids.iter().any(|value| value.is_empty())
    {
        return Err(bad_input());
    }
    Ok(ConfirmInput {
        expected_version,
        bank_transaction_id: bank_transaction_id.to_owned(),
        bank_version,
        period_id: period_id.to_owned(),
        bank_reference: trimmed_len_ok(bank_reference, 2, 160).ok_or_else(bad_input)?,
        evidence: trimmed_len_ok(evidence, 3, 1000).ok_or_else(bad_input)?,
        attachment_set_ids: attachment_set_ids.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str]) -> SupplierPaymentActor {
        SupplierPaymentActor {
            user_id: "payer".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            same_person_ids: Vec::new(),
            expires_at: 1_800_000_060_000,
        }
    }

    fn now() -> TimestampMillis {
        TimestampMillis::new(1_800_000_000_000)
    }

    fn batch(status: &str) -> BatchRow {
        BatchRow {
            id: "batch-1".into(),
            company_id: "company".into(),
            currency: "THB".into(),
            bank_account_id: "cash".into(),
            planned_date: "2026-09-03".into(),
            status: status.into(),
            created_by: "preparer".into(),
            approved_by: Some("approver".into()),
            approval_reason: Some("approved".into()),
            exported_by: Some("exporter".into()),
            export_command_id: None,
            export_hash: None,
            version: 3,
            created_at: 10,
            updated_at: 20,
            pending_count: Some(1),
            failed_count: Some(0),
            unknown_count: Some(0),
        }
    }

    #[test]
    fn treasury_guard_requires_a_company_assignment() {
        let mut scoped = actor(&["finance.read"]);
        scoped.branch_id = RecordId::new("branch").ok();
        assert_eq!(
            scoped.require_company_treasury().unwrap_err().code,
            "COMPANY_TREASURY_REQUIRED"
        );
        assert_eq!(
            scoped.require_company_treasury().unwrap_err().kind,
            FailureKind::Forbidden
        );
        assert!(actor(&["finance.read"]).require_company_treasury().is_ok());
    }

    #[test]
    fn read_guard_checks_permission_before_expiry() {
        assert_eq!(
            actor(&[]).require_read(now()).unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
        let mut expired = actor(&["finance.read"]);
        expired.expires_at = now().get();
        assert_eq!(
            expired.require_read(now()).unwrap_err().code,
            "WORK_CONTEXT_CHANGED"
        );
    }

    #[test]
    fn batch_source_validation_fails_closed() {
        let company = CompanyId::new("company").unwrap();
        assert!(batch("draft").validate_source(&company).is_ok());
        let mut foreign = batch("draft");
        foreign.company_id = "foreign".into();
        assert_eq!(foreign.validate_source(&company), Err(invalid()));
        let mut weird = batch("settled");
        assert_eq!(weird.validate_source(&company), Err(invalid()));
        weird.status = "draft".into();
        weird.version = 0;
        assert_eq!(weird.validate_source(&company), Err(invalid()));
        weird.version = 1;
        weird.planned_date = "2026-02-30".into();
        assert_eq!(weird.validate_source(&company), Err(invalid()));
    }

    #[test]
    fn same_person_covers_merged_identity_ids() {
        let mut merged = actor(&[]);
        merged.same_person_ids = vec!["preparer".into()];
        assert!(merged.same_person(Some("preparer")));
        assert!(merged.same_person(Some("payer")));
        assert!(!merged.same_person(None));
        assert!(!merged.same_person(Some("approver")));
    }

    #[test]
    fn draft_work_item_needs_an_independent_approver() {
        let approver = actor(&["finance.read", "finance.approve"]);
        let item = batch_work_item(&batch("draft"), &approver);
        assert!(item.can_act);
        assert_eq!(item.action_kind, "approval");
        assert_eq!(item.queue, "todo");
        assert_eq!(item.responsible_queue, "Independent Finance approver");
        assert_eq!(item.relationships, vec!["approval".to_owned()]);
        let maker = SupplierPaymentActor {
            user_id: "preparer".into(),
            ..actor(&["finance.read", "finance.approve"])
        };
        let blocked = batch_work_item(&batch("draft"), &maker);
        assert!(!blocked.can_act);
        assert_eq!(blocked.queue, "waiting");
        assert_eq!(blocked.action_kind, "work");
    }

    #[test]
    fn failed_work_item_routes_to_the_preparer() {
        let mut row = batch("approved");
        row.failed_count = Some(2);
        let item = batch_work_item(&row, &actor(&["finance.read", "finance.write"]));
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Company Finance preparer");
        assert_eq!(
            item.next_action,
            "Review failed instructions and prepare payment for the remaining source balance"
        );
        let approver_only = actor(&["finance.read", "finance.approve"]);
        assert!(!batch_work_item(&row, &approver_only).can_act);
    }

    #[test]
    fn exported_completion_and_uncertain_detail_match_the_retained_mapping() {
        let mut row = batch("exported");
        row.pending_count = Some(0);
        let done = batch_work_item(&row, &actor(&["finance.read", "finance.pay"]));
        assert_eq!(done.status, "completed");
        assert_eq!(done.queue, "completed");
        assert!(!done.can_act);
        let mut uncertain = batch("exported");
        uncertain.unknown_count = Some(1);
        let item = batch_work_item(&uncertain, &actor(&["finance.read", "finance.pay"]));
        assert_eq!(
            item.detail,
            "2026-09-03 · THB · 1 pending · 0 failed with an unpaid source · Bank result uncertain"
        );
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Company Treasury / Finance review");
    }

    #[test]
    fn decimal_amounts_become_minor_units() {
        assert_eq!(decimal_to_minor("10").unwrap(), 1000);
        assert_eq!(decimal_to_minor("10.5").unwrap(), 1050);
        assert_eq!(decimal_to_minor("10.55").unwrap(), 1055);
        assert_eq!(decimal_to_minor("0.01").unwrap(), 1);
        for value in ["", "10.", "10.555", "-1", "1,000.00", "abc"] {
            assert!(decimal_to_minor(value).is_err(), "{value}");
        }
    }

    fn draft(invoice_id: &str, amount: &str) -> BatchItemDraft {
        BatchItemDraft {
            invoice_id: invoice_id.into(),
            expected_version: 2,
            amount: amount.into(),
            beneficiary_name: "Seeded supplier".into(),
            beneficiary_account: "SEEDED-ACCOUNT-001".into(),
        }
    }

    #[test]
    fn batch_input_preparation_enforces_uniqueness_bounds_and_amount() {
        let ready = prepare_batch_input("cash", "2026-09-03", &[draft("inv-1", "100.00")]).unwrap();
        assert_eq!(ready.items[0].amount_minor, 10000);
        let duplicate = prepare_batch_input(
            "cash",
            "2026-09-03",
            &[draft("inv-1", "1"), draft("inv-1", "2")],
        )
        .unwrap_err();
        assert_eq!(duplicate.code, "DUPLICATE_INVOICE");
        let zero = prepare_batch_input("cash", "2026-09-03", &[draft("inv-1", "0")]).unwrap_err();
        assert_eq!(zero.code, "INVALID_AMOUNT");
        assert!(prepare_batch_input("cash", "2026-09-03", &[]).is_err());
        assert!(prepare_batch_input("", "2026-09-03", &[draft("inv-1", "1")]).is_err());
        assert!(prepare_batch_input("cash", "2026/09/03", &[draft("inv-1", "1")]).is_err());
        let mut short_name = draft("inv-1", "1");
        short_name.beneficiary_name = " A ".into();
        assert!(prepare_batch_input("cash", "2026-09-03", &[short_name]).is_err());
        let mut no_version = draft("inv-1", "1");
        no_version.expected_version = 0;
        assert!(prepare_batch_input("cash", "2026-09-03", &[no_version]).is_err());
    }

    #[test]
    fn decision_result_and_confirm_inputs_enforce_the_retained_bounds() {
        assert_eq!(
            prepare_decision_input(1, "  independent review done  ")
                .unwrap()
                .reason,
            "independent review done"
        );
        assert!(prepare_decision_input(0, "independent review").is_err());
        assert!(prepare_decision_input(1, "no").is_err());
        assert!(prepare_export_input(3).is_ok());
        assert!(prepare_export_input(0).is_err());
        assert_eq!(
            prepare_result_input(1, "unknown", "bank timed out")
                .unwrap()
                .outcome,
            ResultOutcome::Unknown
        );
        assert!(prepare_result_input(1, "pending", "bank timed out").is_err());
        let confirmed = prepare_confirm_input(
            2,
            "bank-tx",
            1,
            "period",
            "REF-1",
            "matched statement line",
            &["set-1".into()],
        )
        .unwrap();
        assert_eq!(confirmed.attachment_set_ids, vec!["set-1".to_owned()]);
        assert!(prepare_confirm_input(2, "", 1, "period", "REF-1", "matched", &[]).is_err());
        assert!(prepare_confirm_input(2, "bank-tx", 0, "period", "REF-1", "matched", &[]).is_err());
        let too_many = vec!["set".to_owned(); 21];
        assert!(
            prepare_confirm_input(2, "bank-tx", 1, "period", "REF-1", "matched", &too_many)
                .is_err()
        );
    }
}
