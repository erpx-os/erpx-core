use crate::application::supplier_payment_read::{PaymentReadFuture, SupplierPaymentReadRepository};
use crate::domain::supplier_payment_read::{
    AccountRow, BankRow, BatchRow, InstructionRow, InvoiceOptionRow, PeriodRow,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLIER_PAYMENT_UNAVAILABLE",
        "The supplier payment workspace is unavailable.",
    )
    .into()
}

const LIST_SQL: &str = concat!(
    "SELECT b.id,b.company_id,b.currency,b.bank_account_id,b.planned_date,b.status,b.created_by,b.approved_by,b.approval_reason,b.exported_by,b.export_command_id,b.export_hash,b.version,b.created_at,b.updated_at,",
    "(SELECT count(*) FROM finance_supplier_instructions i WHERE i.batch_id=b.id AND i.status IN ('reserved','exported','unknown')) pending_count,(SELECT count(*) FROM finance_supplier_instructions i JOIN finance_invoices f ON f.id=i.invoice_id WHERE i.batch_id=b.id AND i.status='failed' AND f.outstanding_minor>0) failed_count,(SELECT count(*) FROM finance_supplier_instructions i WHERE i.batch_id=b.id AND i.status='unknown') unknown_count",
    " FROM finance_supplier_batches b WHERE b.company_id=$1 AND ",
    "(NOT $2 OR (EXISTS(SELECT 1 FROM finance_supplier_instructions owned_item WHERE owned_item.batch_id=b.id) AND NOT EXISTS(SELECT 1 FROM finance_supplier_instructions owned_item WHERE owned_item.batch_id=b.id AND NOT EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_source WHERE owned_source.id=owned_item.invoice_id AND owned_source.company_id=b.company_id))))",
    " ORDER BY b.updated_at DESC"
);
const LIST_LIMIT_SQL: &str = concat!(
    "SELECT b.id,b.company_id,b.currency,b.bank_account_id,b.planned_date,b.status,b.created_by,b.approved_by,b.approval_reason,b.exported_by,b.export_command_id,b.export_hash,b.version,b.created_at,b.updated_at,",
    "(SELECT count(*) FROM finance_supplier_instructions i WHERE i.batch_id=b.id AND i.status IN ('reserved','exported','unknown')) pending_count,(SELECT count(*) FROM finance_supplier_instructions i JOIN finance_invoices f ON f.id=i.invoice_id WHERE i.batch_id=b.id AND i.status='failed' AND f.outstanding_minor>0) failed_count,(SELECT count(*) FROM finance_supplier_instructions i WHERE i.batch_id=b.id AND i.status='unknown') unknown_count",
    " FROM finance_supplier_batches b WHERE b.company_id=$1 AND ",
    "(NOT $2 OR (EXISTS(SELECT 1 FROM finance_supplier_instructions owned_item WHERE owned_item.batch_id=b.id) AND NOT EXISTS(SELECT 1 FROM finance_supplier_instructions owned_item WHERE owned_item.batch_id=b.id AND NOT EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owned_source WHERE owned_source.id=owned_item.invoice_id AND owned_source.company_id=b.company_id))))",
    " ORDER BY b.updated_at DESC LIMIT 200"
);
const INVOICES_SQL: &str = concat!(
    "SELECT i.id,i.company_id,i.party_id,p.name party_name,i.kind,i.invoice_number,i.invoice_date,i.due_date,i.currency,i.outstanding_minor,",
    "i.outstanding_minor-COALESCE((SELECT SUM(s.amount_minor) FROM finance_supplier_instructions s WHERE s.invoice_id=i.id AND s.status IN ('reserved','exported','unknown')),0) available_minor",
    ",i.source_type,i.status,i.version FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id WHERE i.company_id=$1 AND i.kind='payable' AND i.source_type IN ('standalone','commerce_fulfillment') AND i.status IN ('posted','partially_paid') AND ",
    "(NOT $2 OR EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owner_invoice WHERE owner_invoice.id=i.id AND owner_invoice.company_id=i.company_id))",
    " ORDER BY i.due_date,i.id LIMIT 200"
);
const INVOICES_ONE_SQL: &str = concat!(
    "SELECT i.id,i.company_id,i.party_id,p.name party_name,i.kind,i.invoice_number,i.invoice_date,i.due_date,i.currency,i.outstanding_minor,",
    "i.outstanding_minor-COALESCE((SELECT SUM(s.amount_minor) FROM finance_supplier_instructions s WHERE s.invoice_id=i.id AND s.status IN ('reserved','exported','unknown')),0) available_minor",
    ",i.source_type,i.status,i.version FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id WHERE i.company_id=$1 AND i.kind='payable' AND i.source_type IN ('standalone','commerce_fulfillment') AND i.status IN ('posted','partially_paid') AND ",
    "(NOT $2 OR EXISTS(SELECT 1 FROM (SELECT o.company_id,f.invoice_id id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id JOIN finance_invoices i ON i.id=f.invoice_id AND i.company_id=o.company_id AND i.kind='payable' WHERE o.kind='purchase') owner_invoice WHERE owner_invoice.id=i.id AND owner_invoice.company_id=i.company_id))",
    " AND i.id=$3 ORDER BY i.due_date,i.id LIMIT 200"
);

