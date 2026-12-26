//! Ports and orchestration for the payment-batch writes
//! (`createPaymentBatch`, `preparePaymentRetry`,
//! `approvePaymentBatch`, `exportPaymentBatch`,
//! `confirmPaymentBatch`, `importSyntheticPaymentResults`).
//! Owner Pg reads and one-transaction staged commits live in
//! `postgres`; finance journal planning, the file store, the
//! production statutory fence and the finance owner statements
//! stay composition ports.

use super::domain::{
    ApproveBatchRow, ApproveResult, BankTxRow, BatchActor, ConfirmBatchRow, ConfirmItemRow,
    ConfirmPlan, ConfirmResult, ConfirmRow, CreateInput, CreateItemPlan, CreatePlan, CreateResult,
    ExportBatchRow, ExportItemPlan, ExportItemRow, ExportResult, InvoiceRow, JournalLine,
    JournalPlan, OP_APPROVE, OP_CONFIRM, OP_EXPORT, OP_RETRY, PayrollItemRow, PostedRow,
    RetryBatchRow, RetryResult, SourceRow, Stmt, confirm_input_json, create_input_json,
    decimal_to_minor, expected_version_json, export_csv, minor_to_decimal, payroll_net_cost_shares,
    require_permission, scope_required, sha256_hex,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeSet, future::Future, pin::Pin, sync::Arc};

pub type BatchFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (people-payroll + finance
/// payroll-owner read plans).
pub trait BatchReads: Send + Sync {
    fn duplicate_exists<'a>(
        &'a self,
        company_id: &'a str,
        source_type: &'a str,
        source_id: &'a str,
    ) -> BatchFuture<'a, bool>;
    fn payroll_source<'a>(
        &'a self,
        company_id: &'a str,
        source_id: &'a str,
    ) -> BatchFuture<'a, Option<SourceRow>>;
    fn posted_items<'a>(&'a self, source_id: &'a str) -> BatchFuture<'a, Vec<PostedRow>>;
    fn invoice<'a>(
        &'a self,
        company_id: &'a str,
        source_id: &'a str,
    ) -> BatchFuture<'a, Option<InvoiceRow>>;
    fn bank_account_exists<'a>(
        &'a self,
        bank_account_id: &'a str,
        company_id: &'a str,
        currency: &'a str,
    ) -> BatchFuture<'a, bool>;
    fn retry_batch<'a>(
        &'a self,
        company_id: &'a str,
        batch_id: &'a str,
    ) -> BatchFuture<'a, Option<RetryBatchRow>>;
    fn failed_count<'a>(&'a self, batch_id: &'a str) -> BatchFuture<'a, i64>;
    fn approve_batch<'a>(
        &'a self,
        company_id: &'a str,
        batch_id: &'a str,
    ) -> BatchFuture<'a, Option<ApproveBatchRow>>;
    fn export_batch<'a>(
        &'a self,
        company_id: &'a str,
        batch_id: &'a str,
    ) -> BatchFuture<'a, Option<ExportBatchRow>>;
    fn export_items<'a>(
        &'a self,
        batch_id: &'a str,
        eligible_status: &'a str,
    ) -> BatchFuture<'a, Vec<ExportItemRow>>;
    fn export_posted<'a>(
        &'a self,
        source_id: &'a str,
        reference: &'a str,
    ) -> BatchFuture<'a, Option<PostedRow>>;
    fn confirm_batch<'a>(
        &'a self,
        company_id: &'a str,
        batch_id: &'a str,
    ) -> BatchFuture<'a, Option<ConfirmBatchRow>>;
    fn confirm_items<'a>(&'a self, batch_id: &'a str) -> BatchFuture<'a, Vec<ConfirmItemRow>>;
    fn confirm_posting<'a>(
        &'a self,
        company_id: &'a str,
        source_id: &'a str,
    ) -> BatchFuture<'a, Option<super::domain::PostingRow>>;
    fn payables<'a>(&'a self, journal_id: &'a str) -> BatchFuture<'a, Vec<String>>;
    fn confirm_bank_account<'a>(
        &'a self,
        bank_account_id: &'a str,
        company_id: &'a str,
        chart_id: &'a str,
        currency: &'a str,
    ) -> BatchFuture<'a, bool>;
    fn bank_transaction<'a>(
        &'a self,
        company_id: &'a str,
        transaction_id: &'a str,
    ) -> BatchFuture<'a, Option<BankTxRow>>;
    fn confirm_periods<'a>(
        &'a self,
        company_id: &'a str,
        transaction_date: &'a str,
    ) -> BatchFuture<'a, Vec<String>>;
    fn confirm_payroll_item<'a>(
        &'a self,
        source_id: &'a str,
        engagement_id: Option<&'a str>,
        amount_minor: i64,
    ) -> BatchFuture<'a, Option<PayrollItemRow>>;
}

