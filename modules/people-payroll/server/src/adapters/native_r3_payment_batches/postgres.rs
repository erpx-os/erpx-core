//! sqlx execution for the payment-batch writes: owner reads
//! (people-payroll + finance payroll read plans, `?` renumbered
//! to `$n`) and one-transaction staged commits (posted-source /
//! posted-item / contractor guards + stmt 37/38 + legacy receipt;
//! retry/approve guards + stmt 39/40 + decision evidence;
//! export guards + stmt 41/42; payment-version guard + stmt
//! 43/44/45 with journal steps), each closing with the workflow
//! ledger like the landed lifecycle slice.

use super::application::{
    BatchFuture, BatchReads, BatchUnit, ConfirmCommit, ExportCommit, key_invalid,
};
use super::domain::{
    ApproveBatchRow, ApproveResult, BankTxRow, BatchActor, Bind, ConfirmBatchRow, ConfirmItemRow,
    ConfirmResult, CreateInput, CreatePlan, CreateResult, ExportBatchRow,
    ExportItemRow, ExportResult, InvoiceRow, OP_APPROVE, OP_CONFIRM, OP_CREATE,
    OP_EXPORT, OP_RETRY, PayrollItemRow, PostedRow, PostingRow, RetryBatchRow, RetryResult,
    SourceRow, Stmt, command_digest, confirm_input_json, create_input_json, expected_version_json,
    request_hash, unavailable, valid_commit_key, valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

pub const SQL_DUPLICATE: &str = "SELECT id FROM hr_payment_batches WHERE company_id=$1 AND source_type=$2 AND source_id=$3 AND status NOT IN ('cancelled') LIMIT 1";
pub const SQL_SOURCE: &str =
    "SELECT id,status,currency FROM hr_payroll_runs WHERE id=$1 AND company_id=$2";
pub const SQL_POSTED: &str = "SELECT id,engagement_id,net_minor,currency,input_snapshot_json FROM hr_payroll_items WHERE run_id=$1 AND net_minor>0 AND status='posted' ORDER BY engagement_id";
pub const SQL_INVOICE: &str = "SELECT i.id,i.status,i.currency,i.total_minor,p.name AS legal_name FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id WHERE i.id=$1 AND i.company_id=$2 AND i.kind='payable' AND p.kind='supplier' AND p.person_id IS NULL AND i.source_type!='expense_claim'";
pub const SQL_BANK_CREATE: &str = "SELECT id FROM finance_accounts WHERE id=$1 AND company_id=$2 AND category='asset' AND currency=$3 AND status='active'";
pub const SQL_RETRY_BATCH: &str = "SELECT source_type,source_id,status,version FROM hr_payment_batches WHERE id=$1 AND company_id=$2";
pub const SQL_FAILED_COUNT: &str =
    "SELECT COUNT(*) count FROM hr_payment_batch_items WHERE batch_id=$1 AND status='failed'";
pub const SQL_APPROVE_BATCH: &str = "SELECT status,version,source_type,created_by,retry_requested_by FROM hr_payment_batches WHERE id=$1 AND company_id=$2";
pub const SQL_EXPORT_BATCH: &str = "SELECT id,status,version,source_type,source_id,format_code,retry_requested_by FROM hr_payment_batches WHERE id=$1 AND company_id=$2";
pub const SQL_EXPORT_ITEMS: &str = "SELECT id,reference,person_id,payee_name,amount_minor,currency,status FROM hr_payment_batch_items WHERE batch_id=$1 AND status=$2 ORDER BY reference";
pub const SQL_EXPORT_POSTED: &str = "SELECT id,engagement_id,net_minor,currency,input_snapshot_json FROM hr_payroll_items WHERE run_id=$1 AND status='posted' AND $2=('PAY-'||$3||'-'||id)";
pub const SQL_CONFIRM_BATCH: &str = "SELECT id,status,version,source_type,source_id,currency,bank_account_id FROM hr_payment_batches WHERE id=$1 AND company_id=$2";
pub const SQL_CONFIRM_ITEMS: &str = "SELECT id,reference,status,amount_minor,engagement_id FROM hr_payment_batch_items WHERE batch_id=$1";
pub const SQL_CONFIRM_ITEM: &str = "SELECT id,gross_minor,deductions_minor,employer_cost_minor,net_minor,input_snapshot_json,result_json FROM hr_payroll_items WHERE run_id=$1 AND engagement_id=$2 AND net_minor=$3";
pub const SQL_POSTING: &str = "SELECT p.journal_id,j.chart_id,r.pay_date::text AS pay_date FROM hr_payroll_postings p JOIN hr_payroll_runs r ON r.id=p.run_id JOIN finance_journals j ON j.id=p.journal_id WHERE p.run_id=$1 AND r.company_id=$2 AND j.status='posted'";
pub const SQL_PAYABLES: &str = "SELECT DISTINCT account_id FROM finance_journal_lines WHERE journal_id=$1 AND description IN ('Net payroll payable','Net pay payable to employees')";
pub const SQL_CONFIRM_BANK: &str = "SELECT id FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND currency=$4 AND category='asset' AND status='active'";
pub const SQL_BANK_TX: &str = "SELECT t.id,t.version,t.amount_minor,t.currency,t.match_status,t.transaction_date::text AS transaction_date,t.external_id,s.bank_account FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=$1 AND t.company_id=$2";
pub const SQL_PERIODS: &str = "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$3";
pub const SQL_REPLAY: &str =
    "SELECT request_hash,record_id,result_json FROM command_receipts WHERE command_id=$1";
pub const SQL_LEGACY_RECEIPT: &str =
    "SELECT 1 FROM hr_command_receipts WHERE command_id=$1 LIMIT 1";

pub const GUARD_POSTED_RUN: &str =
    "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=$1 AND company_id=$2 AND status='posted')";
pub const GUARD_POSTED_ITEM: &str = "EXISTS(SELECT 1 FROM hr_payroll_items WHERE id=$1 AND run_id=$2 AND status='posted' AND net_minor=$3 AND input_snapshot_json=$4)";
pub const GUARD_SUPPLIER: &str = "NOT EXISTS(SELECT 1 FROM finance_supplier_instructions WHERE invoice_id=$1 AND status IN ('reserved','exported','unknown','confirmed'))";
pub const GUARD_CONTRACTOR_UNIQUE: &str = "NOT EXISTS(SELECT 1 FROM hr_payment_batches WHERE company_id=$1 AND source_type='contractor' AND source_id=$2 AND status<>'cancelled' AND id<>$3)";
pub const GUARD_RETRY_VERSION: &str = "EXISTS(SELECT 1 FROM hr_payment_batches WHERE id=$1 AND company_id=$2 AND source_type='payroll' AND status='partially_settled' AND version=$3)";
pub const GUARD_RETRY_ITEMS: &str =
    "EXISTS(SELECT 1 FROM hr_payment_batch_items WHERE batch_id=$1 AND status='failed')";
pub const GUARD_BATCH_REVIEW: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"source_type\", \"source_id\", \"currency\", \"status\", \"format_code\", \"file_key\", \"file_checksum\", \"total_minor\", \"version\", \"created_by\", \"approved_by\", \"exported_at\", \"created_at\", \"updated_at\", \"bank_account_id\", \"retry_requested_by\" FROM hr_payment_batches) hr_payment_batches WHERE id=$1 AND company_id=$2 AND version=$3 AND status='draft' AND NOT iam_same_person(COALESCE(retry_requested_by,created_by),$4,company_id))";
pub const GUARD_EXPORT_ITEM: &str = "EXISTS(SELECT 1 FROM hr_payment_batch_items b JOIN hr_payroll_items p ON p.run_id=$1 AND p.id=$2 WHERE b.id=$3 AND b.batch_id=$4 AND b.status=$5 AND b.reference=$6 AND b.person_id=$7 AND b.payee_name=$8 AND b.amount_minor=$9 AND b.currency=$10 AND p.status='posted' AND p.net_minor=$11 AND p.currency=$12 AND p.input_snapshot_json=$13)";
pub const GUARD_EXPORT_VERSION: &str = "EXISTS(SELECT 1 FROM hr_payment_batches WHERE id=$1 AND company_id=$2 AND status='approved' AND version=$3)";
pub const GUARD_EXPORT_ITEMS: &str =
    "(SELECT COUNT(*) FROM hr_payment_batch_items WHERE batch_id=$1 AND status=$2)=$3";
pub const GUARD_PAYMENT_VERSION: &str = "EXISTS(SELECT 1 FROM hr_payment_batches WHERE id=$1 AND company_id=$2 AND version=$3 AND status=$4)";
pub const GUARD_BANK_STMT: &str = "EXISTS(SELECT 1 FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=$1 AND t.company_id=$2 AND t.version=$3 AND t.match_status IN ('unmatched','proposed') AND s.bank_account=$4 AND t.currency=$5 AND t.amount_minor=$6 AND t.external_id=$7)";

pub const SQL_BATCH_INSERT: &str = "INSERT INTO hr_payment_batches(id,company_id,source_type,source_id,currency,status,format_code,total_minor,bank_account_id,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";
pub const SQL_ITEM_INSERT: &str = "INSERT INTO hr_payment_batch_items(id,batch_id,engagement_id,person_id,reference,payee_name,amount_minor,currency) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
pub const SQL_LEGACY_INSERT: &str = "INSERT INTO hr_command_receipts(command_id,operation,request_hash,result_json,created_at) VALUES($1,$2,$3,$4,$5)";
pub const SQL_RETRY: &str = "UPDATE hr_payment_batches SET status='draft',retry_requested_by=$1,approved_by=NULL,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4 AND version=$5";
pub const SQL_APPROVE: &str = "UPDATE hr_payment_batches SET status='approved',approved_by=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4 AND status='draft' AND version=$5";
pub const SQL_FACTS_APPROVE: &str = "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
pub const SQL_EXPORT_INSERT: &str = "INSERT INTO hr_payment_batch_exports(id,company_id,batch_id,batch_version,file_key,checksum_sha256,item_count,total_minor,exported_by,exported_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)";
pub const SQL_EXPORT_UPDATE: &str = "UPDATE hr_payment_batches SET status='exported',file_key=$1,file_checksum=$2,exported_at=$3,version=version+1,updated_at=$4 WHERE id=$5 AND company_id=$6 AND version=$7";
pub const SQL_SETTLEMENT_INSERT: &str = "INSERT INTO hr_payroll_payment_settlements(id,company_id,batch_id,batch_item_id,bank_transaction_id,journal_id,confirmed_by,confirmed_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
pub const SQL_ITEM_UPDATE: &str = "UPDATE hr_payment_batch_items SET status=$1,confirmation_ref=$2,settled_at=$3 WHERE batch_id=$4 AND reference=$5 AND status IN ('outstanding','failed')";
pub const SQL_BATCH_UPDATE: &str = "UPDATE hr_payment_batches SET status=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4";

pub const ALL_STATEMENTS: [&str; 33] = [
    SQL_DUPLICATE,
    SQL_SOURCE,
    SQL_POSTED,
    SQL_INVOICE,
    SQL_BANK_CREATE,
    SQL_RETRY_BATCH,
    SQL_FAILED_COUNT,
    SQL_APPROVE_BATCH,
    SQL_EXPORT_BATCH,
    SQL_EXPORT_ITEMS,
    SQL_EXPORT_POSTED,
    SQL_CONFIRM_BATCH,
    SQL_CONFIRM_ITEMS,
    SQL_CONFIRM_ITEM,
    SQL_POSTING,
    SQL_PAYABLES,
    SQL_CONFIRM_BANK,
    SQL_BANK_TX,
    SQL_PERIODS,
    SQL_REPLAY,
    SQL_LEGACY_RECEIPT,
    GUARD_POSTED_RUN,
    GUARD_POSTED_ITEM,
    GUARD_SUPPLIER,
    GUARD_CONTRACTOR_UNIQUE,
    GUARD_RETRY_VERSION,
    GUARD_RETRY_ITEMS,
    GUARD_BATCH_REVIEW,
    GUARD_EXPORT_ITEM,
    GUARD_EXPORT_VERSION,
    GUARD_EXPORT_ITEMS,
    GUARD_PAYMENT_VERSION,
    GUARD_BANK_STMT,
];

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn prior_result<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
) -> Result<T, BusinessError> {
    if stored_hash != expected {
        return Err(conflict());
    }
    let text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

/// One Pg store implementing the payment-batch reads and units.
pub struct PgPaymentBatches {
    pool: DatabasePool,
}

impl PgPaymentBatches {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl BatchReads for PgPaymentBatches {
    fn duplicate_exists<'a>(
        &'a self,
        company_id: &'a str,
        source_type: &'a str,
        source_id: &'a str,
    ) -> BatchFuture<'a, bool> {
        let (company_id, source_type, source_id) = (
            company_id.to_owned(),
            source_type.to_owned(),
            source_id.to_owned(),
        );
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_DUPLICATE))
                .bind(&company_id)
                .bind(&source_type)
                .bind(&source_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn payroll_source<'a>(
        &'a self,
        company_id: &'a str,
        source_id: &'a str,
    ) -> BatchFuture<'a, Option<SourceRow>> {
        let (company_id, source_id) = (company_id.to_owned(), source_id.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_SOURCE))
                .bind(&source_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(SourceRow {
                    status: text(row, "status")?,
                    currency: text(row, "currency")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn posted_items<'a>(&'a self, source_id: &'a str) -> BatchFuture<'a, Vec<PostedRow>> {
        let source_id = source_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_POSTED))
                .bind(&source_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(PostedRow {
                    id: text(row, "id")?,
                    engagement_id: optional_text(row, "engagement_id")?,
                    net_minor: integer(row, "net_minor")?,
                    currency: text(row, "currency")?,
                    input_snapshot_json: optional_text(row, "input_snapshot_json")?,
                });
            }
            Ok(out)
        })
    }

    fn invoice<'a>(
        &'a self,
        company_id: &'a str,
        source_id: &'a str,
    ) -> BatchFuture<'a, Option<InvoiceRow>> {
        let (company_id, source_id) = (company_id.to_owned(), source_id.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_INVOICE))
                .bind(&source_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(InvoiceRow {
                    id: text(row, "id")?,
                    status: text(row, "status")?,
                    currency: text(row, "currency")?,
                    total_minor: integer(row, "total_minor")?,
                    legal_name: text(row, "legal_name")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn bank_account_exists<'a>(
        &'a self,
        bank_account_id: &'a str,
        company_id: &'a str,
        currency: &'a str,
    ) -> BatchFuture<'a, bool> {
        let (bank_account_id, company_id, currency) = (
            bank_account_id.to_owned(),
            company_id.to_owned(),
            currency.to_owned(),
        );
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_BANK_CREATE))
                .bind(&bank_account_id)
                .bind(&company_id)
                .bind(&currency)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn retry_batch<'a>(
        &'a self,
        company_id: &'a str,
        batch_id: &'a str,
    ) -> BatchFuture<'a, Option<RetryBatchRow>> {
        let (company_id, batch_id) = (company_id.to_owned(), batch_id.to_owned());
        Box::pin(async move {
            if !valid_id(&batch_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_RETRY_BATCH))
                .bind(&batch_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(RetryBatchRow {
                    source_type: text(row, "source_type")?,
                    source_id: text(row, "source_id")?,
                    status: text(row, "status")?,
                    version: integer(row, "version")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn failed_count<'a>(&'a self, batch_id: &'a str) -> BatchFuture<'a, i64> {
        let batch_id = batch_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_FAILED_COUNT))
                .bind(&batch_id)
                .fetch_one(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            integer(&row, "count")
        })
    }

    fn approve_batch<'a>(
        &'a self,
        company_id: &'a str,
        batch_id: &'a str,
    ) -> BatchFuture<'a, Option<ApproveBatchRow>> {
        let (company_id, batch_id) = (company_id.to_owned(), batch_id.to_owned());
        Box::pin(async move {
            if !valid_id(&batch_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_APPROVE_BATCH))
                .bind(&batch_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(ApproveBatchRow {
                    status: text(row, "status")?,
                    version: integer(row, "version")?,
                    source_type: text(row, "source_type")?,
                    created_by: text(row, "created_by")?,
                    retry_requested_by: optional_text(row, "retry_requested_by")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn export_batch<'a>(
        &'a self,
        company_id: &'a str,
        batch_id: &'a str,
    ) -> BatchFuture<'a, Option<ExportBatchRow>> {
        let (company_id, batch_id) = (company_id.to_owned(), batch_id.to_owned());
        Box::pin(async move {
            if !valid_id(&batch_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_EXPORT_BATCH))
                .bind(&batch_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(ExportBatchRow {
                    id: text(row, "id")?,
                    status: text(row, "status")?,
                    version: integer(row, "version")?,
                    source_type: text(row, "source_type")?,
                    source_id: text(row, "source_id")?,
                    format_code: text(row, "format_code")?,
                    retry_requested_by: optional_text(row, "retry_requested_by")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn export_items<'a>(
        &'a self,
        batch_id: &'a str,
        eligible_status: &'a str,
    ) -> BatchFuture<'a, Vec<ExportItemRow>> {
        let (batch_id, eligible_status) = (batch_id.to_owned(), eligible_status.to_owned());
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_EXPORT_ITEMS))
                .bind(&batch_id)
                .bind(&eligible_status)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(ExportItemRow {
                    id: text(row, "id")?,
                    reference: text(row, "reference")?,
                    person_id: optional_text(row, "person_id")?,
                    payee_name: text(row, "payee_name")?,
                    amount_minor: integer(row, "amount_minor")?,
                    currency: text(row, "currency")?,
                });
            }
            Ok(out)
        })
    }

    fn export_posted<'a>(
        &'a self,
        source_id: &'a str,
        reference: &'a str,
    ) -> BatchFuture<'a, Option<PostedRow>> {
        let (source_id, reference) = (source_id.to_owned(), reference.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_EXPORT_POSTED))
                .bind(&source_id)
                .bind(&reference)
                .bind(&source_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(PostedRow {
                    id: text(row, "id")?,
                    engagement_id: optional_text(row, "engagement_id")?,
                    net_minor: integer(row, "net_minor")?,
                    currency: text(row, "currency")?,
                    input_snapshot_json: optional_text(row, "input_snapshot_json")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn confirm_batch<'a>(
        &'a self,
        company_id: &'a str,
        batch_id: &'a str,
    ) -> BatchFuture<'a, Option<ConfirmBatchRow>> {
        let (company_id, batch_id) = (company_id.to_owned(), batch_id.to_owned());
        Box::pin(async move {
            if !valid_id(&batch_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CONFIRM_BATCH))
                .bind(&batch_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(ConfirmBatchRow {
                    id: text(row, "id")?,
                    status: text(row, "status")?,
                    version: integer(row, "version")?,
                    source_type: text(row, "source_type")?,
                    source_id: text(row, "source_id")?,
                    currency: text(row, "currency")?,
                    bank_account_id: optional_text(row, "bank_account_id")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn confirm_items<'a>(&'a self, batch_id: &'a str) -> BatchFuture<'a, Vec<ConfirmItemRow>> {
        let batch_id = batch_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_CONFIRM_ITEMS))
                .bind(&batch_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(ConfirmItemRow {
                    id: text(row, "id")?,
                    reference: text(row, "reference")?,
                    status: text(row, "status")?,
                    amount_minor: integer(row, "amount_minor")?,
                    engagement_id: optional_text(row, "engagement_id")?,
                });
            }
            Ok(out)
        })
    }

    fn confirm_posting<'a>(
        &'a self,
        company_id: &'a str,
        source_id: &'a str,
    ) -> BatchFuture<'a, Option<PostingRow>> {
        let (company_id, source_id) = (company_id.to_owned(), source_id.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_POSTING))
                .bind(&source_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(PostingRow {
                    journal_id: text(row, "journal_id")?,
                    chart_id: text(row, "chart_id")?,
                    pay_date: text(row, "pay_date")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn payables<'a>(&'a self, journal_id: &'a str) -> BatchFuture<'a, Vec<String>> {
        let journal_id = journal_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_PAYABLES))
                .bind(&journal_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(text(row, "account_id")?);
            }
            Ok(out)
        })
    }

    fn confirm_bank_account<'a>(
        &'a self,
        bank_account_id: &'a str,
        company_id: &'a str,
        chart_id: &'a str,
        currency: &'a str,
    ) -> BatchFuture<'a, bool> {
        let (bank_account_id, company_id, chart_id, currency) = (
            bank_account_id.to_owned(),
            company_id.to_owned(),
            chart_id.to_owned(),
            currency.to_owned(),
        );
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CONFIRM_BANK))
                .bind(&bank_account_id)
                .bind(&company_id)
                .bind(&chart_id)
                .bind(&currency)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn bank_transaction<'a>(
        &'a self,
        company_id: &'a str,
        transaction_id: &'a str,
    ) -> BatchFuture<'a, Option<BankTxRow>> {
        let (company_id, transaction_id) = (company_id.to_owned(), transaction_id.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_BANK_TX))
                .bind(&transaction_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(BankTxRow {
                    id: text(row, "id")?,
                    version: integer(row, "version")?,
                    amount_minor: integer(row, "amount_minor")?,
                    currency: text(row, "currency")?,
                    match_status: text(row, "match_status")?,
                    transaction_date: text(row, "transaction_date")?,
                    external_id: text(row, "external_id")?,
                    bank_account: text(row, "bank_account")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn confirm_periods<'a>(
        &'a self,
        company_id: &'a str,
        transaction_date: &'a str,
    ) -> BatchFuture<'a, Vec<String>> {
        let (company_id, transaction_date) = (company_id.to_owned(), transaction_date.to_owned());
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_PERIODS))
                .bind(&company_id)
                .bind(&transaction_date)
                .bind(&transaction_date)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(text(row, "id")?);
            }
            Ok(out)
        })
    }

    fn confirm_payroll_item<'a>(
        &'a self,
        source_id: &'a str,
        engagement_id: Option<&'a str>,
        amount_minor: i64,
    ) -> BatchFuture<'a, Option<PayrollItemRow>> {
        let source_id = source_id.to_owned();
        let engagement_id = engagement_id.map(ToOwned::to_owned);
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CONFIRM_ITEM))
                .bind(&source_id)
                .bind(&engagement_id)
                .bind(amount_minor)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(PayrollItemRow {
                    id: text(row, "id")?,
                    gross_minor: integer(row, "gross_minor")?,
                    deductions_minor: integer(row, "deductions_minor")?,
                    employer_cost_minor: integer(row, "employer_cost_minor")?,
                    net_minor: integer(row, "net_minor")?,
                    input_snapshot_json: text(row, "input_snapshot_json")?,
                    result_json: text(row, "result_json")?,
                })),
                None => Ok(None),
            }
        })
    }
}

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn key_gate(key: &str) -> Result<(), BusinessError> {
    if !valid_commit_key(key) {
        return Err(key_invalid());
    }
    Ok(())
}