fn batch_row(row: &sqlx::postgres::PgRow, counted: bool) -> Result<BatchRow, Error> {
    Ok(BatchRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        currency: row.try_get("currency")?,
        bank_account_id: row.try_get("bank_account_id")?,
        planned_date: row.try_get("planned_date")?,
        status: row.try_get("status")?,
        created_by: row.try_get("created_by")?,
        approved_by: row.try_get("approved_by")?,
        approval_reason: row.try_get("approval_reason")?,
        exported_by: row.try_get("exported_by")?,
        export_command_id: row.try_get("export_command_id")?,
        export_hash: row.try_get("export_hash")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        pending_count: if counted {
            Some(row.try_get("pending_count")?)
        } else {
            None
        },
        failed_count: if counted {
            Some(row.try_get("failed_count")?)
        } else {
            None
        },
        unknown_count: if counted {
            Some(row.try_get("unknown_count")?)
        } else {
            None
        },
    })
}

fn instruction_row(row: &sqlx::postgres::PgRow) -> Result<InstructionRow, Error> {
    Ok(InstructionRow {
        id: row.try_get("id")?,
        batch_id: row.try_get("batch_id")?,
        invoice_id: row.try_get("invoice_id")?,
        invoice_version: row.try_get("invoice_version")?,
        amount_minor: row.try_get("amount_minor")?,
        beneficiary_name: row.try_get("beneficiary_name")?,
        beneficiary_account: row.try_get("beneficiary_account")?,
        status: row.try_get("status")?,
        evidence: row.try_get("evidence")?,
        resolved_by: row.try_get("resolved_by")?,
        bank_reference: row.try_get("bank_reference")?,
        payment_id: row.try_get("payment_id")?,
        bank_transaction_id: row.try_get("bank_transaction_id")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        invoice_number: row.try_get("invoice_number")?,
        currency: row.try_get("currency")?,
    })
}