pub struct JournalPrepare<'a> {
    pub actor: &'a BatchActor,
    pub chart_id: &'a str,
    pub period_id: &'a str,
    pub entry_date: &'a str,
    pub currency: &'a str,
    pub memo: &'a str,
    pub source_type: &'a str,
    pub source_id: &'a str,
    pub lines: &'a [JournalLine],
    pub key: &'a str,
}

/// Finance journal port (`prepareJournal` planning; steps execute
/// inside the settlement transaction).
pub trait JournalPort: Send + Sync {
    fn prepare<'a>(&'a self, prepare: &JournalPrepare<'a>) -> BatchFuture<'a, JournalPlan>;
}

/// File-store port for batch export bytes (`files.put`).
pub trait FilePort: Send + Sync {
    fn put<'a>(
        &'a self,
        actor: &'a BatchActor,
        file_key: &'a str,
        content: &'a str,
        format_code: &'a str,
        checksum: &'a str,
    ) -> BatchFuture<'a, ()>;
}

/// Production statutory fence (`assertStatutoryRunReady` in
/// production only; the impl owns the environment gate exactly
/// as retained).
pub trait StatutoryPort: Send + Sync {
    fn assert_ready<'a>(&'a self, actor: &'a BatchActor, run_id: &'a str) -> BatchFuture<'a, ()>;
}

/// Finance owner statement port (invoice-version bump and
/// bank-transaction match native statements).
pub trait FinanceStmtPort: Send + Sync {
    fn invoice_version<'a>(
        &'a self,
        actor: &'a BatchActor,
        source_id: &'a str,
        now_ms: i64,
    ) -> BatchFuture<'a, Vec<Stmt>>;
    fn bank_match<'a>(
        &'a self,
        actor: &'a BatchActor,
        item_id: &'a str,
        transaction_id: &'a str,
        bank_version: i64,
    ) -> BatchFuture<'a, Vec<Stmt>>;
}

fn port_unavailable(what: &str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAYROLL_PAYMENT_BATCH_PORT_UNAVAILABLE",
        match what {
            "journal" => "The native payment-batch journal planner is unavailable.",
            "file" => "The native payment-batch file store is unavailable.",
            "statutory" => "The native payment-batch statutory fence is unavailable.",
            _ => "The native payment-batch finance statement binding is unavailable.",
        },
    )
}

pub struct FailClosedJournal;
impl JournalPort for FailClosedJournal {
    fn prepare<'a>(&'a self, _prepare: &JournalPrepare<'a>) -> BatchFuture<'a, JournalPlan> {
        Box::pin(async move { Err(port_unavailable("journal")) })
    }
}

pub struct FailClosedFile;
impl FilePort for FailClosedFile {
    fn put<'a>(
        &'a self,
        _a: &'a BatchActor,
        _k: &'a str,
        _c: &'a str,
        _f: &'a str,
        _s: &'a str,
    ) -> BatchFuture<'a, ()> {
        Box::pin(async move { Err(port_unavailable("file")) })
    }
}

pub struct FailClosedStatutory;
impl StatutoryPort for FailClosedStatutory {
    fn assert_ready<'a>(&'a self, _a: &'a BatchActor, _r: &'a str) -> BatchFuture<'a, ()> {
        Box::pin(async move { Err(port_unavailable("statutory")) })
    }
}

pub struct FailClosedFinanceStmts;
impl FinanceStmtPort for FailClosedFinanceStmts {
    fn invoice_version<'a>(
        &'a self,
        _a: &'a BatchActor,
        _s: &'a str,
        _n: i64,
    ) -> BatchFuture<'a, Vec<Stmt>> {
        Box::pin(async move { Err(port_unavailable("finance")) })
    }
    fn bank_match<'a>(
        &'a self,
        _a: &'a BatchActor,
        _i: &'a str,
        _t: &'a str,
        _v: i64,
    ) -> BatchFuture<'a, Vec<Stmt>> {
        Box::pin(async move { Err(port_unavailable("finance")) })
    }
}