async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    key: &str,
    hash: &str,
) -> Result<Option<T>, TxError> {
    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match &prior {
        Some(row) => {
            let stored: String = row
                .try_get("request_hash")
                .map_err(|_| biz(unavailable()))?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
            Ok(Some(prior_result(&stored, raw, hash).map_err(biz)?))
        }
        None => Ok(None),
    }
}

async fn replay_pool<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
) -> Result<Option<T>, BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match &row {
        Some(row) => {
            let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
            Ok(Some(prior_result(&stored, raw, hash)?))
        }
        None => Ok(None),
    }
}

async fn exec_stmt(connection: &mut sqlx::PgConnection, stmt: &Stmt) -> Result<(), TxError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(stmt.sql.as_str()));
    for bind in &stmt.binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::OptText(value) => query.bind(value),
            Bind::I64(value) => query.bind(value),
            Bind::F64(value) => query.bind(value),
            Bind::Bool(value) => query.bind(value),
            Bind::Null => query.bind(Option::<String>::None),
        };
    }
    query
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

fn guard_fail(code: &'static str, message: &'static str) -> TxError {
    biz(err(FailureKind::Conflict, code, message))
}

impl BatchUnit for PgPaymentBatches {
    fn replay_create<'a>(
        &'a self,
        actor: &'a BatchActor,
        input_json: &'a str,
        key: &'a str,
    ) -> BatchFuture<'a, Option<CreateResult>> {
        let actor = actor.clone();
        let input_json = input_json.to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
                .bind(&key)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => {
                    let record_id: String = row.try_get("record_id").map_err(|_| unavailable())?;
                    let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
                    let expected = request_hash(&actor, OP_CREATE, &record_id, &input_json);
                    let raw: Option<String> =
                        row.try_get("result_json").map_err(|_| unavailable())?;
                    Ok(Some(prior_result(&stored, raw, &expected)?))
                }
                None => {
                    let legacy = sqlx::query(sqlx::AssertSqlSafe(SQL_LEGACY_RECEIPT))
                        .bind(&key)
                        .fetch_optional(self.pool.raw())
                        .await
                        .map_err(|_| unavailable())?;
                    if legacy.is_some() {
                        return Err(err(
                            FailureKind::Conflict,
                            "IDEMPOTENCY_CONFLICT",
                            "This legacy command has no work context. Review its result before retrying.",
                        ));
                    }
                    Ok(None)
                }
            }
        })
    }

    fn replay_retry<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> BatchFuture<'a, Option<RetryResult>> {
        let (key, hash) = (key.to_owned(), hash.to_owned());
        Box::pin(async move { replay_pool(&self.pool, &key, &hash).await })
    }

    fn replay_approve<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> BatchFuture<'a, Option<ApproveResult>> {
        let (key, hash) = (key.to_owned(), hash.to_owned());
        Box::pin(async move { replay_pool(&self.pool, &key, &hash).await })
    }

    fn replay_export<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> BatchFuture<'a, Option<ExportResult>> {
        let (key, hash) = (key.to_owned(), hash.to_owned());
        Box::pin(async move { replay_pool(&self.pool, &key, &hash).await })
    }

    fn replay_confirm<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> BatchFuture<'a, Option<ConfirmResult>> {
        let (key, hash) = (key.to_owned(), hash.to_owned());
        Box::pin(async move { replay_pool(&self.pool, &key, &hash).await })
    }

    fn commit_create<'a>(
        &'a self,
        actor: &'a BatchActor,
        input: &'a CreateInput,
        plan: &'a CreatePlan,
        key: &'a str,
        now_ms: i64,
    ) -> BatchFuture<'a, CreateResult> {
        let actor = actor.clone();
        let input = input.clone();
        let plan = plan.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let input_json = create_input_json(&input);
            let hash = request_hash(&actor, OP_CREATE, &plan.batch_id, &input_json);
            let result = CreateResult {
                id: plan.batch_id.clone(),
                status: "draft".to_owned(),
                total_minor: plan.total_minor,
                item_count: plan.items.len() as i64,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let plan = plan.clone();
                let key = key.clone();
                let hash = hash.clone();
                let input_json = input_json.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<CreateResult>(&mut *connection, &key, &hash).await?
                    {
                        return Ok(prior);
                    }
                    if input.source_type == "payroll" {
                        let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                            "SELECT ({GUARD_POSTED_RUN})"
                        )))
                        .bind(&input.source_id)
                        .bind(&actor.company_id)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                        if !ok {
                            return Err(guard_fail(
                                "PAYROLL_NOT_POSTED",
                                "Payroll must be posted before payment export.",
                            ));
                        }
                        for item in plan.items.iter().filter(|i| i.snapshot_json.is_some()) {
                            let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                                "SELECT ({GUARD_POSTED_ITEM})"
                            )))
                            .bind(&item.posted_id)
                            .bind(&input.source_id)
                            .bind(item.amount_minor)
                            .bind(item.snapshot_json.as_deref())
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                            if !ok {
                                return Err(guard_fail(
                                    "PAYROLL_PAYEE_REVIEW_REQUIRED",
                                    "The posted payroll item lacks an approved employee payment identity.",
                                ));
                            }
                        }
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_BATCH_INSERT))
                        .bind(&plan.batch_id)
                        .bind(&actor.company_id)
                        .bind(&input.source_type)
                        .bind(&input.source_id)
                        .bind(&plan.currency)
                        .bind("draft")
                        .bind(&input.format_code)
                        .bind(plan.total_minor)
                        .bind(if input.source_type == "payroll" {
                            input.bank_account_id.as_deref()
                        } else {
                            None
                        })
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    if input.source_type == "contractor" {
                        let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                            "SELECT ({GUARD_SUPPLIER})"
                        )))
                        .bind(&input.source_id)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                        if !ok {
                            return Err(guard_fail(
                                "PAYMENT_BATCH_EXISTS",
                                "An outstanding payment batch already exists for this obligation.",
                            ));
                        }
                        let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                            "SELECT ({GUARD_CONTRACTOR_UNIQUE})"
                        )))
                        .bind(&actor.company_id)
                        .bind(&input.source_id)
                        .bind(&plan.batch_id)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                        if !ok {
                            return Err(guard_fail(
                                "PAYMENT_BATCH_EXISTS",
                                "An outstanding payment batch already exists for this obligation.",
                            ));
                        }
                        for stmt in &plan.finance_stmts {
                            exec_stmt(&mut *connection, stmt).await?;
                        }
                    }
                    for item in &plan.items {
                        sqlx::query(sqlx::AssertSqlSafe(SQL_ITEM_INSERT))
                            .bind(&item.id)
                            .bind(&plan.batch_id)
                            .bind(&item.engagement_id)
                            .bind(&item.person_id)
                            .bind(&item.reference)
                            .bind(&item.payee_name)
                            .bind(item.amount_minor)
                            .bind(&item.currency)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_LEGACY_INSERT))
                        .bind(&key)
                        .bind(OP_CREATE)
                        .bind(command_digest(&actor, &input_json))
                        .bind(serde_json::to_string(&result).map_err(|_| biz(unavailable()))?)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_CREATE,
                            record_type: "hr_payment_batches",
                            audit_stem: "people-payment-batch",
                            record_id: &result.id,
                            version: 1,
                            result: &result,
                            state: "draft",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_retry<'a>(
        &'a self,
        actor: &'a BatchActor,
        batch_id: &'a str,
        expected_version: i64,
        retry_items: i64,
        key: &'a str,
        now_ms: i64,
    ) -> BatchFuture<'a, RetryResult> {
        let actor = actor.clone();
        let batch_id = batch_id.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(
                &actor,
                OP_RETRY,
                &batch_id,
                &expected_version_json(expected_version),
            );
            let result = RetryResult {
                id: batch_id.clone(),
                status: "draft".to_owned(),
                version: expected_version + 1,
                retry_items,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let batch_id = batch_id.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<RetryResult>(&mut *connection, &key, &hash).await?
                    {
                        return Ok(prior);
                    }
                    for condition in [GUARD_RETRY_VERSION, GUARD_RETRY_ITEMS] {
                        let mut query = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                            "SELECT ({condition})"
                        )));
                        query = if condition == GUARD_RETRY_VERSION {
                            query
                                .bind(&batch_id)
                                .bind(&actor.company_id)
                                .bind(expected_version)
                        } else {
                            query.bind(&batch_id)
                        };
                        let ok: bool = query
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                        if !ok {
                            return Err(guard_fail(
                                "PAYMENT_RETRY_NOT_READY",
                                "Refresh the partially settled payroll batch before preparing a retry.",
                            ));
                        }
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_RETRY))
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(&batch_id)
                        .bind(&actor.company_id)
                        .bind(expected_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_RETRY,
                            record_type: "hr_payment_batches",
                            audit_stem: "people-payment-batch",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: "draft",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_approve<'a>(
        &'a self,
        actor: &'a BatchActor,
        batch_id: &'a str,
        expected_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> BatchFuture<'a, ApproveResult> {
        let actor = actor.clone();
        let batch_id = batch_id.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(
                &actor,
                OP_APPROVE,
                &batch_id,
                &expected_version_json(expected_version),
            );
            let result = ApproveResult {
                id: batch_id.clone(),
                status: "approved".to_owned(),
                version: expected_version + 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let batch_id = batch_id.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<ApproveResult>(&mut *connection, &key, &hash).await?
                    {
                        return Ok(prior);
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_BATCH_REVIEW})"
                    )))
                    .bind(&batch_id)
                    .bind(&actor.company_id)
                    .bind(expected_version)
                    .bind(&actor.user_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(guard_fail(
                            "PAYMENT_BATCH_NOT_APPROVABLE",
                            "Refresh the payment batch before approving it.",
                        ));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_APPROVE))
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(&batch_id)
                        .bind(&actor.company_id)
                        .bind(expected_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_FACTS_APPROVE))
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(&key)
                        .bind(&batch_id)
                        .bind(OP_APPROVE)
                        .bind(&actor.user_id)
                        .bind(&actor.assignment_id)
                        .bind(expected_version)
                        .bind(&key)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    // Retained ledger version is 1 for approve.
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_APPROVE,
                            record_type: "hr_payment_batches",
                            audit_stem: "people-payment-batch",
                            record_id: &result.id,
                            version: 1,
                            result: &result,
                            state: "approved",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_export<'a>(&'a self, commit: &ExportCommit<'a>) -> BatchFuture<'a, ExportResult> {
        let &ExportCommit {
            actor,
            batch,
            items,
            eligible_status,
            file_key,
            checksum,
            total_minor,
            key,
            now_ms,
        } = commit;
        let actor = actor.clone();
        let batch = batch.clone();
        let items = items.to_vec();
        let eligible_status = eligible_status.to_owned();
        let file_key = file_key.to_owned();
        let checksum = checksum.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(&actor, OP_EXPORT, &batch.id.clone(), "{}");
            let result = ExportResult {
                id: batch.id.clone(),
                status: "exported".to_owned(),
                file_key: file_key.clone(),
                checksum: checksum.clone(),
                item_count: items.len() as i64,
                total_minor,
                synthetic: true,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let batch = batch.clone();
                let items = items.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                let eligible_status = eligible_status.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<ExportResult>(&mut *connection, &key, &hash).await?
                    {
                        return Ok(prior);
                    }
                    let batch_id = batch.id.clone();
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_EXPORT_VERSION})"
                    )))
                    .bind(&batch_id)
                    .bind(&actor.company_id)
                    .bind(batch.version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(guard_fail(
                            "PAYMENT_BATCH_LOCKED",
                            "An independently approved payment batch is required before export.",
                        ));
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_EXPORT_ITEMS})"
                    )))
                    .bind(&batch_id)
                    .bind(&eligible_status)
                    .bind(items.len() as i64)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(guard_fail(
                            "PAYMENT_BATCH_LOCKED",
                            "An independently approved payment batch is required before export.",
                        ));
                    }
                    if batch.source_type == "payroll" {
                        for plan in &items {
                            let item = &plan.item;
                            let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                                "SELECT ({GUARD_EXPORT_ITEM})"
                            )))
                            .bind(&batch.source_id)
                            .bind(&plan.posted_id)
                            .bind(&item.id)
                            .bind(&batch_id)
                            .bind(&eligible_status)
                            .bind(&item.reference)
                            .bind(&item.person_id)
                            .bind(&item.payee_name)
                            .bind(item.amount_minor)
                            .bind(&item.currency)
                            .bind(plan.posted_net_minor)
                            .bind(&plan.posted_currency)
                            .bind(&plan.snapshot_json)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                            if !ok {
                                return Err(guard_fail(
                                    "PAYROLL_PAYEE_REVIEW_REQUIRED",
                                    "The payment instruction differs from the approved payroll identity or amount.",
                                ));
                            }
                        }
                        let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                            "SELECT ({GUARD_POSTED_RUN})"
                        )))
                        .bind(&batch.source_id)
                        .bind(&actor.company_id)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                        if !ok {
                            return Err(guard_fail(
                                "PAYROLL_PAYEE_REVIEW_REQUIRED",
                                "The payment instruction differs from the approved payroll identity or amount.",
                            ));
                        }
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_EXPORT_INSERT))
                        .bind(format!("payment-export-{key}"))
                        .bind(&actor.company_id)
                        .bind(&batch_id)
                        .bind(batch.version)
                        .bind(&result.file_key)
                        .bind(&result.checksum)
                        .bind(items.len() as i64)
                        .bind(total_minor)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_EXPORT_UPDATE))
                        .bind(&result.file_key)
                        .bind(&result.checksum)
                        .bind(now_ms)
                        .bind(now_ms)
                        .bind(&batch_id)
                        .bind(&actor.company_id)
                        .bind(batch.version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_EXPORT,
                            record_type: "hr_payment_batches",
                            audit_stem: "people-payment-batch",
                            record_id: &result.id,
                            version: batch.version + 1,
                            result: &result,
                            state: "exported",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_confirm<'a>(&'a self, commit: &ConfirmCommit<'a>) -> BatchFuture<'a, ConfirmResult> {
        let &ConfirmCommit {
            actor,
            batch,
            rows,
            plans,
            status,
            key,
            now_ms,
        } = commit;
        let actor = actor.clone();
        let batch = batch.clone();
        let rows = rows.to_vec();
        let plans = plans.to_vec();
        let status = status.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(&actor, OP_CONFIRM, &batch.id, &confirm_input_json(&rows));
            let confirmed = rows.iter().filter(|r| r.status == "confirmed").count() as i64;
            let failed = rows.iter().filter(|r| r.status == "failed").count() as i64;
            let result = ConfirmResult {
                id: batch.id.clone(),
                status: status.clone(),
                confirmed,
                failed,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let batch = batch.clone();
                let rows = rows.clone();
                let plans = plans.clone();
                let status = status.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<ConfirmResult>(&mut *connection, &key, &hash).await?
                    {
                        return Ok(prior);
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_PAYMENT_VERSION})"
                    )))
                    .bind(&batch.id)
                    .bind(&actor.company_id)
                    .bind(batch.version)
                    .bind(&batch.status)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(guard_fail(
                            "PAYMENT_BATCH_NOT_CONFIRMABLE",
                            "Export the payment batch first.",
                        ));
                    }
                    for (index, plan) in plans.iter().enumerate() {
                        let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                            "SELECT ({GUARD_BANK_STMT})"
                        )))
                        .bind(&plan.transaction_id)
                        .bind(&actor.company_id)
                        .bind(plan.bank_version)
                        .bind(&plan.bank_account_id)
                        .bind(&plan.currency)
                        .bind(-plan.amount_minor)
                        .bind(&plan.confirmation_ref)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                        if !ok {
                            return Err(guard_fail(
                                "BANK_EVIDENCE_MISMATCH",
                                "Match the bank account, exact debit, currency, reference, date and transaction version.",
                            ));
                        }
                        for stmt in &plan.journal.steps {
                            exec_stmt(&mut *connection, stmt).await?;
                        }
                        sqlx::query(sqlx::AssertSqlSafe(SQL_SETTLEMENT_INSERT))
                            .bind(format!("payroll-settlement-{key}-{index}"))
                            .bind(&actor.company_id)
                            .bind(&batch.id)
                            .bind(&plan.item_id)
                            .bind(&plan.transaction_id)
                            .bind(&plan.journal.journal_id)
                            .bind(&actor.user_id)
                            .bind(now_ms)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                        for stmt in &plan.bank_stmts {
                            exec_stmt(&mut *connection, stmt).await?;
                        }
                    }
                    for row in &rows {
                        let settled = row.status == "confirmed";
                        sqlx::query(sqlx::AssertSqlSafe(SQL_ITEM_UPDATE))
                            .bind(if settled { "settled" } else { "failed" })
                            .bind(row.confirmation_ref.as_deref())
                            .bind(if settled { Some(now_ms) } else { None })
                            .bind(&batch.id)
                            .bind(&row.reference)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_BATCH_UPDATE))
                        .bind(&status)
                        .bind(now_ms)
                        .bind(&batch.id)
                        .bind(&actor.company_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_CONFIRM,
                            record_type: "hr_payment_batches",
                            audit_stem: "people-payment-batch",
                            record_id: &result.id,
                            version: batch.version + 1,
                            result: &result,
                            state: &result.status.clone(),
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }
}

