use crate::domain::supplier_payment_read::{
    AccountRow, BankRow, BatchRow, BatchWorkItem, InstructionRow, InvoiceOptionRow, PeriodRow,
    SupplierPaymentActor, batch_work_items, invalid,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde::Serialize;
use std::{future::Future, pin::Pin};

pub type PaymentReadFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait SupplierPaymentReadRepository: Send {
    type Error: From<BusinessError> + Send;

    fn batch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PaymentReadFuture<'a, Option<BatchRow>, Self::Error>;

    fn item<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PaymentReadFuture<'a, Option<InstructionRow>, Self::Error>;

    fn list<'a>(
        &'a mut self,
        company: &'a CompanyId,
        source_only: bool,
        for_work: bool,
    ) -> PaymentReadFuture<'a, Vec<BatchRow>, Self::Error>;

    fn items<'a>(
        &'a mut self,
        company: &'a CompanyId,
        batch_id: &'a str,
    ) -> PaymentReadFuture<'a, Vec<InstructionRow>, Self::Error>;

    fn invoices<'a>(
        &'a mut self,
        company: &'a CompanyId,
        source_only: bool,
        invoice_id: Option<&'a str>,
    ) -> PaymentReadFuture<'a, Vec<InvoiceOptionRow>, Self::Error>;

    fn accounts<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PaymentReadFuture<'a, Vec<AccountRow>, Self::Error>;

    fn periods<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PaymentReadFuture<'a, Vec<PeriodRow>, Self::Error>;

    fn bank<'a>(
        &'a mut self,
        company: &'a CompanyId,
        bank_account: &'a str,
        source_only: bool,
        currency: &'a str,
        planned_date: &'a str,
        batch_id: &'a str,
    ) -> PaymentReadFuture<'a, Vec<BankRow>, Self::Error>;
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchWorkspace {
    pub batch: Option<BatchRow>,
    pub items: Vec<InstructionRow>,
    pub invoices: Vec<InvoiceOptionRow>,
    pub accounts: Vec<AccountRow>,
    pub periods: Vec<PeriodRow>,
    pub bank: Vec<BankRow>,
    pub user_id: String,
    pub can_create: bool,
    pub can_approve: bool,
    pub can_pay: bool,
}

fn company_guard<R: SupplierPaymentReadRepository>(
    actor: &SupplierPaymentActor,
    now: TimestampMillis,
) -> Result<(), R::Error> {
    actor.require_read(now).map_err(R::Error::from)?;
    actor.require_company_treasury().map_err(R::Error::from)
}

pub async fn get_batch<R: SupplierPaymentReadRepository>(
    actor: &SupplierPaymentActor,
    repository: &mut R,
    id: &str,
    now: TimestampMillis,
) -> Result<BatchRow, R::Error> {
    company_guard::<R>(actor, now)?;
    let row = repository
        .batch(&actor.company_id, id)
        .await?
        .ok_or_else(|| {
            R::Error::from(BusinessError::new(
                FailureKind::NotFound,
                "BATCH_NOT_FOUND",
                "Supplier batch not found.",
            ))
        })?;
    row.validate_source(&actor.company_id)
        .map_err(R::Error::from)?;
    Ok(row)
}

pub async fn get_instruction<R: SupplierPaymentReadRepository>(
    actor: &SupplierPaymentActor,
    repository: &mut R,
    id: &str,
    now: TimestampMillis,
) -> Result<InstructionRow, R::Error> {
    company_guard::<R>(actor, now)?;
    let row = repository
        .item(&actor.company_id, id)
        .await?
        .ok_or_else(|| {
            R::Error::from(BusinessError::new(
                FailureKind::NotFound,
                "INSTRUCTION_NOT_FOUND",
                "Supplier payment instruction not found.",
            ))
        })?;
    row.validate_source().map_err(R::Error::from)?;
    Ok(row)
}