pub struct ExportCommit<'a> {
    pub actor: &'a BatchActor,
    pub batch: &'a ExportBatchRow,
    pub items: &'a [ExportItemPlan],
    pub eligible_status: &'a str,
    pub file_key: &'a str,
    pub checksum: &'a str,
    pub total_minor: i64,
    pub key: &'a str,
    pub now_ms: i64,
}

pub struct ConfirmCommit<'a> {
    pub actor: &'a BatchActor,
    pub batch: &'a ConfirmBatchRow,
    pub rows: &'a [ConfirmRow],
    pub plans: &'a [ConfirmPlan],
    pub status: &'a str,
    pub key: &'a str,
    pub now_ms: i64,
}

/// Replay reads + one-transaction staged commits. Implemented by
/// `postgres::PgPaymentBatches`.
pub trait BatchUnit: Send + Sync {
    fn replay_create<'a>(
        &'a self,
        actor: &'a BatchActor,
        input_json: &'a str,
        key: &'a str,
    ) -> BatchFuture<'a, Option<CreateResult>>;
    fn replay_retry<'a>(&'a self, key: &'a str, hash: &str)
    -> BatchFuture<'a, Option<RetryResult>>;
    fn replay_approve<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> BatchFuture<'a, Option<ApproveResult>>;
    fn replay_export<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> BatchFuture<'a, Option<ExportResult>>;
    fn replay_confirm<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> BatchFuture<'a, Option<ConfirmResult>>;
    fn commit_create<'a>(
        &'a self,
        actor: &'a BatchActor,
        input: &'a CreateInput,
        plan: &'a CreatePlan,
        key: &'a str,
        now_ms: i64,
    ) -> BatchFuture<'a, CreateResult>;
    fn commit_retry<'a>(
        &'a self,
        actor: &'a BatchActor,
        batch_id: &'a str,
        expected_version: i64,
        retry_items: i64,
        key: &'a str,
        now_ms: i64,
    ) -> BatchFuture<'a, RetryResult>;
    fn commit_approve<'a>(
        &'a self,
        actor: &'a BatchActor,
        batch_id: &'a str,
        expected_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> BatchFuture<'a, ApproveResult>;
    fn commit_export<'a>(&'a self, commit: &ExportCommit<'a>) -> BatchFuture<'a, ExportResult>;
    fn commit_confirm<'a>(&'a self, commit: &ConfirmCommit<'a>) -> BatchFuture<'a, ConfirmResult>;
}