struct LedgerInsert<'a, T: serde::Serialize> {
    key: &'a str,
    operation: &'a str,
    record_type: &'a str,
    audit_stem: &'a str,
    record_id: &'a str,
    version: i64,
    result: &'a T,
    state: &'a str,
    hash: &'a str,
    now_ms: i64,
}

async fn insert_ledger<T: serde::Serialize>(
    connection: &mut sqlx::PgConnection,
    actor: &BatchActor,
    insert: &LedgerInsert<'_, T>,
) -> Result<(), TxError> {
    let &LedgerInsert {
        key,
        operation,
        record_type,
        audit_stem,
        record_id,
        version,
        result,
        state,
        hash,
        now_ms,
    } = insert;
    let authority = serde_json::json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "userId": actor.user_id,
    })
    .to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(hash)
    .bind(record_id)
    .bind(serde_json::to_string(result).map_err(|_| biz(unavailable()))?)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<serde_json::Value>(&authority).unwrap_or(serde_json::Value::Null),
        "id": record_id,
        "state": state,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(payload)
    .bind(now_ms)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_BATCH_INSERT.contains("hr_payment_batches"));
        assert!(SQL_FACTS_APPROVE.contains("decision_evidence"));
        assert!(GUARD_BATCH_REVIEW.contains("iam_same_person"));
        assert_eq!(ALL_STATEMENTS.len(), 33);
    }
}