pub struct PgSupplierPaymentRead<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgSupplierPaymentRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    fn guard(company: &CompanyId) -> Result<(), Error> {
        if company.as_str().is_empty() {
            return Err(unavailable());
        }
        Ok(())
    }

    pub async fn batch(
        &mut self,
        company: &CompanyId,
        id: &str,
    ) -> Result<Option<BatchRow>, Error> {
        Self::guard(company)?;
        let row = sqlx::query(
            "SELECT b.id,b.company_id,b.currency,b.bank_account_id,b.planned_date,b.status,b.created_by,b.approved_by,b.approval_reason,b.exported_by,b.export_command_id,b.export_hash,b.version,b.created_at,b.updated_at FROM finance_supplier_batches b WHERE b.id=$1 AND b.company_id=$2",
        )
        .bind(id)
        .bind(company.as_str())
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| batch_row(&row, false)).transpose()
    }

    pub async fn item(
        &mut self,
        company: &CompanyId,
        id: &str,
    ) -> Result<Option<InstructionRow>, Error> {
        Self::guard(company)?;
        let row = sqlx::query(concat!(
            "SELECT s.id,s.batch_id,s.invoice_id,s.invoice_version,s.amount_minor,s.beneficiary_name,s.beneficiary_account,s.status,s.evidence,s.resolved_by,s.bank_reference,s.payment_id,s.bank_transaction_id,s.version,s.created_at,s.updated_at,i.invoice_number,i.currency",
            " FROM finance_supplier_instructions s JOIN finance_supplier_batches b ON b.id=s.batch_id JOIN finance_invoices i ON i.id=s.invoice_id WHERE s.id=$1 AND b.company_id=$2"
        ))
        .bind(id)
        .bind(company.as_str())
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| instruction_row(&row)).transpose()
    }

    pub async fn list(
        &mut self,
        company: &CompanyId,
        source_only: bool,
        for_work: bool,
    ) -> Result<Vec<BatchRow>, Error> {
        Self::guard(company)?;
        let sql: &'static str = if for_work { LIST_SQL } else { LIST_LIMIT_SQL };
        let rows = sqlx::query(sql)
            .bind(company.as_str())
            .bind(source_only)
            .fetch_all(&mut *self.connection)
            .await?;
        rows.iter().map(|row| batch_row(row, true)).collect()
    }

    pub async fn items(
        &mut self,
        company: &CompanyId,
        batch_id: &str,
    ) -> Result<Vec<InstructionRow>, Error> {
        Self::guard(company)?;
        let rows = sqlx::query(concat!(
            "SELECT s.id,s.batch_id,s.invoice_id,s.invoice_version,s.amount_minor,s.beneficiary_name,s.beneficiary_account,s.status,s.evidence,s.resolved_by,s.bank_reference,s.payment_id,s.bank_transaction_id,s.version,s.created_at,s.updated_at,i.invoice_number,i.currency",
            " FROM finance_supplier_instructions s JOIN finance_supplier_batches b ON b.id=s.batch_id JOIN finance_invoices i ON i.id=s.invoice_id WHERE s.batch_id=$1 AND b.company_id=$2 ORDER BY s.id"
        ))
            .bind(batch_id)
            .bind(company.as_str())
            .fetch_all(&mut *self.connection)
            .await?;
        rows.iter().map(instruction_row).collect()
    }

    pub async fn invoices(
        &mut self,
        company: &CompanyId,
        source_only: bool,
        invoice_id: Option<&str>,
    ) -> Result<Vec<InvoiceOptionRow>, Error> {
        Self::guard(company)?;
        let query: &'static str = if invoice_id.is_some() {
            INVOICES_ONE_SQL
        } else {
            INVOICES_SQL
        };
        let mut statement = sqlx::query(query).bind(company.as_str()).bind(source_only);
        if let Some(id) = invoice_id {
            statement = statement.bind(id);
        }
        let rows = statement.fetch_all(&mut *self.connection).await?;
        rows.iter()
            .map(|row| {
                Ok(InvoiceOptionRow {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    party_id: row.try_get("party_id")?,
                    party_name: row.try_get("party_name")?,
                    kind: row.try_get("kind")?,
                    invoice_number: row.try_get("invoice_number")?,
                    invoice_date: row.try_get("invoice_date")?,
                    due_date: row.try_get("due_date")?,
                    currency: row.try_get("currency")?,
                    outstanding_minor: row.try_get("outstanding_minor")?,
                    available_minor: row.try_get("available_minor")?,
                    source_type: row.try_get("source_type")?,
                    status: row.try_get("status")?,
                    version: row.try_get("version")?,
                })
            })
            .collect()
    }

    pub async fn accounts(&mut self, company: &CompanyId) -> Result<Vec<AccountRow>, Error> {
        Self::guard(company)?;
        let rows = sqlx::query(
            "SELECT a.id,a.code,a.name,a.currency FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.company_id=$1 AND a.category='asset' AND a.status='active' AND a.id=(SELECT cash_account_id FROM commerce_settings WHERE company_id=a.company_id) AND c.status='active' AND a.currency=c.base_currency ORDER BY a.code",
        )
        .bind(company.as_str())
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(AccountRow {
                    id: row.try_get("id")?,
                    code: row.try_get("code")?,
                    name: row.try_get("name")?,
                    currency: row.try_get("currency")?,
                })
            })
            .collect()
    }

    pub async fn periods(&mut self, company: &CompanyId) -> Result<Vec<PeriodRow>, Error> {
        Self::guard(company)?;
        let rows = sqlx::query(
            "SELECT id,name FROM finance_periods WHERE company_id=$1 AND state='open' ORDER BY start_date",
        )
        .bind(company.as_str())
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(PeriodRow {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                })
            })
            .collect()
    }

    pub async fn bank(
        &mut self,
        company: &CompanyId,
        bank_account: &str,
        source_only: bool,
        currency: &str,
        planned_date: &str,
        batch_id: &str,
    ) -> Result<Vec<BankRow>, Error> {
        Self::guard(company)?;
        let rows = sqlx::query(
            "SELECT t.id,t.company_id,t.transaction_date,t.description,t.amount_minor,t.currency,t.match_status,s.bank_account FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.company_id=$1 AND s.bank_account=$2 AND t.match_status IN ('unmatched','proposed') AND (NOT $3 OR (t.currency=$4 AND t.transaction_date>=$5 AND EXISTS(SELECT 1 FROM finance_supplier_instructions instruction JOIN finance_supplier_batches owned ON owned.id=instruction.batch_id WHERE instruction.batch_id=$6 AND owned.company_id=$1 AND instruction.status IN ('exported','unknown') AND t.amount_minor=-instruction.amount_minor))) ORDER BY t.transaction_date DESC LIMIT 200",
        )
        .bind(company.as_str())
        .bind(bank_account)
        .bind(source_only)
        .bind(currency)
        .bind(planned_date)
        .bind(batch_id)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(BankRow {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    transaction_date: row.try_get("transaction_date")?,
                    description: row.try_get("description")?,
                    amount_minor: row.try_get("amount_minor")?,
                    currency: row.try_get("currency")?,
                    match_status: row.try_get("match_status")?,
                    bank_account: row.try_get("bank_account")?,
                })
            })
            .collect()
    }
}