pub struct BatchPorts {
    pub reads: Arc<dyn BatchReads>,
    pub journal: Arc<dyn JournalPort>,
    pub files: Arc<dyn FilePort>,
    pub statutory: Arc<dyn StatutoryPort>,
    pub finance_stmts: Arc<dyn FinanceStmtPort>,
    pub unit: Arc<dyn BatchUnit>,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

pub fn key_invalid() -> BusinessError {
    err(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn not_found_batch() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PAYMENT_BATCH_NOT_FOUND",
        "Payment batch not found.",
    )
}

fn payee_of(snapshot_json: &str) -> Option<(String, String, Option<String>)> {
    let snapshot: Value = serde_json::from_str(snapshot_json).ok()?;
    let payee = snapshot.get("payee")?;
    let id = payee.get("id")?.as_str()?.to_owned();
    let legal = payee.get("legal_name")?.as_str()?.to_owned();
    let preferred = payee
        .get("preferred_name")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if id.is_empty() || legal.is_empty() {
        return None;
    }
    let engagement_person = snapshot
        .get("engagement")
        .and_then(|e| e.get("person_id"))
        .and_then(Value::as_str);
    if engagement_person != Some(id.as_str()) {
        return None;
    }
    Some((id, legal, preferred))
}

/// Retained create order: authorize, command replay, scope /
/// statutory / duplicate gates, source items, bank/total gates,
/// staged commit (+ legacy receipt inside the unit).
pub async fn create_batch(
    ports: &BatchPorts,
    actor: &BatchActor,
    input: &CreateInput,
    key: &str,
    now_ms: i64,
) -> Result<CreateResult, BusinessError> {
    require_permission(actor, "payroll.payment.prepare")?;
    let input_json = create_input_json(input);
    if let Some(prior) = ports.unit.replay_create(actor, &input_json, key).await? {
        return Ok(prior);
    }
    if input.source_type == "payroll" && !actor.has_company_scope() {
        return Err(scope_required(
            "Use a Company assignment to prepare payroll payment.",
        ));
    }
    if input.source_type == "payroll" {
        ports
            .statutory
            .assert_ready(actor, &input.source_id)
            .await?;
    }
    if ports
        .reads
        .duplicate_exists(&actor.company_id, &input.source_type, &input.source_id)
        .await?
    {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_BATCH_EXISTS",
            "An outstanding payment batch already exists for this obligation.",
        ));
    }
    let currency: String;
    let mut items: Vec<CreateItemPlan> = Vec::new();
    if input.source_type == "payroll" {
        let source = ports
            .reads
            .payroll_source(&actor.company_id, &input.source_id)
            .await?;
        match &source {
            Some(row) if row.status == "posted" => currency = row.currency.clone(),
            _ => {
                return Err(err(
                    FailureKind::Conflict,
                    "PAYROLL_NOT_POSTED",
                    "Payroll must be posted before payment export.",
                ));
            }
        }
        for posted in ports.reads.posted_items(&input.source_id).await? {
            let snapshot_json = posted.input_snapshot_json.clone().unwrap_or_default();
            let Some((person_id, legal_name, preferred_name)) = payee_of(&snapshot_json) else {
                return Err(err(
                    FailureKind::Conflict,
                    "PAYROLL_PAYEE_REVIEW_REQUIRED",
                    "The posted payroll item lacks an approved employee payment identity.",
                ));
            };
            items.push(CreateItemPlan {
                id: String::new(),
                posted_id: posted.id.clone(),
                engagement_id: posted.engagement_id.clone(),
                person_id: Some(person_id),
                reference: format!("PAY-{}-{}", input.source_id, posted.id),
                payee_name: preferred_name.unwrap_or(legal_name),
                amount_minor: posted.net_minor,
                currency: posted.currency.clone(),
                snapshot_json: Some(snapshot_json),
            });
        }
    } else if input.source_type == "expense" {
        return Err(err(
            FailureKind::Conflict,
            "EXPENSE_PAYABLE_REQUIRED",
            "Record reimbursement against the posted expense payable.",
        ));
    } else {
        let invoice = ports
            .reads
            .invoice(&actor.company_id, &input.source_id)
            .await?;
        let Some(invoice) = invoice.filter(|row| row.status == "posted") else {
            return Err(err(
                FailureKind::Conflict,
                "CONTRACTOR_INVOICE_NOT_POSTED",
                "A posted contractor payable is required before payment export.",
            ));
        };
        currency = invoice.currency.clone();
        items.push(CreateItemPlan {
            id: String::new(),
            posted_id: String::new(),
            engagement_id: None,
            person_id: None,
            reference: format!("PAY-{}-{}", input.source_id, invoice.id),
            payee_name: invoice.legal_name.clone(),
            amount_minor: invoice.total_minor,
            currency: invoice.currency.clone(),
            snapshot_json: None,
        });
    }
    if items.is_empty() {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_ITEMS_EMPTY",
            "There are no approved payable items to export.",
        ));
    }
    if input.source_type == "payroll"
        && let Some(bank_account_id) = &input.bank_account_id
        && !ports
            .reads
            .bank_account_exists(bank_account_id, &actor.company_id, &currency)
            .await?
    {
        return Err(err(
            FailureKind::InvalidInput,
            "BANK_ACCOUNT_INVALID",
            "Select an active bank asset account in the payroll currency.",
        ));
    }
    let total_minor: i64 = items.iter().map(|item| item.amount_minor).sum();
    if total_minor <= 0 {
        return Err(err(
            FailureKind::InvalidInput,
            "PAYMENT_TOTAL_INVALID",
            "Payment amount must be greater than zero.",
        ));
    }
    for item in &mut items {
        item.id = format!("payitem-{}", uuid::Uuid::new_v4());
    }
    let finance_stmts = if input.source_type == "contractor" {
        ports
            .finance_stmts
            .invoice_version(actor, &input.source_id, now_ms)
            .await?
    } else {
        Vec::new()
    };
    let plan = CreatePlan {
        batch_id: format!("payment-{}", uuid::Uuid::new_v4()),
        currency,
        total_minor,
        items,
        finance_stmts,
    };
    ports
        .unit
        .commit_create(actor, input, &plan, key, now_ms)
        .await
}