pub async fn list_batches<R: SupplierPaymentReadRepository>(
    actor: &SupplierPaymentActor,
    repository: &mut R,
    source_only: bool,
    for_work: bool,
    now: TimestampMillis,
) -> Result<Vec<BatchRow>, R::Error> {
    company_guard::<R>(actor, now)?;
    let rows = repository
        .list(&actor.company_id, source_only, for_work)
        .await?;
    for row in &rows {
        row.validate_source(&actor.company_id)
            .map_err(R::Error::from)?;
    }
    Ok(rows)
}

pub async fn batch_workspace<R: SupplierPaymentReadRepository>(
    actor: &SupplierPaymentActor,
    repository: &mut R,
    id: Option<&str>,
    invoice_id: Option<&str>,
    source_only: bool,
    now: TimestampMillis,
) -> Result<BatchWorkspace, R::Error> {
    company_guard::<R>(actor, now)?;
    let batch = match id {
        Some(id) => {
            let row = repository
                .batch(&actor.company_id, id)
                .await?
                .ok_or_else(|| {
                    R::Error::from(BusinessError::new(
                        FailureKind::NotFound,
                        "BATCH_NOT_FOUND",
                        "Supplier batch not found.",
                    ))
                })?;
            row.validate_source(&actor.company_id)
                .map_err(R::Error::from)?;
            Some(row)
        }
        None => None,
    };
    let items = match id {
        Some(id) => {
            let rows = repository.items(&actor.company_id, id).await?;
            for row in &rows {
                row.validate_source().map_err(R::Error::from)?;
                if row.batch_id != id {
                    return Err(R::Error::from(invalid()));
                }
            }
            rows
        }
        None => Vec::new(),
    };
    let invoices = match id {
        Some(_) => Vec::new(),
        None => {
            let rows = repository
                .invoices(&actor.company_id, source_only, invoice_id)
                .await?;
            for row in &rows {
                row.validate_source(&actor.company_id)
                    .map_err(R::Error::from)?;
            }
            rows
        }
    };
    let accounts = repository.accounts(&actor.company_id).await?;
    let periods = repository.periods(&actor.company_id).await?;
    let bank = match &batch {
        Some(row) if actor.can_pay() => {
            let rows = repository
                .bank(
                    &actor.company_id,
                    &row.bank_account_id,
                    source_only,
                    &row.currency,
                    &row.planned_date,
                    &row.id,
                )
                .await?;
            for bank_row in &rows {
                bank_row
                    .validate_source(&actor.company_id)
                    .map_err(R::Error::from)?;
            }
            rows
        }
        _ => Vec::new(),
    };
    Ok(BatchWorkspace {
        batch,
        items,
        invoices,
        accounts,
        periods,
        bank,
        user_id: actor.user_id.clone(),
        can_create: actor.can_write(),
        can_approve: actor.can_approve(),
        can_pay: actor.can_pay(),
    })
}