impl SupplierPaymentReadRepository for PgSupplierPaymentRead<'_> {
    type Error = Error;

    fn batch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PaymentReadFuture<'a, Option<BatchRow>, Self::Error> {
        Box::pin(async move { PgSupplierPaymentRead::batch(self, company, id).await })
    }

    fn item<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PaymentReadFuture<'a, Option<InstructionRow>, Self::Error> {
        Box::pin(async move { PgSupplierPaymentRead::item(self, company, id).await })
    }

    fn list<'a>(
        &'a mut self,
        company: &'a CompanyId,
        source_only: bool,
        for_work: bool,
    ) -> PaymentReadFuture<'a, Vec<BatchRow>, Self::Error> {
        Box::pin(
            async move { PgSupplierPaymentRead::list(self, company, source_only, for_work).await },
        )
    }

    fn items<'a>(
        &'a mut self,
        company: &'a CompanyId,
        batch_id: &'a str,
    ) -> PaymentReadFuture<'a, Vec<InstructionRow>, Self::Error> {
        Box::pin(async move { PgSupplierPaymentRead::items(self, company, batch_id).await })
    }

    fn invoices<'a>(
        &'a mut self,
        company: &'a CompanyId,
        source_only: bool,
        invoice_id: Option<&'a str>,
    ) -> PaymentReadFuture<'a, Vec<InvoiceOptionRow>, Self::Error> {
        Box::pin(async move {
            PgSupplierPaymentRead::invoices(self, company, source_only, invoice_id).await
        })
    }

    fn accounts<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PaymentReadFuture<'a, Vec<AccountRow>, Self::Error> {
        Box::pin(async move { PgSupplierPaymentRead::accounts(self, company).await })
    }

    fn periods<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PaymentReadFuture<'a, Vec<PeriodRow>, Self::Error> {
        Box::pin(async move { PgSupplierPaymentRead::periods(self, company).await })
    }

    fn bank<'a>(
        &'a mut self,
        company: &'a CompanyId,
        bank_account: &'a str,
        source_only: bool,
        currency: &'a str,
        planned_date: &'a str,
        batch_id: &'a str,
    ) -> PaymentReadFuture<'a, Vec<BankRow>, Self::Error> {
        Box::pin(async move {
            PgSupplierPaymentRead::bank(
                self,
                company,
                bank_account,
                source_only,
                currency,
                planned_date,
                batch_id,
            )
            .await
        })
    }
}