/// Retained retry order: authorize, scope, replay, batch gate,
/// statutory fence, failed-count gate, staged commit.
pub async fn retry_batch(
    ports: &BatchPorts,
    actor: &BatchActor,
    batch_id: &str,
    expected_version: i64,
    key: &str,
    now_ms: i64,
) -> Result<RetryResult, BusinessError> {
    require_permission(actor, "payroll.payment.prepare")?;
    if !actor.has_company_scope() {
        return Err(scope_required(
            "Use a Company assignment to retry payroll payments.",
        ));
    }
    let hash = super::domain::request_hash(
        actor,
        OP_RETRY,
        batch_id,
        &expected_version_json(expected_version),
    );
    if let Some(prior) = ports.unit.replay_retry(key, &hash).await? {
        return Ok(prior);
    }
    let batch = ports
        .reads
        .retry_batch(&actor.company_id, batch_id)
        .await?
        .ok_or_else(not_found_batch)?;
    if batch.source_type != "payroll"
        || batch.status != "partially_settled"
        || batch.version != expected_version
    {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_RETRY_NOT_READY",
            "Refresh the partially settled payroll batch before preparing a retry.",
        ));
    }
    ports
        .statutory
        .assert_ready(actor, &batch.source_id)
        .await?;
    let failed = ports.reads.failed_count(batch_id).await?;
    if failed == 0 {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_RETRY_NOT_READY",
            "Record at least one bank rejection before preparing a retry.",
        ));
    }
    ports
        .unit
        .commit_retry(actor, batch_id, expected_version, failed, key, now_ms)
        .await
}

/// Retained approve order: authorize, replay, batch read, scope,
/// self-review, status/version gates, staged commit.
pub async fn approve_batch(
    ports: &BatchPorts,
    actor: &BatchActor,
    batch_id: &str,
    expected_version: i64,
    key: &str,
    now_ms: i64,
) -> Result<ApproveResult, BusinessError> {
    require_permission(actor, "finance.pay")?;
    let hash = super::domain::request_hash(
        actor,
        OP_APPROVE,
        batch_id,
        &expected_version_json(expected_version),
    );
    if let Some(prior) = ports.unit.replay_approve(key, &hash).await? {
        return Ok(prior);
    }
    let batch = ports
        .reads
        .approve_batch(&actor.company_id, batch_id)
        .await?
        .ok_or_else(not_found_batch)?;
    if batch.source_type == "payroll" && !actor.has_company_scope() {
        return Err(scope_required(
            "Use a Company assignment to approve payroll payment.",
        ));
    }
    let creator = batch
        .retry_requested_by
        .as_deref()
        .unwrap_or(&batch.created_by);
    if actor.same_person(creator) {
        return Err(err(
            FailureKind::Conflict,
            "SELF_REVIEW_FORBIDDEN",
            "A different person must approve the payment batch.",
        ));
    }
    if batch.status != "draft" || batch.version != expected_version {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_BATCH_NOT_APPROVABLE",
            "Refresh the payment batch before approving it.",
        ));
    }
    ports
        .unit
        .commit_approve(actor, batch_id, expected_version, key, now_ms)
        .await
}

