use erpx_platform_runtime_server::public::http_support::serde_json;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use erpx_procurement_server::public::supplier_payment_read::{
    AccountRow, BankRow, BatchItemDraft, BatchRow, BatchWorkspace, InstructionRow,
    InvoiceOptionRow, PaymentReadFuture, PeriodRow, SupplierPaymentActor,
    SupplierPaymentReadRepository, batch_workspace, get_batch, prepare_batch_input,
    prepare_decision_input,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor() -> SupplierPaymentActor {
    SupplierPaymentActor {
        user_id: "payer".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: None,
        department_id: None,
        permissions: vec!["finance.read".into(), "finance.pay".into()],
        same_person_ids: Vec::new(),
        expires_at: NOW.get() + 60_000,
    }
}

fn batch() -> BatchRow {
    BatchRow {
        id: "batch-1".into(),
        company_id: "company".into(),
        currency: "THB".into(),
        bank_account_id: "cash".into(),
        planned_date: "2026-09-03".into(),
        status: "draft".into(),
        created_by: "preparer".into(),
        approved_by: None,
        approval_reason: None,
        exported_by: None,
        export_command_id: None,
        export_hash: None,
        version: 1,
        created_at: 10,
        updated_at: 20,
        pending_count: None,
        failed_count: None,
        unknown_count: None,
    }
}

struct Repo {
    batch: Option<BatchRow>,
    bank_calls: usize,
}

impl SupplierPaymentReadRepository for Repo {
    type Error = BusinessError;

    fn batch<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PaymentReadFuture<'a, Option<BatchRow>, Self::Error> {
        Box::pin(async move { Ok(self.batch.clone()) })
    }

    fn item<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PaymentReadFuture<'a, Option<InstructionRow>, Self::Error> {
        Box::pin(async move { Ok(None) })
    }

    fn list<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: bool,
        _: bool,
    ) -> PaymentReadFuture<'a, Vec<BatchRow>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn items<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PaymentReadFuture<'a, Vec<InstructionRow>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn invoices<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: bool,
        _: Option<&'a str>,
    ) -> PaymentReadFuture<'a, Vec<InvoiceOptionRow>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn accounts<'a>(
        &'a mut self,
        _: &'a CompanyId,
    ) -> PaymentReadFuture<'a, Vec<AccountRow>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn periods<'a>(
        &'a mut self,
        _: &'a CompanyId,
    ) -> PaymentReadFuture<'a, Vec<PeriodRow>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn bank<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: bool,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> PaymentReadFuture<'a, Vec<BankRow>, Self::Error> {
        self.bank_calls += 1;
        Box::pin(async move { Ok(Vec::new()) })
    }
}

fn draft(invoice_id: &str) -> BatchItemDraft {
    BatchItemDraft {
        invoice_id: invoice_id.into(),
        expected_version: 1,
        amount: "25.50".into(),
        beneficiary_name: "Seeded supplier".into(),
        beneficiary_account: "SEEDED-ACCOUNT-001".into(),
    }
}

#[tokio::test]
async fn public_workspace_shape_keeps_the_retained_camel_case_keys() {
    let mut repo = Repo {
        batch: Some(batch()),
        bank_calls: 0,
    };
    let view: BatchWorkspace =
        batch_workspace(&actor(), &mut repo, Some("batch-1"), None, false, NOW)
            .await
            .unwrap();
    assert_eq!(repo.bank_calls, 1);
    let value = serde_json::to_value(&view).unwrap();
    assert_eq!(value["userId"], serde_json::json!("payer"));
    assert_eq!(value["canCreate"], serde_json::json!(false));
    assert_eq!(value["canApprove"], serde_json::json!(false));
    assert_eq!(value["canPay"], serde_json::json!(true));
    assert_eq!(
        value["batch"]["planned_date"],
        serde_json::json!("2026-09-03")
    );
    assert!(value["batch"].get("pending_count").is_none());
    assert!(value["items"].is_array());
    assert!(value["bank"].is_array());
}

#[tokio::test]
async fn public_get_batch_rejects_a_foreign_company_row() {
    let mut foreign = batch();
    foreign.company_id = "foreign".into();
    let mut repo = Repo {
        batch: Some(foreign),
        bank_calls: 0,
    };
    let error = get_batch(&actor(), &mut repo, "batch-1", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SUPPLIER_PAYMENT_INVALID");
}

#[test]
fn public_batch_preparation_rejects_more_than_fifty_items() {
    let items: Vec<BatchItemDraft> = (0..51)
        .map(|index| draft(&format!("invoice-{index}")))
        .collect();
    assert!(prepare_batch_input("cash", "2026-09-03", &items).is_err());
    let ready = prepare_batch_input("cash", "2026-09-03", &[draft("invoice-1")]).unwrap();
    assert_eq!(ready.items[0].amount_minor, 2550);
}

#[test]
fn public_decision_reason_uses_utf16_length_bounds() {
    assert!(prepare_decision_input(1, "\u{1f600}\u{1f600}").is_ok());
    assert!(prepare_decision_input(1, "\u{1f600}").is_err());
    assert!(prepare_decision_input(1, &"x".repeat(1001)).is_err());
}