pub async fn batch_work<R: SupplierPaymentReadRepository>(
    actor: &SupplierPaymentActor,
    repository: &mut R,
    source_only: bool,
    now: TimestampMillis,
) -> Result<Vec<BatchWorkItem>, R::Error> {
    if !actor.can_read() || actor.branch_id.is_some() || actor.department_id.is_some() {
        return Ok(Vec::new());
    }
    let rows = list_batches(actor, repository, source_only, true, now).await?;
    Ok(batch_work_items(&rows, actor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::supplier_payment_read::{BatchRow, InstructionRow};
    use erpx_platform_shared_server::public::RecordId;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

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
            status: "exported".into(),
            created_by: "preparer".into(),
            approved_by: Some("approver".into()),
            approval_reason: Some("approved".into()),
            exported_by: Some("exporter".into()),
            export_command_id: Some("cmd-1".into()),
            export_hash: Some("0".repeat(64)),
            version: 3,
            created_at: 10,
            updated_at: 20,
            pending_count: Some(1),
            failed_count: Some(0),
            unknown_count: Some(0),
        }
    }

    fn instruction(batch_id: &str) -> InstructionRow {
        InstructionRow {
            id: "instruction-1".into(),
            batch_id: batch_id.into(),
            invoice_id: "invoice-1".into(),
            invoice_version: 2,
            amount_minor: 10000,
            beneficiary_name: "Seeded supplier".into(),
            beneficiary_account: "SEEDED-ACCOUNT-001".into(),
            status: "exported".into(),
            evidence: None,
            resolved_by: None,
            bank_reference: None,
            payment_id: None,
            bank_transaction_id: None,
            version: 2,
            created_at: 10,
            updated_at: 20,
            invoice_number: "INV-1".into(),
            currency: "THB".into(),
        }
    }

    #[derive(Default)]
    struct Repo {
        batch: Option<BatchRow>,
        item: Option<InstructionRow>,
        rows: Vec<BatchRow>,
        item_rows: Vec<InstructionRow>,
        bank_rows: Vec<BankRow>,
        calls: Vec<&'static str>,
        last_company: Option<String>,
    }

    impl Repo {
        fn seeded() -> Self {
            Self {
                batch: Some(batch()),
                item: Some(instruction("batch-1")),
                rows: vec![batch()],
                item_rows: vec![instruction("batch-1")],
                bank_rows: vec![BankRow {
                    id: "bank-1".into(),
                    company_id: "company".into(),
                    transaction_date: "2026-09-04".into(),
                    description: Some("supplier payment".into()),
                    amount_minor: -10000,
                    currency: "THB".into(),
                    match_status: "unmatched".into(),
                    bank_account: "cash".into(),
                }],
                calls: Vec::new(),
                last_company: None,
            }
        }
    }

    impl SupplierPaymentReadRepository for Repo {
        type Error = BusinessError;

        fn batch<'a>(
            &'a mut self,
            company: &'a CompanyId,
            _: &'a str,
        ) -> PaymentReadFuture<'a, Option<BatchRow>, Self::Error> {
            self.calls.push("batch");
            self.last_company = Some(company.as_str().to_owned());
            Box::pin(async move { Ok(self.batch.clone()) })
        }

        fn item<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: &'a str,
        ) -> PaymentReadFuture<'a, Option<InstructionRow>, Self::Error> {
            self.calls.push("item");
            Box::pin(async move { Ok(self.item.clone()) })
        }

        fn list<'a>(
            &'a mut self,
            company: &'a CompanyId,
            _: bool,
            _: bool,
        ) -> PaymentReadFuture<'a, Vec<BatchRow>, Self::Error> {
            self.calls.push("list");
            self.last_company = Some(company.as_str().to_owned());
            Box::pin(async move { Ok(self.rows.clone()) })
        }

        fn items<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: &'a str,
        ) -> PaymentReadFuture<'a, Vec<InstructionRow>, Self::Error> {
            self.calls.push("items");
            Box::pin(async move { Ok(self.item_rows.clone()) })
        }

        fn invoices<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: bool,
            _: Option<&'a str>,
        ) -> PaymentReadFuture<'a, Vec<InvoiceOptionRow>, Self::Error> {
            self.calls.push("invoices");
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn accounts<'a>(
            &'a mut self,
            _: &'a CompanyId,
        ) -> PaymentReadFuture<'a, Vec<AccountRow>, Self::Error> {
            self.calls.push("accounts");
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn periods<'a>(
            &'a mut self,
            _: &'a CompanyId,
        ) -> PaymentReadFuture<'a, Vec<PeriodRow>, Self::Error> {
            self.calls.push("periods");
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
            self.calls.push("bank");
            Box::pin(async move { Ok(self.bank_rows.clone()) })
        }
    }

    #[tokio::test]
    async fn guards_precede_every_repository_read() {
        let mut repo = Repo::seeded();
        let error = get_batch(&actor(&[]), &mut repo, "batch-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert!(repo.calls.is_empty());

        let mut scoped = actor(&["finance.read", "finance.pay"]);
        scoped.branch_id = RecordId::new("branch").ok();
        let error = get_batch(&scoped, &mut repo, "batch-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_TREASURY_REQUIRED");
        assert!(repo.calls.is_empty());

        let mut expired = actor(&["finance.read"]);
        expired.expires_at = NOW.get();
        let error = list_batches(&expired, &mut repo, false, false, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert!(repo.calls.is_empty());
    }

    #[tokio::test]
    async fn missing_batch_is_404_and_foreign_batch_fails_closed() {
        let mut repo = Repo::default();
        repo.batch = None;
        let error = get_batch(&actor(&["finance.read"]), &mut repo, "nope", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "BATCH_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);

        let mut repo = Repo::seeded();
        repo.batch.as_mut().unwrap().company_id = "foreign".into();
        let error = get_batch(&actor(&["finance.read"]), &mut repo, "batch-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "SUPPLIER_PAYMENT_INVALID");
    }

    #[tokio::test]
    async fn workspace_loads_items_and_gates_bank_on_finance_pay() {
        let mut repo = Repo::seeded();
        let view = batch_workspace(
            &actor(&["finance.read"]),
            &mut repo,
            Some("batch-1"),
            None,
            false,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(view.batch.unwrap().id, "batch-1");
        assert_eq!(view.items.len(), 1);
        assert!(view.invoices.is_empty());
        assert!(view.bank.is_empty());
        assert!(!repo.calls.contains(&"bank"));
        assert_eq!(repo.last_company.as_deref(), Some("company"));
        assert_eq!(view.user_id, "payer");
        assert!(!view.can_create && !view.can_pay);

        let mut repo = Repo::seeded();
        let view = batch_workspace(
            &actor(&["finance.read", "finance.pay", "finance.write"]),
            &mut repo,
            Some("batch-1"),
            None,
            false,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(view.bank.len(), 1);
        assert!(repo.calls.contains(&"bank"));
        assert!(view.can_create && view.can_pay);
    }

    #[tokio::test]
    async fn workspace_without_id_loads_the_invoice_picker() {
        let mut repo = Repo::seeded();
        let view = batch_workspace(
            &actor(&["finance.read"]),
            &mut repo,
            None,
            Some("invoice-1"),
            true,
            NOW,
        )
        .await
        .unwrap();
        assert!(view.batch.is_none());
        assert!(view.items.is_empty());
        assert!(repo.calls.contains(&"invoices"));
        assert!(!repo.calls.contains(&"items"));
    }

    #[tokio::test]
    async fn foreign_instruction_rows_fail_the_workspace_closed() {
        let mut repo = Repo::seeded();
        repo.item_rows = vec![instruction("other-batch")];
        let error = batch_workspace(
            &actor(&["finance.read"]),
            &mut repo,
            Some("batch-1"),
            None,
            false,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "SUPPLIER_PAYMENT_INVALID");
    }

    #[tokio::test]
    async fn work_queue_is_empty_without_read_or_company_scope() {
        let mut repo = Repo::seeded();
        assert!(
            batch_work(&actor(&[]), &mut repo, false, NOW)
                .await
                .unwrap()
                .is_empty()
        );
        let mut scoped = actor(&["finance.read"]);
        scoped.department_id = RecordId::new("department").ok();
        assert!(
            batch_work(&scoped, &mut repo, false, NOW)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(repo.calls.is_empty());

        let items = batch_work(
            &actor(&["finance.read", "finance.pay"]),
            &mut repo,
            false,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].item_type, "supplier_batch");
        assert!(items[0].can_act);
    }

    #[tokio::test]
    async fn instruction_read_validates_before_returning() {
        let mut repo = Repo::seeded();
        let row = get_instruction(&actor(&["finance.read"]), &mut repo, "instruction-1", NOW)
            .await
            .unwrap();
        assert_eq!(row.invoice_number, "INV-1");
        repo.item.as_mut().unwrap().amount_minor = 0;
        let error = get_instruction(&actor(&["finance.read"]), &mut repo, "instruction-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "SUPPLIER_PAYMENT_INVALID");
    }
}