/// Retained export order: authorize, replay, batch read, scope,
/// statutory fence, status gate, eligible items, posted-payee
/// recheck, CSV + file put, staged commit. `holding_slug` is the
/// path slug (the retained file key uses `actor.holdingId`).
pub async fn export_batch(
    ports: &BatchPorts,
    actor: &BatchActor,
    batch_id: &str,
    holding_slug: &str,
    key: &str,
    now_ms: i64,
) -> Result<ExportResult, BusinessError> {
    require_permission(actor, "payroll.payment.execute")?;
    let hash = super::domain::request_hash(actor, OP_EXPORT, batch_id, "{}");
    if let Some(prior) = ports.unit.replay_export(key, &hash).await? {
        return Ok(prior);
    }
    let batch = ports
        .reads
        .export_batch(&actor.company_id, batch_id)
        .await?
        .ok_or_else(not_found_batch)?;
    if batch.source_type == "payroll" && !actor.has_company_scope() {
        return Err(scope_required(
            "Use a Company assignment to export payroll payment.",
        ));
    }
    if batch.source_type == "payroll" {
        ports
            .statutory
            .assert_ready(actor, &batch.source_id)
            .await?;
    }
    if batch.status != "approved" {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_BATCH_LOCKED",
            "An independently approved payment batch is required before export.",
        ));
    }
    let eligible_status = if batch.retry_requested_by.is_some() {
        "failed"
    } else {
        "outstanding"
    };
    let items = ports.reads.export_items(batch_id, eligible_status).await?;
    if items.is_empty() {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_ITEMS_EMPTY",
            "No outstanding payment instructions remain.",
        ));
    }
    let mut plans: Vec<ExportItemPlan> = Vec::with_capacity(items.len());
    if batch.source_type == "payroll" {
        for item in &items {
            let posted = ports
                .reads
                .export_posted(&batch.source_id, &item.reference)
                .await?
                .ok_or_else(|| {
                    err(
                        FailureKind::Conflict,
                        "PAYROLL_PAYEE_REVIEW_REQUIRED",
                        "The payment instruction no longer matches a posted payroll item.",
                    )
                })?;
            let snapshot_json = posted.input_snapshot_json.clone().unwrap_or_default();
            let payee_ok = payee_of(&snapshot_json).is_some_and(|(pid, legal, preferred)| {
                item.person_id.as_deref() == Some(pid.as_str())
                    && item.payee_name == preferred.unwrap_or(legal)
            });
            if !payee_ok
                || item.amount_minor != posted.net_minor
                || item.currency != posted.currency
            {
                return Err(err(
                    FailureKind::Conflict,
                    "PAYROLL_PAYEE_REVIEW_REQUIRED",
                    "The payment instruction differs from the approved payroll identity or amount.",
                ));
            }
            plans.push(ExportItemPlan {
                item: item.clone(),
                posted_id: posted.id.clone(),
                posted_net_minor: posted.net_minor,
                posted_currency: posted.currency.clone(),
                snapshot_json,
            });
        }
    } else {
        for item in &items {
            plans.push(ExportItemPlan {
                item: item.clone(),
                posted_id: String::new(),
                posted_net_minor: 0,
                posted_currency: String::new(),
                snapshot_json: String::new(),
            });
        }
    }
    let total_minor: i64 = items.iter().map(|item| item.amount_minor).sum();
    if total_minor <= 0 {
        return Err(err(
            FailureKind::InvalidInput,
            "PAYMENT_TOTAL_INVALID",
            "Export amount is invalid.",
        ));
    }
    let csv = export_csv(&items);
    let file_key = format!(
        "{holding_slug}/people/payments/{batch_id}/attempt-{}.csv",
        batch.version
    );
    let checksum = sha256_hex(&csv);
    ports
        .files
        .put(actor, &file_key, &csv, &batch.format_code, &checksum)
        .await?;
    ports
        .unit
        .commit_export(&ExportCommit {
            actor,
            batch: &batch,
            items: &plans,
            eligible_status,
            file_key: &file_key,
            checksum: &checksum,
            total_minor,
            key,
            now_ms,
        })
        .await
}

/// Retained confirm order (see slice domain notes): authorize +
/// scope, replay, batch/status gates, item gates, per-row bank
/// evidence + journal planning (payroll only), staged commit.
pub async fn confirm_batch(
    ports: &BatchPorts,
    actor: &BatchActor,
    batch_id: &str,
    rows: &[ConfirmRow],
    key: &str,
    now_ms: i64,
) -> Result<ConfirmResult, BusinessError> {
    require_permission(actor, "finance.pay")?;
    if !actor.has_company_scope() {
        return Err(scope_required(
            "Use a Company finance assignment to confirm payroll payments.",
        ));
    }
    let hash = super::domain::request_hash(actor, OP_CONFIRM, batch_id, &confirm_input_json(rows));
    if let Some(prior) = ports.unit.replay_confirm(key, &hash).await? {
        return Ok(prior);
    }
    let batch = ports
        .reads
        .confirm_batch(&actor.company_id, batch_id)
        .await?
        .ok_or_else(not_found_batch)?;
    if batch.source_type == "payroll" {
        ports
            .statutory
            .assert_ready(actor, &batch.source_id)
            .await?;
    }
    if !matches!(batch.status.as_str(), "exported" | "partially_settled") {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_BATCH_NOT_CONFIRMABLE",
            "Export the payment batch first.",
        ));
    }
    let items = ports.reads.confirm_items(batch_id).await?;
    let unique_refs: BTreeSet<&str> = rows.iter().map(|row| row.reference.as_str()).collect();
    let rows_valid = unique_refs.len() == rows.len()
        && rows.iter().all(|row| {
            items.iter().any(|item| {
                item.reference == row.reference
                    && matches!(item.status.as_str(), "outstanding" | "failed")
            })
        });
    if !rows_valid {
        return Err(err(
            FailureKind::Conflict,
            "PAYMENT_ITEMS_CHANGED",
            "Review the current outstanding payment items.",
        ));
    }
    let remaining = items
        .iter()
        .filter(|item| {
            item.status != "settled"
                && !rows
                    .iter()
                    .any(|row| row.reference == item.reference && row.status == "confirmed")
        })
        .count();
    let status = if remaining > 0 {
        "partially_settled"
    } else {
        "settled"
    };
    let mut plans: Vec<ConfirmPlan> = Vec::new();
    if batch.source_type == "payroll" {
        let confirmed: Vec<&ConfirmRow> = rows
            .iter()
            .filter(|row| row.status == "confirmed")
            .collect();
        if !confirmed.is_empty() && batch.bank_account_id.is_none() {
            return Err(err(
                FailureKind::InvalidInput,
                "PAYROLL_BANK_ACCOUNT_REQUIRED",
                "Select the bank ledger account before confirming payroll payments.",
            ));
        }
        let posting = ports
            .reads
            .confirm_posting(&actor.company_id, &batch.source_id)
            .await?
            .ok_or_else(|| {
                err(
                    FailureKind::Conflict,
                    "PAYROLL_POSTING_MISSING",
                    "A posted payroll accrual is required before bank settlement.",
                )
            })?;
        let payables = ports.reads.payables(&posting.journal_id).await?;
        if payables.len() != 1 {
            return Err(err(
                FailureKind::Conflict,
                "PAYROLL_PAYABLE_MAPPING_MISSING",
                "The posted payroll journal needs one net-payable control account.",
            ));
        }
        let bank_account_id = batch.bank_account_id.clone().unwrap_or_default();
        if !confirmed.is_empty() {
            let bank_ok = ports
                .reads
                .confirm_bank_account(
                    &bank_account_id,
                    &actor.company_id,
                    &posting.chart_id,
                    &batch.currency,
                )
                .await?;
            if !bank_ok {
                return Err(err(
                    FailureKind::InvalidInput,
                    "BANK_ACCOUNT_INVALID",
                    "The bank ledger account must be active in the payroll chart and currency.",
                ));
            }
        }
        let unique_tx: BTreeSet<Option<&str>> = confirmed
            .iter()
            .map(|row| row.bank_transaction_id.as_deref())
            .collect();
        if unique_tx.len() != confirmed.len() {
            return Err(err(
                FailureKind::Conflict,
                "BANK_EVIDENCE_REUSED",
                "Each confirmed employee payment needs its own bank transaction.",
            ));
        }
        for (index, row) in confirmed.iter().enumerate() {
            let (Some(tx_id), Some(bank_version), Some(confirmation_ref)) = (
                row.bank_transaction_id.as_ref(),
                row.bank_version,
                row.confirmation_ref.as_ref(),
            ) else {
                return Err(err(
                    FailureKind::InvalidInput,
                    "BANK_EVIDENCE_REQUIRED",
                    "Provide the exact bank transaction, version and reference for each confirmed payment.",
                ));
            };
            let item = items
                .iter()
                .find(|candidate| candidate.reference == row.reference)
                .ok_or_else(|| {
                    err(
                        FailureKind::Conflict,
                        "PAYMENT_ITEMS_CHANGED",
                        "Review the current outstanding payment items.",
                    )
                })?;
            let transaction = ports
                .reads
                .bank_transaction(&actor.company_id, tx_id)
                .await?;
            let mismatch = |transaction: &BankTxRow| {
                transaction.version != bank_version
                    || !matches!(transaction.match_status.as_str(), "unmatched" | "proposed")
                    || transaction.bank_account != bank_account_id
                    || transaction.currency != batch.currency
                    || transaction.amount_minor != -item.amount_minor
                    || transaction.external_id != *confirmation_ref
                    || transaction.transaction_date < posting.pay_date
            };
            let Some(transaction) = transaction.filter(|row| !mismatch(row)) else {
                return Err(err(
                    FailureKind::InvalidInput,
                    "BANK_EVIDENCE_MISMATCH",
                    "Match the bank account, exact debit, currency, reference, date and transaction version.",
                ));
            };
            let periods = ports
                .reads
                .confirm_periods(&actor.company_id, &transaction.transaction_date)
                .await?;
            if periods.len() != 1 {
                return Err(err(
                    FailureKind::Conflict,
                    "PAYROLL_SETTLEMENT_PERIOD_REQUIRED",
                    "One open accounting period must contain the bank transaction date.",
                ));
            }
            let payroll_item = ports
                .reads
                .confirm_payroll_item(
                    &batch.source_id,
                    item.engagement_id.as_deref(),
                    item.amount_minor,
                )
                .await?
                .ok_or_else(|| {
                    err(
                        FailureKind::Conflict,
                        "PAYROLL_PAYMENT_ITEM_CHANGED",
                        "The payable amount no longer matches the posted payroll item.",
                    )
                })?;
            let shares = payroll_net_cost_shares(&payroll_item)?;
            let mut lines: Vec<JournalLine> = shares
                .iter()
                .map(|share| JournalLine {
                    account_id: payables[0].clone(),
                    debit: minor_to_decimal(share.amount_minor),
                    credit: "0".to_owned(),
                    description: "Net payroll payable settled".to_owned(),
                    dimensions: share.dimensions.clone(),
                })
                .collect();
            let allocated: i64 = lines
                .iter()
                .map(|line| decimal_to_minor(&line.debit).unwrap_or(0))
                .sum();
            if allocated != item.amount_minor {
                return Err(err(
                    FailureKind::Conflict,
                    "PAYROLL_COST_ALLOCATION_INVALID",
                    "The payable cost-unit allocation does not match the confirmed bank debit.",
                ));
            }
            lines.push(JournalLine {
                account_id: bank_account_id.clone(),
                debit: "0".to_owned(),
                credit: minor_to_decimal(item.amount_minor),
                description: "Confirmed payroll bank debit".to_owned(),
                dimensions: Default::default(),
            });
            let memo = format!("Payroll payment {} · {}", item.reference, confirmation_ref);
            let journal_key = format!("{key}-settlement-{index}");
            let journal = ports
                .journal
                .prepare(&JournalPrepare {
                    actor,
                    chart_id: &posting.chart_id,
                    period_id: &periods[0],
                    entry_date: &transaction.transaction_date,
                    currency: &batch.currency,
                    memo: &memo,
                    source_type: "payroll_payment",
                    source_id: &item.id,
                    lines: &lines,
                    key: &journal_key,
                })
                .await?;
            let bank_stmts = ports
                .finance_stmts
                .bank_match(actor, &item.id, tx_id, bank_version)
                .await?;
            plans.push(ConfirmPlan {
                item_id: item.id.clone(),
                transaction_id: tx_id.clone(),
                bank_version,
                bank_account_id: bank_account_id.clone(),
                currency: batch.currency.clone(),
                amount_minor: item.amount_minor,
                confirmation_ref: confirmation_ref.clone(),
                journal,
                bank_stmts,
            });
        }
    }
    ports
        .unit
        .commit_confirm(&ConfirmCommit {
            actor,
            batch: &batch,
            rows,
            plans: &plans,
            status,
            key,
            now_ms,
        })
        .await
}

/// Retained import order: CSV parse first, then confirm.
pub async fn import_results(
    ports: &BatchPorts,
    actor: &BatchActor,
    batch_id: &str,
    rows: &[ConfirmRow],
    key: &str,
    now_ms: i64,
) -> Result<ConfirmResult, BusinessError> {
    confirm_batch(ports, actor, batch_id, rows, key, now_ms).await
}
