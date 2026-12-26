use super::BillingFuture;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde::{Deserialize, Serialize};

pub const MAX_DRAIN_JOBS: u32 = 25;
pub const IDEMPOTENCY_WINDOW_MILLIS: i64 = 23 * 3_600_000;
pub const ATTENTION_ATTEMPTS: i64 = 5;
pub const MAX_RETRY_DELAY_MILLIS: i64 = 3_600_000;
pub const BASE_RETRY_DELAY_MILLIS: i64 = 30_000;

pub const EXPIRED_CODE: &str = "IDEMPOTENCY_WINDOW_EXPIRED";
pub const PROGRESS_INVALID_CODE: &str = "BILLING_JOB_PROGRESS_INVALID";
pub const KIND_UNSUPPORTED_CODE: &str = "BILLING_JOB_KIND_UNSUPPORTED";
pub const PROCESSOR_UNAVAILABLE_CODE: &str = "BILLING_JOB_PROCESSOR_UNAVAILABLE";
pub const SCOPE_INVALID_CODE: &str = "BILLING_JOB_SCOPE_INVALID";
pub const RECONCILIATION_REQUIRED_CODE: &str = "BILLING_JOB_RECONCILIATION_REQUIRED";
pub const TEST_OBJECT_REQUIRED_CODE: &str = "TEST_STRIPE_OBJECT_REQUIRED";
pub const TOTAL_MISMATCH_CODE: &str = "STRIPE_TOTAL_MISMATCH";
pub const PAID_IMMUTABLE_CODE: &str = "PAID_INVOICE_IMMUTABLE";
pub const FALLBACK_CODE: &str = "STRIPE_RETRY_REQUIRED";
pub const EVENT_RECONCILIATION_CODE: &str = "STRIPE_RECONCILIATION_REQUIRED";
pub const STALE_MIRROR_MILLIS: i64 = 300_000;
pub const PAID_TARGET_MIRROR_MILLIS: i64 = 6 * 3_600_000;
pub const EVENT_RETRY_MILLIS: i64 = 60_000;

const TERMINAL_CODES: [&str; 10] = [
    EXPIRED_CODE,
    PROGRESS_INVALID_CODE,
    KIND_UNSUPPORTED_CODE,
    SCOPE_INVALID_CODE,
    RECONCILIATION_REQUIRED_CODE,
    TOTAL_MISMATCH_CODE,
    PAID_IMMUTABLE_CODE,
    "SANDBOX_REQUIRED",
    "STRIPE_AUTHENTICATION_REQUIRED",
    "STRIPE_PERMISSION_REQUIRED",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BillingJobFacts {
    pub id: String,
    pub holding_id: String,
    pub invoice_id: String,
    pub kind: String,
    pub progress_json: String,
    pub attempts: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct JobProgress {
    pub created: bool,
    pub items: u32,
    pub finalized: bool,
    pub sent: bool,
    pub operation_at: Option<i64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DrainOutcome {
    pub claimed: u32,
    pub completed: u32,
    pub rescheduled: u32,
    pub attention: u32,
    pub events_applied: u32,
    pub events_rescheduled: u32,
    pub mirrored: u32,
    pub skipped_locked: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BillingEventFacts {
    pub id: String,
    pub payload_json: String,
    pub attempts: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct MaskedCard {
    pub id: String,
    pub brand: String,
    pub last4: String,
    pub exp_month: i64,
    pub exp_year: i64,
    #[serde(skip)]
    pub test_object: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SetupIntentSnapshot {
    pub customer_id: Option<String>,
    pub status: String,
    pub payment_method_id: Option<String>,
    pub test_object: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CurrentCardFacts {
    pub customer_id: Option<String>,
    pub card_json: Option<String>,
}

fn holding_required() -> BusinessError {
    BusinessError::invalid(
        "BILLING_JOB_HOLDING_REQUIRED",
        "Billing job Holding is required.",
    )
}

fn progress_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        PROGRESS_INVALID_CODE,
        "Billing job progress is invalid.",
    )
}

fn processor_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        PROCESSOR_UNAVAILABLE_CODE,
        "Billing job processor is unavailable.",
    )
}

pub fn progress_json(progress: &JobProgress) -> Result<String, BusinessError> {
    serde_json::to_string(progress).map_err(|_| progress_invalid())
}

pub fn parse_progress(raw: &str) -> Result<JobProgress, BusinessError> {
    serde_json::from_str(raw).map_err(|_| progress_invalid())
}

pub fn window_expired(progress: &JobProgress, now: TimestampMillis) -> bool {
    progress
        .operation_at
        .is_some_and(|at| now.get().saturating_sub(at) > IDEMPOTENCY_WINDOW_MILLIS)
}

pub fn invoice_key(invoice_id: &str) -> String {
    format!("erpx-invoice-{invoice_id}")
}

pub fn line_key(invoice_id: &str, index: u32) -> String {
    format!("{}-line-{index}", invoice_key(invoice_id))
}

pub fn configure_key(invoice_id: &str, mode: &str) -> String {
    format!("erpx-configure-{invoice_id}-{mode}")
}

pub fn finalize_key(invoice_id: &str) -> String {
    format!("erpx-finalize-{invoice_id}")
}

pub fn collect_key(invoice_id: &str) -> String {
    format!("erpx-collect-{invoice_id}")
}

pub fn send_key(invoice_id: &str) -> String {
    format!("erpx-send-{invoice_id}")
}

pub fn void_key(invoice_id: &str) -> String {
    format!("erpx-void-{invoice_id}")
}

pub fn manual_key(job_id: &str) -> String {
    format!("erpx-manual-{job_id}")
}

pub fn retry_code(raw: &str) -> String {
    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
        raw.to_owned()
    } else {
        FALLBACK_CODE.to_owned()
    }
}

pub fn retry_at(now: TimestampMillis, attempts: i64) -> TimestampMillis {
    let shift = attempts.clamp(0, 20) as u32;
    let delay = BASE_RETRY_DELAY_MILLIS
        .checked_shl(shift)
        .unwrap_or(i64::MAX)
        .min(MAX_RETRY_DELAY_MILLIS);
    TimestampMillis::new(now.get().saturating_add(delay))
}

pub fn reschedule_state(attempts: i64, code: &str) -> &'static str {
    if attempts >= ATTENTION_ATTEMPTS || TERMINAL_CODES.contains(&code) {
        "attention"
    } else {
        "pending"
    }
}

pub fn known_kind(kind: &str) -> bool {
    matches!(kind, "issue" | "void" | "manual")
}

pub fn masked_card_json(card: &MaskedCard) -> Result<String, BusinessError> {
    serde_json::to_string(card).map_err(|_| {
        unavailable(
            "BILLING_JOB_CARD_INVALID",
            "Billing card facts are invalid.",
        )
    })
}

struct ParsedEvent {
    event_type: String,
    object_id: String,
    invoice_ref: Option<String>,
}

fn event_invalid() -> BusinessError {
    unavailable(
        EVENT_RECONCILIATION_CODE,
        "Stripe event payload is invalid.",
    )
}

fn parse_event(raw: &str) -> Result<ParsedEvent, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(raw).map_err(|_| event_invalid())?;
    let event_type = value
        .get("type")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(event_invalid)?
        .to_owned();
    let object = value
        .get("data")
        .and_then(|data| data.get("object"))
        .ok_or_else(event_invalid)?;
    let object_id = object
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(event_invalid)?
        .to_owned();
    let invoice_ref = object
        .get("invoice")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Ok(ParsedEvent {
        event_type,
        object_id,
        invoice_ref,
    })
}

pub trait BillingJobRepository: Send {
    type Error: From<BusinessError> + Send;

    fn try_lock<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn unlock<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error>;
    fn pending_jobs<'a>(
        &'a mut self,
        holding_id: &'a str,
        now: TimestampMillis,
        limit: u32,
    ) -> BillingFuture<'a, Vec<BillingJobFacts>, Self::Error>;
    fn retain_progress<'a>(
        &'a mut self,
        job_id: &'a str,
        progress_json: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn complete_job<'a>(
        &'a mut self,
        job_id: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn reschedule_job<'a>(
        &'a mut self,
        job_id: &'a str,
        state: &'a str,
        next_at: TimestampMillis,
        code: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn advance<'a>(
        &'a mut self,
        holding_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error> {
        let _ = (holding_id, now);
        Box::pin(async move { Err(Self::Error::from(processor_unavailable())) })
    }
    fn pending_events<'a>(
        &'a mut self,
        holding_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, Vec<BillingEventFacts>, Self::Error> {
        let _ = (holding_id, now);
        Box::pin(async move { Err(Self::Error::from(processor_unavailable())) })
    }
    fn event_invoice_ids<'a>(
        &'a mut self,
        holding_id: &'a str,
        stripe_invoice_id: Option<&'a str>,
    ) -> BillingFuture<'a, Vec<String>, Self::Error> {
        let _ = (holding_id, stripe_invoice_id);
        Box::pin(async move { Err(Self::Error::from(processor_unavailable())) })
    }
    fn apply_event<'a>(
        &'a mut self,
        event_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error> {
        let _ = (event_id, now);
        Box::pin(async move { Err(Self::Error::from(processor_unavailable())) })
    }
    fn reschedule_event<'a>(
        &'a mut self,
        event_id: &'a str,
        next_at: TimestampMillis,
        code: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        let _ = (event_id, next_at, code);
        Box::pin(async move { Err(Self::Error::from(processor_unavailable())) })
    }
    fn stale_invoice_ids<'a>(
        &'a mut self,
        holding_id: &'a str,
        before: TimestampMillis,
    ) -> BillingFuture<'a, Vec<String>, Self::Error> {
        let _ = (holding_id, before);
        Box::pin(async move { Err(Self::Error::from(processor_unavailable())) })
    }
    fn paid_target_invoice_ids<'a>(
        &'a mut self,
        holding_id: &'a str,
        before: TimestampMillis,
    ) -> BillingFuture<'a, Vec<String>, Self::Error> {
        let _ = (holding_id, before);
        Box::pin(async move { Err(Self::Error::from(processor_unavailable())) })
    }
}

pub trait BillingJobProcessor: Send + Sync {
    fn process<'a>(
        &'a self,
        job: &'a BillingJobFacts,
        progress: &'a JobProgress,
        now: TimestampMillis,
    ) -> BillingFuture<'a, JobProgress, BusinessError>;
    fn mirror_invoice_by_id<'a>(
        &'a self,
        holding_id: &'a str,
        invoice_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), BusinessError> {
        let _ = (holding_id, invoice_id, now);
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn process_setup_intent<'a>(
        &'a self,
        holding_id: &'a str,
        setup_id: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let _ = (holding_id, setup_id);
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn apply_subscription_event<'a>(
        &'a self,
        payload_json: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let _ = payload_json;
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn sync_current_card<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let _ = holding_id;
        Box::pin(async move { Err(processor_unavailable()) })
    }
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn reconciliation_required() -> BusinessError {
    unavailable(
        RECONCILIATION_REQUIRED_CODE,
        "Billing job provider outcome must be reconciled before retry.",
    )
}

fn expired_error() -> BusinessError {
    unavailable(EXPIRED_CODE, "Billing job idempotency window expired.")
}

fn facts_invalid() -> BusinessError {
    unavailable(
        "BILLING_JOB_FACTS_INVALID",
        "Billing job invoice or account facts are missing or mismatched.",
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobInvoiceLine {
    pub description: String,
    pub amount_satang: i64,
    pub service_start: i64,
    pub service_end: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobInvoiceFacts {
    pub id: String,
    pub holding_id: String,
    pub period_id: String,
    pub local_status: String,
    pub stripe_id: Option<String>,
    pub payment_mode: String,
    pub rating_model: String,
    pub total_satang: i64,
    pub lines: Vec<JobInvoiceLine>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobAccountFacts {
    pub holding_id: String,
    pub customer_id: Option<String>,
    pub payment_mode: String,
    pub consent_at: Option<i64>,
    pub has_card: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderInvoiceSnapshot {
    pub id: String,
    pub status: String,
    pub total_satang: Option<i64>,
    pub test_object: bool,
    pub collection_method: Option<String>,
    pub auto_advance: Option<bool>,
    pub hosted_invoice_url: Option<String>,
    pub invoice_pdf: Option<String>,
    pub due_at: Option<i64>,
    pub payment_intent_status: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateProviderInvoice {
    pub customer_id: String,
    pub invoice_id: String,
    pub holding_id: String,
    pub collection_method: String,
    pub days_until_due: Option<i64>,
    pub payment_method_types: Vec<String>,
    pub description: String,
    pub key: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AddProviderLine {
    pub customer_id: String,
    pub invoice_id: String,
    pub stripe_invoice_id: String,
    pub amount_satang: i64,
    pub description: String,
    pub service_start: i64,
    pub service_end: i64,
    pub key: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MirrorInvoiceFacts {
    pub invoice_id: String,
    pub stripe_id: String,
    pub previous_status: String,
    pub status: String,
    pub rating_model: String,
    pub hosted_invoice_url: Option<String>,
    pub invoice_pdf: Option<String>,
    pub due_at: Option<i64>,
    pub payment_intent_status: Option<String>,
    pub now: TimestampMillis,
    pub projection_enabled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProviderFault {
    Rejected(BusinessError),
    Unknown,
}

impl From<BusinessError> for ProviderFault {
    fn from(error: BusinessError) -> Self {
        Self::Rejected(error)
    }
}

fn map_fault(fault: ProviderFault) -> BusinessError {
    match fault {
        ProviderFault::Rejected(error) => error,
        ProviderFault::Unknown => reconciliation_required(),
    }
}

pub trait BillingJobProviderPort: Send + Sync {
    fn create_invoice<'a>(
        &'a self,
        request: &'a CreateProviderInvoice,
    ) -> BillingFuture<'a, ProviderInvoiceSnapshot, ProviderFault>;
    fn add_line<'a>(
        &'a self,
        request: &'a AddProviderLine,
    ) -> BillingFuture<'a, (), ProviderFault>;
    fn get_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
    ) -> BillingFuture<'a, ProviderInvoiceSnapshot, ProviderFault>;
    fn configure_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        collection_method: &'a str,
        days_until_due: Option<i64>,
        payment_method_types: &'a [String],
        key: &'a str,
    ) -> BillingFuture<'a, (), ProviderFault>;
    fn finalize_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), ProviderFault>;
    fn advance_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), ProviderFault>;
    fn send_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), ProviderFault>;
    fn void_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), ProviderFault>;
    fn pause_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), ProviderFault>;
    fn find_invoice_by_metadata<'a>(
        &'a self,
        invoice_id: &'a str,
        holding_id: &'a str,
    ) -> BillingFuture<'a, Option<ProviderInvoiceSnapshot>, ProviderFault>;
    fn invoice_line_recorded<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, bool, ProviderFault>;
    fn invoice_sent<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, bool, ProviderFault>;
    fn setup_intent<'a>(
        &'a self,
        setup_id: &'a str,
    ) -> BillingFuture<'a, SetupIntentSnapshot, ProviderFault> {
        let _ = setup_id;
        Box::pin(async move { Err(ProviderFault::Unknown) })
    }
    fn payment_method_card<'a>(
        &'a self,
        payment_method_id: &'a str,
    ) -> BillingFuture<'a, Option<MaskedCard>, ProviderFault> {
        let _ = payment_method_id;
        Box::pin(async move { Err(ProviderFault::Unknown) })
    }
    fn customer_default_card<'a>(
        &'a self,
        customer_id: &'a str,
    ) -> BillingFuture<'a, Option<MaskedCard>, ProviderFault> {
        let _ = customer_id;
        Box::pin(async move { Err(ProviderFault::Unknown) })
    }
}

pub trait BillingJobEvidencePort: Send + Sync {
    fn invoice_facts<'a>(
        &'a self,
        job: &'a BillingJobFacts,
    ) -> BillingFuture<'a, JobInvoiceFacts, BusinessError>;
    fn account_facts<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, JobAccountFacts, BusinessError>;
    fn retain_stripe_invoice<'a>(
        &'a self,
        invoice_id: &'a str,
        stripe_id: &'a str,
    ) -> BillingFuture<'a, (), BusinessError>;
    fn retain_invoice_mode<'a>(
        &'a self,
        invoice_id: &'a str,
        mode: &'a str,
    ) -> BillingFuture<'a, (), BusinessError>;
    fn retain_progress<'a>(
        &'a self,
        job_id: &'a str,
        progress_json: &'a str,
    ) -> BillingFuture<'a, (), BusinessError>;
    fn finance_ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError>;
    fn mirror_invoice<'a>(
        &'a self,
        facts: &'a MirrorInvoiceFacts,
    ) -> BillingFuture<'a, (), BusinessError>;
    fn invoice_facts_by_id<'a>(
        &'a self,
        holding_id: &'a str,
        invoice_id: &'a str,
    ) -> BillingFuture<'a, JobInvoiceFacts, BusinessError> {
        let _ = (holding_id, invoice_id);
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn current_card_facts<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, CurrentCardFacts, BusinessError> {
        let _ = holding_id;
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn retain_current_card<'a>(
        &'a self,
        holding_id: &'a str,
        card_json: Option<&'a str>,
    ) -> BillingFuture<'a, (), BusinessError> {
        let _ = (holding_id, card_json);
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn setup_customer<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, Option<String>, BusinessError> {
        let _ = holding_id;
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn verified_setup_customer<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, Option<String>, BusinessError> {
        let _ = holding_id;
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn retain_setup_state<'a>(
        &'a self,
        holding_id: &'a str,
        status: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let _ = (holding_id, status);
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn retain_setup_card<'a>(
        &'a self,
        holding_id: &'a str,
        card_json: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let _ = (holding_id, card_json);
        Box::pin(async move { Err(processor_unavailable()) })
    }
    fn apply_subscription_event<'a>(
        &'a self,
        payload_json: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let _ = payload_json;
        Box::pin(async move { Err(processor_unavailable()) })
    }
}

pub struct ConcreteBillingJobProcessor<P, E> {
    provider: P,
    evidence: E,
    promptpay: bool,
    projection_enabled: bool,
}

impl<P, E> ConcreteBillingJobProcessor<P, E>
where
    P: BillingJobProviderPort,
    E: BillingJobEvidencePort,
{
    pub fn new(
        provider: Option<P>,
        evidence: Option<E>,
        promptpay: bool,
        projection_enabled: bool,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            provider: provider.ok_or_else(processor_unavailable)?,
            evidence: evidence.ok_or_else(processor_unavailable)?,
            promptpay,
            projection_enabled,
        })
    }

    async fn save(
        &self,
        job: &BillingJobFacts,
        progress: &JobProgress,
    ) -> Result<(), BusinessError> {
        let raw = progress_json(progress)?;
        self.evidence.retain_progress(&job.id, &raw).await
    }

    async fn get_test_invoice(
        &self,
        stripe_invoice_id: &str,
    ) -> Result<ProviderInvoiceSnapshot, BusinessError> {
        let snapshot = self
            .provider
            .get_invoice(stripe_invoice_id)
            .await
            .map_err(map_fault)?;
        require_test(&snapshot)?;
        Ok(snapshot)
    }

    async fn require_finance_ready(
        &self,
        invoice: &JobInvoiceFacts,
    ) -> Result<(), BusinessError> {
        if invoice.rating_model == "target"
            && self.projection_enabled
            && !self.evidence.finance_ready().await?
        {
            return Err(unavailable(
                "TEST_FINANCE_LEDGER_UNAVAILABLE",
                "Test finance ledger is unavailable.",
            ));
        }
        Ok(())
    }

    async fn run(
        &self,
        job: &BillingJobFacts,
        progress: &JobProgress,
        now: TimestampMillis,
    ) -> Result<JobProgress, BusinessError> {
        let mut progress = progress.clone();
        let mut invoice = self.evidence.invoice_facts(job).await?;
        let account = self.evidence.account_facts(&job.holding_id).await?;
        if invoice.id != job.invoice_id
            || invoice.holding_id != job.holding_id
            || account.holding_id != job.holding_id
        {
            return Err(facts_invalid());
        }
        self.require_finance_ready(&invoice).await?;
        match job.kind.as_str() {
            "issue" => {
                self.issue(job, &account, &mut invoice, &mut progress, now)
                    .await?;
            }
            "void" => self.void(&invoice).await?,
            "manual" => self.manual(job, &invoice).await?,
            _ => {
                return Err(unavailable(
                    KIND_UNSUPPORTED_CODE,
                    "Billing job kind is unsupported.",
                ));
            }
        }
        self.mirror(&invoice, now).await?;
        Ok(progress)
    }

    async fn issue(
        &self,
        job: &BillingJobFacts,
        account: &JobAccountFacts,
        invoice: &mut JobInvoiceFacts,
        progress: &mut JobProgress,
        now: TimestampMillis,
    ) -> Result<(), BusinessError> {
        let mode = effective_mode(account);
        if invoice.stripe_id.is_none() {
            if window_expired(progress, now) {
                return Err(expired_error());
            }
            if progress.operation_at.is_none() {
                progress.operation_at = Some(now.get());
                self.save(job, progress).await?;
            }
            let request = CreateProviderInvoice {
                customer_id: customer_required(account)?,
                invoice_id: invoice.id.clone(),
                holding_id: account.holding_id.clone(),
                collection_method: collection_method(&invoice.payment_mode).to_owned(),
                days_until_due: (invoice.payment_mode == "manual").then_some(7),
                payment_method_types: payment_methods(&invoice.payment_mode, self.promptpay),
                description: if invoice.rating_model == "target" {
                    "ERPX Sandbox — verified monthly platform and usage charges".to_owned()
                } else {
                    "ERPX Sandbox — reviewed actual costs + Support".to_owned()
                },
                key: invoice_key(&invoice.id),
            };
            let snapshot = match self.provider.create_invoice(&request).await {
                Ok(snapshot) => snapshot,
                Err(ProviderFault::Rejected(error)) => return Err(error),
                Err(ProviderFault::Unknown) => {
                    match self
                        .provider
                        .find_invoice_by_metadata(&invoice.id, &account.holding_id)
                        .await
                    {
                        Ok(Some(snapshot)) => snapshot,
                        Ok(None) => return Err(reconciliation_required()),
                        Err(fault) => return Err(map_fault(fault)),
                    }
                }
            };
            require_test(&snapshot)?;
            if snapshot.id.is_empty() {
                return Err(reconciliation_required());
            }
            self.evidence
                .retain_stripe_invoice(&invoice.id, &snapshot.id)
                .await?;
            invoice.stripe_id = Some(snapshot.id);
            progress.created = true;
        }
        let stripe_invoice_id = stripe_required(invoice)?;
        let customer_id = customer_required(account)?;
        let start = (progress.items as usize).min(invoice.lines.len());
        for index in start..invoice.lines.len() {
            if window_expired(progress, now) {
                return Err(expired_error());
            }
            let line = &invoice.lines[index];
            let request = AddProviderLine {
                customer_id: customer_id.clone(),
                invoice_id: invoice.id.clone(),
                stripe_invoice_id: stripe_invoice_id.clone(),
                amount_satang: line.amount_satang,
                description: line.description.clone(),
                service_start: line.service_start,
                service_end: line.service_end,
                key: line_key(&invoice.id, index as u32),
            };
            match self.provider.add_line(&request).await {
                Ok(()) => {}
                Err(ProviderFault::Rejected(error)) => return Err(error),
                Err(ProviderFault::Unknown) => {
                    let recorded = self
                        .provider
                        .invoice_line_recorded(&stripe_invoice_id, &request.key)
                        .await
                        .map_err(map_fault)?;
                    if !recorded {
                        return Err(reconciliation_required());
                    }
                }
            }
            progress.items = (index + 1) as u32;
            self.save(job, progress).await?;
        }
        self.finish_issue(job, invoice, &stripe_invoice_id, mode, progress)
            .await
    }

    async fn finish_issue(
        &self,
        job: &BillingJobFacts,
        invoice: &JobInvoiceFacts,
        stripe_invoice_id: &str,
        mode: &str,
        progress: &mut JobProgress,
    ) -> Result<(), BusinessError> {
        let current = self.get_test_invoice(stripe_invoice_id).await?;
        if current.status == "draft" {
            if current.total_satang != Some(invoice.total_satang) {
                return Err(unavailable(
                    TOTAL_MISMATCH_CODE,
                    "Stripe invoice total does not match the local total.",
                ));
            }
            let desired = collection_method(mode);
            let methods = payment_methods(mode, self.promptpay);
            let configure = configure_key(&invoice.id, mode);
            match self
                .provider
                .configure_invoice(
                    stripe_invoice_id,
                    desired,
                    (mode == "manual").then_some(7),
                    &methods,
                    &configure,
                )
                .await
            {
                Ok(()) => {}
                Err(ProviderFault::Rejected(error)) => return Err(error),
                Err(ProviderFault::Unknown) => {
                    let after = self.get_test_invoice(stripe_invoice_id).await?;
                    if after.collection_method.as_deref() != Some(desired) {
                        return Err(reconciliation_required());
                    }
                }
            }
            let finalize = finalize_key(&invoice.id);
            match self
                .provider
                .finalize_invoice(stripe_invoice_id, &finalize)
                .await
            {
                Ok(()) => {}
                Err(ProviderFault::Rejected(error)) => return Err(error),
                Err(ProviderFault::Unknown) => {
                    let after = self.get_test_invoice(stripe_invoice_id).await?;
                    if after.status == "draft" {
                        return Err(reconciliation_required());
                    }
                }
            }
        }
        progress.finalized = true;
        self.save(job, progress).await?;
        self.evidence
            .retain_invoice_mode(&invoice.id, mode)
            .await?;
        let finalized = self.get_test_invoice(stripe_invoice_id).await?;
        if finalized.status == "open" && mode == "auto" {
            if finalized.auto_advance != Some(true) {
                let collect = collect_key(&invoice.id);
                match self
                    .provider
                    .advance_invoice(stripe_invoice_id, &collect)
                    .await
                {
                    Ok(()) => {}
                    Err(ProviderFault::Rejected(error)) => return Err(error),
                    Err(ProviderFault::Unknown) => {
                        let after = self.get_test_invoice(stripe_invoice_id).await?;
                        if after.status == "draft" || after.auto_advance != Some(true) {
                            return Err(reconciliation_required());
                        }
                    }
                }
            }
        } else if finalized.status == "open" && !progress.sent {
            let send = send_key(&invoice.id);
            match self.provider.send_invoice(stripe_invoice_id, &send).await {
                Ok(()) => {}
                Err(ProviderFault::Rejected(error)) => return Err(error),
                Err(ProviderFault::Unknown) => {
                    let sent = self
                        .provider
                        .invoice_sent(stripe_invoice_id, &send)
                        .await
                        .map_err(map_fault)?;
                    if !sent {
                        return Err(reconciliation_required());
                    }
                }
            }
            progress.sent = true;
            self.save(job, progress).await?;
        }
        Ok(())
    }

    async fn void(&self, invoice: &JobInvoiceFacts) -> Result<(), BusinessError> {
        let stripe_invoice_id = stripe_required(invoice)?;
        let current = self.get_test_invoice(&stripe_invoice_id).await?;
        if current.status == "paid" {
            return Err(unavailable(
                PAID_IMMUTABLE_CODE,
                "Paid invoice cannot be voided.",
            ));
        }
        if current.status != "void" {
            let key = void_key(&invoice.id);
            match self.provider.void_invoice(&stripe_invoice_id, &key).await {
                Ok(()) => {}
                Err(ProviderFault::Rejected(error)) => return Err(error),
                Err(ProviderFault::Unknown) => {
                    let after = self.get_test_invoice(&stripe_invoice_id).await?;
                    if after.status != "void" {
                        return Err(reconciliation_required());
                    }
                }
            }
        }
        Ok(())
    }

    async fn manual(
        &self,
        job: &BillingJobFacts,
        invoice: &JobInvoiceFacts,
    ) -> Result<(), BusinessError> {
        let stripe_invoice_id = stripe_required(invoice)?;
        let current = self.get_test_invoice(&stripe_invoice_id).await?;
        if current.status == "open" && current.auto_advance != Some(false) {
            let key = manual_key(&job.id);
            match self.provider.pause_invoice(&stripe_invoice_id, &key).await {
                Ok(()) => {}
                Err(ProviderFault::Rejected(error)) => return Err(error),
                Err(ProviderFault::Unknown) => {
                    let after = self.get_test_invoice(&stripe_invoice_id).await?;
                    if after.auto_advance != Some(false) {
                        return Err(reconciliation_required());
                    }
                }
            }
        }
        Ok(())
    }

    async fn mirror(
        &self,
        invoice: &JobInvoiceFacts,
        now: TimestampMillis,
    ) -> Result<(), BusinessError> {
        let Some(stripe_id) = &invoice.stripe_id else {
            return Ok(());
        };
        let snapshot = self.get_test_invoice(stripe_id).await?;
        if !matches!(
            snapshot.status.as_str(),
            "draft" | "open" | "paid" | "void" | "uncollectible"
        ) {
            return Err(unavailable(
                "INVALID_INVOICE_STATUS",
                "Stripe invoice status is invalid.",
            ));
        }
        self.evidence
            .mirror_invoice(&MirrorInvoiceFacts {
                invoice_id: invoice.id.clone(),
                stripe_id: stripe_id.clone(),
                previous_status: invoice.local_status.clone(),
                status: snapshot.status.clone(),
                rating_model: invoice.rating_model.clone(),
                hosted_invoice_url: snapshot.hosted_invoice_url.clone(),
                invoice_pdf: snapshot.invoice_pdf.clone(),
                due_at: snapshot.due_at,
                payment_intent_status: snapshot.payment_intent_status.clone(),
                now,
                projection_enabled: self.projection_enabled,
            })
            .await
    }
}

impl<P, E> ConcreteBillingJobProcessor<P, E>
where
    P: BillingJobProviderPort,
    E: BillingJobEvidencePort,
{
    async fn run_mirror_by_id(
        &self,
        holding_id: &str,
        invoice_id: &str,
        now: TimestampMillis,
    ) -> Result<(), BusinessError> {
        let invoice = self.evidence.invoice_facts_by_id(holding_id, invoice_id).await?;
        if invoice.id != invoice_id || invoice.holding_id != holding_id {
            return Err(facts_invalid());
        }
        self.mirror(&invoice, now).await
    }

    async fn run_setup_intent(
        &self,
        holding_id: &str,
        setup_id: &str,
    ) -> Result<(), BusinessError> {
        let setup = self.provider.setup_intent(setup_id).await.map_err(map_fault)?;
        require_test_object(setup.test_object)?;
        let account_customer = self.evidence.setup_customer(holding_id).await?;
        if setup.customer_id != account_customer {
            return Err(unavailable(
                "SETUP_CUSTOMER_MISMATCH",
                "SetupIntent customer does not match the billing account.",
            ));
        }
        self.evidence
            .retain_setup_state(holding_id, &setup.status)
            .await?;
        if setup.status == "succeeded" {
            let verified = self.evidence.verified_setup_customer(holding_id).await?;
            if verified.is_some() && verified == setup.customer_id {
                if let Some(payment_method_id) = setup.payment_method_id.as_deref() {
                    let card = self
                        .provider
                        .payment_method_card(payment_method_id)
                        .await
                        .map_err(map_fault)?;
                    if let Some(card) = card {
                        require_test_object(card.test_object)?;
                        let raw = masked_card_json(&card)?;
                        self.evidence.retain_setup_card(holding_id, &raw).await?;
                    }
                }
            }
        }
        Ok(())
    }

    async fn run_card_sync(&self, holding_id: &str) -> Result<(), BusinessError> {
        let current = self.evidence.current_card_facts(holding_id).await?;
        let Some(customer_id) = current.customer_id.as_deref() else {
            return Ok(());
        };
        let card = self
            .provider
            .customer_default_card(customer_id)
            .await
            .map_err(map_fault)?;
        let masked = match card {
            Some(card) => {
                require_test_object(card.test_object)?;
                Some(masked_card_json(&card)?)
            }
            None => None,
        };
        if masked != current.card_json {
            self.evidence
                .retain_current_card(holding_id, masked.as_deref())
                .await?;
        }
        Ok(())
    }
}

impl<P, E> BillingJobProcessor for ConcreteBillingJobProcessor<P, E>
where
    P: BillingJobProviderPort,
    E: BillingJobEvidencePort,
{
    fn process<'a>(
        &'a self,
        job: &'a BillingJobFacts,
        progress: &'a JobProgress,
        now: TimestampMillis,
    ) -> BillingFuture<'a, JobProgress, BusinessError> {
        Box::pin(async move { self.run(job, progress, now).await })
    }
    fn mirror_invoice_by_id<'a>(
        &'a self,
        holding_id: &'a str,
        invoice_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), BusinessError> {
        Box::pin(async move { self.run_mirror_by_id(holding_id, invoice_id, now).await })
    }
    fn process_setup_intent<'a>(
        &'a self,
        holding_id: &'a str,
        setup_id: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        Box::pin(async move { self.run_setup_intent(holding_id, setup_id).await })
    }
    fn apply_subscription_event<'a>(
        &'a self,
        payload_json: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        Box::pin(async move {
            self.evidence.apply_subscription_event(payload_json).await
        })
    }
    fn sync_current_card<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        Box::pin(async move { self.run_card_sync(holding_id).await })
    }
}

fn require_test_object(test_object: bool) -> Result<(), BusinessError> {
    if test_object {
        Ok(())
    } else {
        Err(unavailable(
            TEST_OBJECT_REQUIRED_CODE,
            "Only Stripe Sandbox test objects are accepted.",
        ))
    }
}

fn require_test(snapshot: &ProviderInvoiceSnapshot) -> Result<(), BusinessError> {
    require_test_object(snapshot.test_object)
}

fn effective_mode(account: &JobAccountFacts) -> &'static str {
    if account.payment_mode == "auto" && account.consent_at.is_some() && account.has_card {
        "auto"
    } else {
        "manual"
    }
}

fn collection_method(mode: &str) -> &'static str {
    if mode == "auto" {
        "charge_automatically"
    } else {
        "send_invoice"
    }
}

fn payment_methods(mode: &str, promptpay: bool) -> Vec<String> {
    if !promptpay {
        return Vec::new();
    }
    let mut methods = vec!["card".to_owned()];
    if mode == "manual" {
        methods.push("promptpay".to_owned());
    }
    methods
}

fn customer_required(account: &JobAccountFacts) -> Result<String, BusinessError> {
    account.customer_id.clone().ok_or_else(|| {
        unavailable(
            "BILLING_JOB_CUSTOMER_REQUIRED",
            "Billing account customer is required.",
        )
    })
}

fn stripe_required(invoice: &JobInvoiceFacts) -> Result<String, BusinessError> {
    invoice.stripe_id.clone().ok_or_else(|| {
        unavailable(
            "BILLING_JOB_STRIPE_INVOICE_REQUIRED",
            "Stripe invoice is required.",
        )
    })
}

async fn reschedule<R: BillingJobRepository>(
    repository: &mut R,
    job: &BillingJobFacts,
    now: TimestampMillis,
    code: &str,
    outcome: &mut DrainOutcome,
) -> Result<(), R::Error> {
    let state = reschedule_state(job.attempts, code);
    repository
        .reschedule_job(&job.id, state, retry_at(now, job.attempts), code)
        .await?;
    outcome.rescheduled += 1;
    if state == "attention" {
        outcome.attention += 1;
    }
    Ok(())
}

async fn run_jobs<R: BillingJobRepository>(
    repository: &mut R,
    processor: &dyn BillingJobProcessor,
    holding_id: &str,
    jobs: Vec<BillingJobFacts>,
    now: TimestampMillis,
    outcome: &mut DrainOutcome,
) -> Result<(), R::Error> {
    outcome.claimed = jobs.len() as u32;
    let mut seen: Vec<String> = Vec::new();
    for job in &jobs {
        if job.id.trim().is_empty() || job.holding_id != holding_id {
            continue;
        }
        if seen.contains(&job.id) {
            continue;
        }
        seen.push(job.id.clone());
        if job.invoice_id.trim().is_empty() {
            reschedule(repository, job, now, SCOPE_INVALID_CODE, outcome).await?;
            continue;
        }
        if !known_kind(&job.kind) {
            reschedule(
                repository,
                job,
                now,
                KIND_UNSUPPORTED_CODE,
                outcome,
            )
            .await?;
            continue;
        }
        let mut progress = match parse_progress(&job.progress_json) {
            Ok(progress) => progress,
            Err(_) => {
                reschedule(
                    repository,
                    job,
                    now,
                    PROGRESS_INVALID_CODE,
                    outcome,
                )
                .await?;
                continue;
            }
        };
        if window_expired(&progress, now) {
            reschedule(repository, job, now, EXPIRED_CODE, outcome).await?;
            continue;
        }
        if progress.operation_at.is_none() {
            progress.operation_at = Some(now.get());
            let raw = progress_json(&progress).map_err(R::Error::from)?;
            repository.retain_progress(&job.id, &raw).await?;
        }
        match processor.process(job, &progress, now).await {
            Ok(mut next) => {
                if next.operation_at.is_none() {
                    next.operation_at = progress.operation_at;
                }
                let raw = progress_json(&next).map_err(R::Error::from)?;
                repository.retain_progress(&job.id, &raw).await?;
                if window_expired(&next, now) {
                    reschedule(repository, job, now, EXPIRED_CODE, outcome).await?;
                } else {
                    repository.complete_job(&job.id).await?;
                    outcome.completed += 1;
                }
            }
            Err(error) => {
                let code = retry_code(error.code);
                reschedule(repository, job, now, &code, outcome).await?;
            }
        }
    }
    Ok(())
}

pub async fn drain_billing_jobs<R: BillingJobRepository>(
    repository: &mut R,
    processor: &dyn BillingJobProcessor,
    holding_id: &str,
    now: TimestampMillis,
    limit: u32,
) -> Result<DrainOutcome, R::Error> {
    if holding_id.trim().is_empty() {
        return Err(R::Error::from(holding_required()));
    }
    if limit == 0 {
        return Ok(DrainOutcome::default());
    }
    let effective = limit.min(MAX_DRAIN_JOBS);
    let key = format!("billing:{holding_id}");
    if !repository.try_lock(&key).await? {
        return Ok(DrainOutcome {
            skipped_locked: true,
            ..DrainOutcome::default()
        });
    }
    let outcome = run_claimed(repository, processor, holding_id, now, effective).await;
    let unlocked = repository.unlock(&key).await;
    match (outcome, unlocked) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Ok(outcome), Ok(())) => Ok(outcome),
    }
}

async fn process_event<R: BillingJobRepository>(
    repository: &mut R,
    processor: &dyn BillingJobProcessor,
    holding_id: &str,
    now: TimestampMillis,
    event: &BillingEventFacts,
    outcome: &mut DrainOutcome,
) -> Result<(), R::Error> {
    let parsed = parse_event(&event.payload_json).map_err(R::Error::from)?;
    let stripe_ref = if parsed.event_type.starts_with("invoice.") {
        Some(parsed.object_id.as_str())
    } else {
        parsed.invoice_ref.as_deref()
    };
    let matches = repository.event_invoice_ids(holding_id, stripe_ref).await?;
    for invoice_id in &matches {
        processor
            .mirror_invoice_by_id(holding_id, invoice_id, now)
            .await
            .map_err(R::Error::from)?;
        outcome.mirrored += 1;
    }
    if parsed.event_type.starts_with("setup_intent.") {
        processor
            .process_setup_intent(holding_id, &parsed.object_id)
            .await
            .map_err(R::Error::from)?;
    }
    if parsed.event_type.starts_with("customer.subscription.") {
        processor
            .apply_subscription_event(&event.payload_json)
            .await
            .map_err(R::Error::from)?;
    }
    repository.apply_event(&event.id, now).await
}

async fn run_event<R: BillingJobRepository>(
    repository: &mut R,
    processor: &dyn BillingJobProcessor,
    holding_id: &str,
    now: TimestampMillis,
    event: &BillingEventFacts,
    outcome: &mut DrainOutcome,
) -> Result<(), R::Error> {
    match process_event(repository, processor, holding_id, now, event, outcome).await {
        Ok(()) => {
            outcome.events_applied += 1;
            Ok(())
        }
        Err(_) => {
            let next_at = TimestampMillis::new(now.get().saturating_add(EVENT_RETRY_MILLIS));
            repository
                .reschedule_event(&event.id, next_at, EVENT_RECONCILIATION_CODE)
                .await?;
            outcome.events_rescheduled += 1;
            Ok(())
        }
    }
}

async fn mirror_ids(
    processor: &dyn BillingJobProcessor,
    holding_id: &str,
    now: TimestampMillis,
    invoice_ids: &[String],
    outcome: &mut DrainOutcome,
) {
    for invoice_id in invoice_ids {
        if processor
            .mirror_invoice_by_id(holding_id, invoice_id, now)
            .await
            .is_ok()
        {
            outcome.mirrored += 1;
        }
    }
}

async fn run_claimed<R: BillingJobRepository>(
    repository: &mut R,
    processor: &dyn BillingJobProcessor,
    holding_id: &str,
    now: TimestampMillis,
    limit: u32,
) -> Result<DrainOutcome, R::Error> {
    repository.advance(holding_id, now).await?;
    let _ = processor.sync_current_card(holding_id).await;
    let mut jobs = repository.pending_jobs(holding_id, now, limit).await?;
    jobs.truncate(limit as usize);
    let mut outcome = DrainOutcome::default();
    run_jobs(repository, processor, holding_id, jobs, now, &mut outcome).await?;
    let events = repository.pending_events(holding_id, now).await?;
    for event in &events {
        run_event(repository, processor, holding_id, now, event, &mut outcome).await?;
    }
    let stale_before = TimestampMillis::new(now.get().saturating_sub(STALE_MIRROR_MILLIS));
    let stale = repository.stale_invoice_ids(holding_id, stale_before).await?;
    mirror_ids(processor, holding_id, now, &stale, &mut outcome).await;
    let paid_before =
        TimestampMillis::new(now.get().saturating_sub(PAID_TARGET_MIRROR_MILLIS));
    let paid_target = repository
        .paid_target_invoice_ids(holding_id, paid_before)
        .await?;
    mirror_ids(processor, holding_id, now, &paid_target, &mut outcome).await;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    fn job(id: &str, kind: &str, attempts: i64, progress_json: &str) -> BillingJobFacts {
        BillingJobFacts {
            id: id.into(),
            holding_id: "h001".into(),
            invoice_id: "inv-1".into(),
            kind: kind.into(),
            progress_json: progress_json.into(),
            attempts,
        }
    }

    struct FakeRepo {
        locked: bool,
        jobs: VecDeque<BillingJobFacts>,
        events: VecDeque<BillingEventFacts>,
        event_invoices: Vec<String>,
        stale: Vec<String>,
        paid_target: Vec<String>,
        log: Mutex<Vec<String>>,
    }

    impl FakeRepo {
        fn new(jobs: Vec<BillingJobFacts>) -> Self {
            Self {
                locked: true,
                jobs: jobs.into(),
                events: VecDeque::new(),
                event_invoices: Vec::new(),
                stale: Vec::new(),
                paid_target: Vec::new(),
                log: Mutex::new(Vec::new()),
            }
        }
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl BillingJobRepository for FakeRepo {
        type Error = BusinessError;

        fn try_lock<'a>(
            &'a mut self,
            key: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.log.lock().unwrap().push(format!("lock:{key}"));
            let locked = self.locked;
            Box::pin(async move { Ok(locked) })
        }
        fn unlock<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error> {
            self.log.lock().unwrap().push(format!("unlock:{key}"));
            Box::pin(async { Ok(()) })
        }
        fn pending_jobs<'a>(
            &'a mut self,
            holding_id: &'a str,
            _now: TimestampMillis,
            limit: u32,
        ) -> BillingFuture<'a, Vec<BillingJobFacts>, Self::Error> {
            self.log
                .lock()
                .unwrap()
                .push(format!("pending:{holding_id}:{limit}"));
            let jobs: Vec<BillingJobFacts> = self.jobs.drain(..).collect();
            Box::pin(async move { Ok(jobs) })
        }
        fn retain_progress<'a>(
            &'a mut self,
            job_id: &'a str,
            progress_json: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log
                .lock()
                .unwrap()
                .push(format!("retain:{job_id}:{progress_json}"));
            Box::pin(async { Ok(()) })
        }
        fn complete_job<'a>(
            &'a mut self,
            job_id: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log.lock().unwrap().push(format!("complete:{job_id}"));
            Box::pin(async { Ok(()) })
        }
        fn reschedule_job<'a>(
            &'a mut self,
            job_id: &'a str,
            state: &'a str,
            next_at: TimestampMillis,
            code: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log.lock().unwrap().push(format!(
                "reschedule:{job_id}:{state}:{}:{code}",
                next_at.get()
            ));
            Box::pin(async { Ok(()) })
        }
        fn advance<'a>(
            &'a mut self,
            holding_id: &'a str,
            now: TimestampMillis,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log
                .lock()
                .unwrap()
                .push(format!("advance:{holding_id}:{}", now.get()));
            Box::pin(async { Ok(()) })
        }
        fn pending_events<'a>(
            &'a mut self,
            holding_id: &'a str,
            now: TimestampMillis,
        ) -> BillingFuture<'a, Vec<BillingEventFacts>, Self::Error> {
            self.log
                .lock()
                .unwrap()
                .push(format!("events:{holding_id}:{}", now.get()));
            let events: Vec<BillingEventFacts> = self.events.drain(..).collect();
            Box::pin(async move { Ok(events) })
        }
        fn event_invoice_ids<'a>(
            &'a mut self,
            holding_id: &'a str,
            stripe_invoice_id: Option<&'a str>,
        ) -> BillingFuture<'a, Vec<String>, Self::Error> {
            self.log.lock().unwrap().push(format!(
                "event-invoices:{holding_id}:{}",
                stripe_invoice_id.unwrap_or("-")
            ));
            let matches = self.event_invoices.clone();
            Box::pin(async move { Ok(matches) })
        }
        fn apply_event<'a>(
            &'a mut self,
            event_id: &'a str,
            now: TimestampMillis,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log
                .lock()
                .unwrap()
                .push(format!("apply-event:{event_id}:{}", now.get()));
            Box::pin(async { Ok(()) })
        }
        fn reschedule_event<'a>(
            &'a mut self,
            event_id: &'a str,
            next_at: TimestampMillis,
            code: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.log.lock().unwrap().push(format!(
                "reschedule-event:{event_id}:{}:{code}",
                next_at.get()
            ));
            Box::pin(async { Ok(()) })
        }
        fn stale_invoice_ids<'a>(
            &'a mut self,
            holding_id: &'a str,
            before: TimestampMillis,
        ) -> BillingFuture<'a, Vec<String>, Self::Error> {
            self.log.lock().unwrap().push(format!(
                "stale:{holding_id}:{}",
                before.get()
            ));
            let stale = self.stale.clone();
            Box::pin(async move { Ok(stale) })
        }
        fn paid_target_invoice_ids<'a>(
            &'a mut self,
            holding_id: &'a str,
            before: TimestampMillis,
        ) -> BillingFuture<'a, Vec<String>, Self::Error> {
            self.log.lock().unwrap().push(format!(
                "paid-target:{holding_id}:{}",
                before.get()
            ));
            let paid = self.paid_target.clone();
            Box::pin(async move { Ok(paid) })
        }
    }

    struct FailClosedBillingJobProcessor;

    impl BillingJobProcessor for FailClosedBillingJobProcessor {
        fn process<'a>(
            &'a self,
            _job: &'a BillingJobFacts,
            _progress: &'a JobProgress,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, JobProgress, BusinessError> {
            Box::pin(async { Err(processor_unavailable()) })
        }
    }

    type Seen = Vec<(String, String, Option<i64>, u32)>;

    struct FakeProcessor {
        seen: Mutex<Seen>,
        calls: Mutex<Vec<String>>,
        fail: Option<BusinessError>,
        ret_expired: bool,
        mirror_fails: bool,
    }

    impl FakeProcessor {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                calls: Mutex::new(Vec::new()),
                fail: None,
                ret_expired: false,
                mirror_fails: false,
            }
        }
        fn failing(code: &'static str) -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                calls: Mutex::new(Vec::new()),
                fail: Some(BusinessError::new(
                    FailureKind::Unavailable,
                    code,
                    "fake failure",
                )),
                ret_expired: false,
                mirror_fails: false,
            }
        }
        fn expired_return() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                calls: Mutex::new(Vec::new()),
                fail: None,
                ret_expired: true,
                mirror_fails: false,
            }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl BillingJobProcessor for FakeProcessor {
        fn process<'a>(
            &'a self,
            job: &'a BillingJobFacts,
            progress: &'a JobProgress,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, JobProgress, BusinessError> {
            self.seen.lock().unwrap().push((
                job.id.clone(),
                job.kind.clone(),
                progress.operation_at,
                progress.items,
            ));
            let fail = self.fail.clone();
            let ret_expired = self.ret_expired;
            Box::pin(async move {
                match fail {
                    Some(error) => Err(error),
                    None => {
                        let mut next = JobProgress {
                            items: progress.items + 1,
                            finalized: true,
                            ..progress.clone()
                        };
                        if ret_expired {
                            next.operation_at =
                                Some(NOW - IDEMPOTENCY_WINDOW_MILLIS - 1);
                        }
                        Ok(next)
                    }
                }
            })
        }
        fn mirror_invoice_by_id<'a>(
            &'a self,
            holding_id: &'a str,
            invoice_id: &'a str,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("mirror:{holding_id}:{invoice_id}"));
            let fails = self.mirror_fails;
            Box::pin(async move {
                if fails {
                    Err(processor_unavailable())
                } else {
                    Ok(())
                }
            })
        }
        fn process_setup_intent<'a>(
            &'a self,
            holding_id: &'a str,
            setup_id: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("setup:{holding_id}:{setup_id}"));
            Box::pin(async move { Ok(()) })
        }
        fn apply_subscription_event<'a>(
            &'a self,
            payload_json: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("subscription:{payload_json}"));
            Box::pin(async move { Ok(()) })
        }
        fn sync_current_card<'a>(
            &'a self,
            holding_id: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("sync-card:{holding_id}"));
            Box::pin(async move { Ok(()) })
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn drain(
        repo: &mut FakeRepo,
        processor: &dyn BillingJobProcessor,
        limit: u32,
    ) -> Result<DrainOutcome, BusinessError> {
        block_on(drain_billing_jobs(
            repo,
            processor,
            "h001",
            TimestampMillis::new(NOW),
            limit,
        ))
    }

    #[test]
    fn completes_two_jobs_stamping_progress_before_processing() {
        let mut repo = FakeRepo::new(vec![
            job("job-1", "issue", 0, "{}"),
            job("job-2", "void", 0, "{}"),
        ]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.claimed, 2);
        assert_eq!(outcome.completed, 2);
        assert_eq!(outcome.rescheduled, 0);
        assert_eq!(
            processor.seen.lock().unwrap().as_slice(),
            [
                ("job-1".into(), "issue".into(), Some(NOW), 0),
                ("job-2".into(), "void".into(), Some(NOW), 0),
            ]
        );
        let log = repo.log();
        assert_eq!(log[0], "lock:billing:h001");
        assert_eq!(log[1], format!("advance:h001:{NOW}"));
        assert_eq!(log[2], "pending:h001:25");
        assert!(
            log[3].starts_with("retain:job-1:")
                && log[3].contains(&format!("\"operationAt\":{NOW}"))
        );
        assert_eq!(log[5], "complete:job-1");
        assert_eq!(log[8], "complete:job-2");
        assert_eq!(log[12], "unlock:billing:h001");
    }

    #[test]
    fn locked_holding_claims_nothing() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        repo.locked = false;
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(
            outcome,
            DrainOutcome {
                skipped_locked: true,
                ..DrainOutcome::default()
            }
        );
        assert_eq!(repo.log().as_slice(), ["lock:billing:h001"]);
        assert!(processor.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn claim_is_bounded_by_limit_and_max() {
        let mut repo = FakeRepo::new(vec![
            job("job-1", "issue", 0, "{}"),
            job("job-2", "issue", 0, "{}"),
        ]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 1).unwrap();
        assert_eq!(outcome.claimed, 1);
        assert_eq!(repo.log()[2], "pending:h001:1");
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let outcome = drain(&mut repo, &processor, 100).unwrap();
        assert_eq!(outcome.claimed, 1);
        assert_eq!(repo.log()[2], "pending:h001:25");
    }

    #[test]
    fn zero_limit_touches_nothing() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let processor = FakeProcessor::ok();
        assert_eq!(drain(&mut repo, &processor, 0).unwrap(), DrainOutcome::default());
        assert!(repo.log().is_empty());
    }

    #[test]
    fn expired_window_is_never_replayed() {
        let old = NOW - IDEMPOTENCY_WINDOW_MILLIS - 1;
        let raw = format!("{{\"operationAt\":{old}}}");
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 1, &raw)]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.attention, 1);
        assert!(processor.seen.lock().unwrap().is_empty());
        assert_eq!(
            repo.log()[3],
            format!("reschedule:job-1:attention:{}:{EXPIRED_CODE}", NOW + 60_000)
        );
    }

    #[test]
    fn expired_returned_progress_is_retained_not_completed() {
        let processor = FakeProcessor::expired_return();
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.claimed, 1);
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.rescheduled, 1);
        assert_eq!(outcome.attention, 1);
        assert_eq!(processor.seen.lock().unwrap().len(), 1);
        let log = repo.log();
        let old = NOW - IDEMPOTENCY_WINDOW_MILLIS - 1;
        assert!(
            log[4].starts_with("retain:job-1:")
                && log[4].contains(&format!("\"operationAt\":{old}"))
                && log[4].contains("\"finalized\":true")
        );
        assert_eq!(
            log[5],
            format!("reschedule:job-1:attention:{}:{EXPIRED_CODE}", NOW + 30_000)
        );
        assert!(!log.iter().any(|entry| entry == "complete:job-1"));
        assert_eq!(log[9], "unlock:billing:h001");
    }

    #[test]
    fn invalid_progress_and_unknown_kind_never_reach_processor() {
        let mut repo = FakeRepo::new(vec![
            job("job-1", "issue", 0, "not json"),
            job("job-2", "refund", 0, "{}"),
        ]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.attention, 2);
        assert!(processor.seen.lock().unwrap().is_empty());
        let log = repo.log();
        assert!(
            log[3].starts_with("reschedule:job-1:attention:")
                && log[3].ends_with(PROGRESS_INVALID_CODE)
        );
        assert!(
            log[4].starts_with("reschedule:job-2:attention:")
                && log[4].ends_with(KIND_UNSUPPORTED_CODE)
        );
    }

    #[test]
    fn failures_reschedule_with_backoff_sanitized_code_and_attention() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 1, "{}")]);
        let processor = FakeProcessor::failing("STRIPE_TIMEOUT");
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.rescheduled, 1);
        assert_eq!(outcome.attention, 0);
        assert_eq!(
            repo.log()[4],
            format!("reschedule:job-1:pending:{}:STRIPE_TIMEOUT", NOW + 60_000)
        );
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 5, "{}")]);
        let processor = FakeProcessor::failing("boom");
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.attention, 1);
        assert_eq!(
            repo.log()[4],
            format!(
                "reschedule:job-1:attention:{}:{FALLBACK_CODE}",
                NOW + 960_000
            )
        );
    }

    #[test]
    fn out_of_scope_duplicate_and_subjectless_jobs_are_not_executed() {
        let mut foreign = job("job-foreign", "issue", 0, "{}");
        foreign.holding_id = "h002".into();
        let mut subjectless = job("job-subjectless", "issue", 0, "{}");
        subjectless.invoice_id = String::new();
        let mut repo = FakeRepo::new(vec![
            foreign,
            subjectless,
            job("job-1", "issue", 0, "{}"),
            job("job-1", "issue", 0, "{}"),
        ]);
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.completed, 1);
        assert_eq!(outcome.attention, 1);
        assert_eq!(processor.seen.lock().unwrap().len(), 1);
        let log = repo.log();
        assert!(log.iter().any(|entry| entry
            .starts_with("reschedule:job-subjectless:attention:")
            && entry.ends_with(SCOPE_INVALID_CODE)));
        assert!(!log.iter().any(|entry| entry.contains("job-foreign")));
        assert_eq!(
            log.iter()
                .filter(|entry| entry.as_str() == "complete:job-1")
                .count(),
            1
        );
    }

    #[test]
    fn fail_closed_processor_applies_no_effects() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let outcome = drain(&mut repo, &FailClosedBillingJobProcessor, 25).unwrap();
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.rescheduled, 1);
        assert!(
            repo.log()[4].ends_with(PROCESSOR_UNAVAILABLE_CODE)
        );
    }

    struct FakeProviderState {
        calls: Vec<String>,
        status: String,
        total: Option<i64>,
        test_object: bool,
        collection: Option<String>,
        auto_advance: Option<bool>,
        create_found: bool,
        line_recorded: bool,
        sent_recorded: bool,
        unknown_create: bool,
        unknown_line: bool,
        unknown_configure: bool,
        unknown_finalize: bool,
        unknown_send: bool,
        unknown_void: bool,
        unknown_pause: bool,
        unknown_advance: bool,
        setup_customer_id: Option<String>,
        setup_status: String,
        setup_payment_method: Option<String>,
        setup_test_object: bool,
        default_card: Option<MaskedCard>,
        payment_card: Option<MaskedCard>,
    }

    #[derive(Clone)]
    struct FakeProvider {
        state: std::sync::Arc<Mutex<FakeProviderState>>,
    }

    impl FakeProvider {
        fn new() -> Self {
            Self {
                state: std::sync::Arc::new(Mutex::new(FakeProviderState {
                    calls: Vec::new(),
                    status: "draft".into(),
                    total: Some(300),
                    test_object: true,
                    collection: None,
                    auto_advance: Some(true),
                    create_found: true,
                    line_recorded: true,
                    sent_recorded: false,
                    unknown_create: false,
                    unknown_line: false,
                    unknown_configure: false,
                    unknown_finalize: false,
                    unknown_send: false,
                    unknown_void: false,
                    unknown_pause: false,
                    unknown_advance: false,
                    setup_customer_id: Some("cus_test_1".into()),
                    setup_status: "succeeded".into(),
                    setup_payment_method: Some("pm_test_1".into()),
                    setup_test_object: true,
                    default_card: None,
                    payment_card: None,
                })),
            }
        }
        fn calls(&self) -> Vec<String> {
            self.state.lock().unwrap().calls.clone()
        }
        fn snapshot(&self, id: &str) -> ProviderInvoiceSnapshot {
            let state = self.state.lock().unwrap();
            ProviderInvoiceSnapshot {
                id: id.to_owned(),
                status: state.status.clone(),
                total_satang: state.total,
                test_object: state.test_object,
                collection_method: state.collection.clone(),
                auto_advance: state.auto_advance,
                hosted_invoice_url: Some("https://invoice.stripe.com/x".into()),
                invoice_pdf: Some("https://pay.stripe.com/x".into()),
                due_at: Some(NOW),
                payment_intent_status: Some("requires_payment_method".into()),
            }
        }
    }

    impl BillingJobProviderPort for FakeProvider {
        fn create_invoice<'a>(
            &'a self,
            request: &'a CreateProviderInvoice,
        ) -> BillingFuture<'a, ProviderInvoiceSnapshot, ProviderFault> {
            let key = request.key.clone();
            let collection = request.collection_method.clone();
            let methods = request.payment_method_types.join(",");
            Box::pin(async move {
                let unknown = {
                    let mut state = self.state.lock().unwrap();
                    state
                        .calls
                        .push(format!("create:{key}:{collection}:{methods}"));
                    state.collection = Some(collection);
                    state.unknown_create
                };
                if unknown {
                    Err(ProviderFault::Unknown)
                } else {
                    Ok(self.snapshot("in_test_1"))
                }
            })
        }
        fn add_line<'a>(
            &'a self,
            request: &'a AddProviderLine,
        ) -> BillingFuture<'a, (), ProviderFault> {
            let key = request.key.clone();
            let amount = request.amount_satang;
            Box::pin(async move {
                let unknown = {
                    let mut state = self.state.lock().unwrap();
                    state.calls.push(format!("line:{key}:{amount}"));
                    state.unknown_line
                };
                if unknown {
                    Err(ProviderFault::Unknown)
                } else {
                    Ok(())
                }
            })
        }
        fn get_invoice<'a>(
            &'a self,
            stripe_invoice_id: &'a str,
        ) -> BillingFuture<'a, ProviderInvoiceSnapshot, ProviderFault> {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(format!("get:{stripe_invoice_id}"));
            Box::pin(async move { Ok(self.snapshot(stripe_invoice_id)) })
        }
        fn configure_invoice<'a>(
            &'a self,
            _stripe_invoice_id: &'a str,
            collection_method: &'a str,
            _days_until_due: Option<i64>,
            _methods: &'a [String],
            key: &'a str,
        ) -> BillingFuture<'a, (), ProviderFault> {
            let collection = collection_method.to_owned();
            let key = key.to_owned();
            Box::pin(async move {
                let unknown = {
                    let mut state = self.state.lock().unwrap();
                    state.calls.push(format!("configure:{key}:{collection}"));
                    state.collection = Some(collection);
                    state.unknown_configure
                };
                if unknown {
                    Err(ProviderFault::Unknown)
                } else {
                    Ok(())
                }
            })
        }
        fn finalize_invoice<'a>(
            &'a self,
            _stripe_invoice_id: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, (), ProviderFault> {
            let key = key.to_owned();
            Box::pin(async move {
                let unknown = {
                    let mut state = self.state.lock().unwrap();
                    state.calls.push(format!("finalize:{key}"));
                    state.status = "open".into();
                    state.unknown_finalize
                };
                if unknown {
                    Err(ProviderFault::Unknown)
                } else {
                    Ok(())
                }
            })
        }
        fn advance_invoice<'a>(
            &'a self,
            _stripe_invoice_id: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, (), ProviderFault> {
            let key = key.to_owned();
            Box::pin(async move {
                let unknown = {
                    let mut state = self.state.lock().unwrap();
                    state.calls.push(format!("advance:{key}"));
                    if !state.unknown_advance {
                        state.auto_advance = Some(true);
                    }
                    state.unknown_advance
                };
                if unknown {
                    Err(ProviderFault::Unknown)
                } else {
                    Ok(())
                }
            })
        }
        fn send_invoice<'a>(
            &'a self,
            _stripe_invoice_id: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, (), ProviderFault> {
            let key = key.to_owned();
            Box::pin(async move {
                let unknown = {
                    let mut state = self.state.lock().unwrap();
                    state.calls.push(format!("send:{key}"));
                    state.sent_recorded = true;
                    state.unknown_send
                };
                if unknown {
                    Err(ProviderFault::Unknown)
                } else {
                    Ok(())
                }
            })
        }
        fn void_invoice<'a>(
            &'a self,
            _stripe_invoice_id: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, (), ProviderFault> {
            let key = key.to_owned();
            Box::pin(async move {
                let unknown = {
                    let mut state = self.state.lock().unwrap();
                    state.calls.push(format!("void:{key}"));
                    state.status = "void".into();
                    state.unknown_void
                };
                if unknown {
                    Err(ProviderFault::Unknown)
                } else {
                    Ok(())
                }
            })
        }
        fn pause_invoice<'a>(
            &'a self,
            _stripe_invoice_id: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, (), ProviderFault> {
            let key = key.to_owned();
            Box::pin(async move {
                let unknown = {
                    let mut state = self.state.lock().unwrap();
                    state.calls.push(format!("pause:{key}"));
                    state.auto_advance = Some(false);
                    state.unknown_pause
                };
                if unknown {
                    Err(ProviderFault::Unknown)
                } else {
                    Ok(())
                }
            })
        }
        fn find_invoice_by_metadata<'a>(
            &'a self,
            invoice_id: &'a str,
            holding_id: &'a str,
        ) -> BillingFuture<'a, Option<ProviderInvoiceSnapshot>, ProviderFault> {
            let found = {
                let mut state = self.state.lock().unwrap();
                state
                    .calls
                    .push(format!("find:{invoice_id}:{holding_id}"));
                state.create_found
            };
            Box::pin(async move {
                Ok(if found {
                    Some(self.snapshot("in_test_1"))
                } else {
                    None
                })
            })
        }
        fn invoice_line_recorded<'a>(
            &'a self,
            _stripe_invoice_id: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, bool, ProviderFault> {
            let recorded = {
                let mut state = self.state.lock().unwrap();
                state.calls.push(format!("line-recorded:{key}"));
                state.line_recorded
            };
            Box::pin(async move { Ok(recorded) })
        }
        fn invoice_sent<'a>(
            &'a self,
            _stripe_invoice_id: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, bool, ProviderFault> {
            let sent = {
                let mut state = self.state.lock().unwrap();
                state.calls.push(format!("sent-recorded:{key}"));
                state.sent_recorded
            };
            Box::pin(async move { Ok(sent) })
        }
        fn setup_intent<'a>(
            &'a self,
            setup_id: &'a str,
        ) -> BillingFuture<'a, SetupIntentSnapshot, ProviderFault> {
            let snapshot = {
                let mut state = self.state.lock().unwrap();
                state.calls.push(format!("setup-intent:{setup_id}"));
                SetupIntentSnapshot {
                    customer_id: state.setup_customer_id.clone(),
                    status: state.setup_status.clone(),
                    payment_method_id: state.setup_payment_method.clone(),
                    test_object: state.setup_test_object,
                }
            };
            Box::pin(async move { Ok(snapshot) })
        }
        fn payment_method_card<'a>(
            &'a self,
            payment_method_id: &'a str,
        ) -> BillingFuture<'a, Option<MaskedCard>, ProviderFault> {
            let card = {
                let mut state = self.state.lock().unwrap();
                state.calls.push(format!("pm-card:{payment_method_id}"));
                state.payment_card.clone()
            };
            Box::pin(async move { Ok(card) })
        }
        fn customer_default_card<'a>(
            &'a self,
            customer_id: &'a str,
        ) -> BillingFuture<'a, Option<MaskedCard>, ProviderFault> {
            let card = {
                let mut state = self.state.lock().unwrap();
                state.calls.push(format!("default-card:{customer_id}"));
                state.default_card.clone()
            };
            Box::pin(async move { Ok(card) })
        }
    }

    struct FakeEvidenceState {
        invoice: JobInvoiceFacts,
        account: JobAccountFacts,
        calls: Vec<String>,
        finance_ready: bool,
        mirror_fails: bool,
        current_card: CurrentCardFacts,
        setup_customer: Option<String>,
        verified_setup_customer: Option<String>,
    }

    #[derive(Clone)]
    struct FakeEvidence {
        state: std::sync::Arc<Mutex<FakeEvidenceState>>,
    }

    impl FakeEvidence {
        fn new(invoice: JobInvoiceFacts, account: JobAccountFacts) -> Self {
            Self {
                state: std::sync::Arc::new(Mutex::new(FakeEvidenceState {
                    invoice,
                    account,
                    calls: Vec::new(),
                    finance_ready: true,
                    mirror_fails: false,
                    current_card: CurrentCardFacts::default(),
                    setup_customer: Some("cus_test_1".into()),
                    verified_setup_customer: Some("cus_test_1".into()),
                })),
            }
        }
        fn calls(&self) -> Vec<String> {
            self.state.lock().unwrap().calls.clone()
        }
    }

    impl BillingJobEvidencePort for FakeEvidence {
        fn invoice_facts<'a>(
            &'a self,
            _job: &'a BillingJobFacts,
        ) -> BillingFuture<'a, JobInvoiceFacts, BusinessError> {
            let invoice = self.state.lock().unwrap().invoice.clone();
            Box::pin(async move { Ok(invoice) })
        }
        fn account_facts<'a>(
            &'a self,
            _holding_id: &'a str,
        ) -> BillingFuture<'a, JobAccountFacts, BusinessError> {
            let account = self.state.lock().unwrap().account.clone();
            Box::pin(async move { Ok(account) })
        }
        fn retain_stripe_invoice<'a>(
            &'a self,
            invoice_id: &'a str,
            stripe_id: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(format!("retain-stripe:{invoice_id}:{stripe_id}"));
            Box::pin(async { Ok(()) })
        }
        fn retain_invoice_mode<'a>(
            &'a self,
            invoice_id: &'a str,
            mode: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(format!("retain-mode:{invoice_id}:{mode}"));
            Box::pin(async { Ok(()) })
        }
        fn retain_progress<'a>(
            &'a self,
            job_id: &'a str,
            _progress_json: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(format!("progress:{job_id}"));
            Box::pin(async { Ok(()) })
        }
        fn finance_ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
            let ready = self.state.lock().unwrap().finance_ready;
            Box::pin(async move { Ok(ready) })
        }
        fn mirror_invoice<'a>(
            &'a self,
            facts: &'a MirrorInvoiceFacts,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.state.lock().unwrap().calls.push(format!(
                "mirror:{}:{}:{}",
                facts.invoice_id, facts.status, facts.previous_status
            ));
            let fails = self.state.lock().unwrap().mirror_fails;
            Box::pin(async move {
                if fails {
                    Err(processor_unavailable())
                } else {
                    Ok(())
                }
            })
        }
        fn invoice_facts_by_id<'a>(
            &'a self,
            holding_id: &'a str,
            invoice_id: &'a str,
        ) -> BillingFuture<'a, JobInvoiceFacts, BusinessError> {
            self.state.lock().unwrap().calls.push(format!(
                "invoice-by-id:{holding_id}:{invoice_id}"
            ));
            let invoice = self.state.lock().unwrap().invoice.clone();
            Box::pin(async move { Ok(invoice) })
        }
        fn current_card_facts<'a>(
            &'a self,
            holding_id: &'a str,
        ) -> BillingFuture<'a, CurrentCardFacts, BusinessError> {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(format!("current-card:{holding_id}"));
            let current = self.state.lock().unwrap().current_card.clone();
            Box::pin(async move { Ok(current) })
        }
        fn retain_current_card<'a>(
            &'a self,
            holding_id: &'a str,
            card_json: Option<&'a str>,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.state.lock().unwrap().calls.push(format!(
                "retain-card:{holding_id}:{}",
                card_json.unwrap_or("-")
            ));
            Box::pin(async { Ok(()) })
        }
        fn setup_customer<'a>(
            &'a self,
            holding_id: &'a str,
        ) -> BillingFuture<'a, Option<String>, BusinessError> {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(format!("setup-customer:{holding_id}"));
            let customer = self.state.lock().unwrap().setup_customer.clone();
            Box::pin(async move { Ok(customer) })
        }
        fn verified_setup_customer<'a>(
            &'a self,
            holding_id: &'a str,
        ) -> BillingFuture<'a, Option<String>, BusinessError> {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(format!("verified-setup:{holding_id}"));
            let customer = self.state.lock().unwrap().verified_setup_customer.clone();
            Box::pin(async move { Ok(customer) })
        }
        fn retain_setup_state<'a>(
            &'a self,
            holding_id: &'a str,
            status: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.state.lock().unwrap().calls.push(format!(
                "retain-setup-state:{holding_id}:{status}"
            ));
            Box::pin(async { Ok(()) })
        }
        fn retain_setup_card<'a>(
            &'a self,
            holding_id: &'a str,
            card_json: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.state.lock().unwrap().calls.push(format!(
                "retain-setup-card:{holding_id}:{card_json}"
            ));
            Box::pin(async { Ok(()) })
        }
        fn apply_subscription_event<'a>(
            &'a self,
            payload_json: &'a str,
        ) -> BillingFuture<'a, (), BusinessError> {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(format!("apply-subscription:{payload_json}"));
            Box::pin(async { Ok(()) })
        }
    }

    fn job_invoice(payment_mode: &str, stripe_id: Option<&str>) -> JobInvoiceFacts {
        JobInvoiceFacts {
            id: "inv-1".into(),
            holding_id: "h001".into(),
            period_id: "per-1".into(),
            local_status: "draft".into(),
            stripe_id: stripe_id.map(str::to_owned),
            payment_mode: payment_mode.into(),
            rating_model: "actual".into(),
            total_satang: 300,
            lines: vec![
                JobInvoiceLine {
                    description: "line-a".into(),
                    amount_satang: 100,
                    service_start: 1_699_000_000_000,
                    service_end: 1_699_100_000_000,
                },
                JobInvoiceLine {
                    description: "line-b".into(),
                    amount_satang: 200,
                    service_start: 1_699_100_000_000,
                    service_end: 1_699_200_000_000,
                },
            ],
        }
    }

    fn job_account(payment_mode: &str) -> JobAccountFacts {
        JobAccountFacts {
            holding_id: "h001".into(),
            customer_id: Some("cus_test_1".into()),
            payment_mode: payment_mode.into(),
            consent_at: Some(NOW - 1_000),
            has_card: true,
        }
    }

    fn concrete(
        provider: &FakeProvider,
        evidence: &FakeEvidence,
    ) -> ConcreteBillingJobProcessor<FakeProvider, FakeEvidence> {
        ConcreteBillingJobProcessor::new(Some(provider.clone()), Some(evidence.clone()), true, true)
            .unwrap()
    }

    fn process_with(
        processor: &dyn BillingJobProcessor,
        facts: &BillingJobFacts,
        progress: JobProgress,
    ) -> Result<JobProgress, BusinessError> {
        block_on(processor.process(facts, &progress, TimestampMillis::new(NOW)))
    }

    fn fresh_progress() -> JobProgress {
        JobProgress {
            operation_at: Some(NOW),
            ..JobProgress::default()
        }
    }

    fn mutations(calls: &[String]) -> Vec<String> {
        calls
            .iter()
            .filter(|call| !call.starts_with("get:"))
            .cloned()
            .collect()
    }

    #[test]
    fn idempotency_keys_match_retained_ts() {
        assert_eq!(invoice_key("inv-1"), "erpx-invoice-inv-1");
        assert_eq!(line_key("inv-1", 2), "erpx-invoice-inv-1-line-2");
        assert_eq!(
            configure_key("inv-1", "auto"),
            "erpx-configure-inv-1-auto"
        );
        assert_eq!(finalize_key("inv-1"), "erpx-finalize-inv-1");
        assert_eq!(collect_key("inv-1"), "erpx-collect-inv-1");
        assert_eq!(send_key("inv-1"), "erpx-send-inv-1");
        assert_eq!(void_key("inv-1"), "erpx-void-inv-1");
        assert_eq!(manual_key("job-9"), "erpx-manual-job-9");
    }

    #[test]
    fn retry_helpers_match_ts_formulas() {
        assert_eq!(retry_code("ABC_DEF"), "ABC_DEF");
        assert_eq!(retry_code("abc"), FALLBACK_CODE);
        assert_eq!(retry_code(""), FALLBACK_CODE);
        assert_eq!(retry_code("A1"), FALLBACK_CODE);
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 0).get(),
            NOW + 30_000
        );
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 9).get(),
            NOW + 3_600_000
        );
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 5).get(),
            NOW + 960_000
        );
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 6).get(),
            NOW + 1_920_000
        );
        assert_eq!(
            retry_at(TimestampMillis::new(NOW), 7).get(),
            NOW + 3_600_000
        );
        assert_eq!(reschedule_state(4, "STRIPE_TIMEOUT"), "pending");
        assert_eq!(reschedule_state(5, "STRIPE_TIMEOUT"), "attention");
        assert_eq!(reschedule_state(0, "PAID_INVOICE_IMMUTABLE"), "attention");
    }

    #[test]
    fn concrete_processor_hard_fails_when_a_dependency_is_absent() {
        let provider = FakeProvider::new();
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        let missing_provider = ConcreteBillingJobProcessor::<FakeProvider, FakeEvidence>::new(
            None,
            Some(evidence.clone()),
            true,
            true,
        )
        .err()
        .unwrap();
        assert_eq!(missing_provider.code, PROCESSOR_UNAVAILABLE_CODE);
        let missing_evidence = ConcreteBillingJobProcessor::<FakeProvider, FakeEvidence>::new(
            Some(provider),
            None,
            true,
            true,
        )
        .err()
        .unwrap();
        assert_eq!(missing_evidence.code, PROCESSOR_UNAVAILABLE_CODE);
    }

    #[test]
    fn issue_manual_uses_stable_keys_saves_each_line_and_mirrors() {
        let provider = FakeProvider::new();
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "issue", 0, "{}");
        let progress = process_with(&processor, &facts, fresh_progress()).unwrap();
        assert!(progress.created && progress.finalized && progress.sent);
        assert_eq!(progress.items, 2);
        assert_eq!(
            mutations(&provider.calls()).as_slice(),
            [
                "create:erpx-invoice-inv-1:send_invoice:card,promptpay",
                "line:erpx-invoice-inv-1-line-0:100",
                "line:erpx-invoice-inv-1-line-1:200",
                "configure:erpx-configure-inv-1-manual:send_invoice",
                "finalize:erpx-finalize-inv-1",
                "send:erpx-send-inv-1",
            ]
        );
        let calls = evidence.calls();
        assert!(calls.contains(&"retain-stripe:inv-1:in_test_1".to_owned()));
        assert!(calls.contains(&"retain-mode:inv-1:manual".to_owned()));
        assert!(calls.contains(&"mirror:inv-1:open:draft".to_owned()));
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with("progress:"))
                .count(),
            4
        );
    }

    #[test]
    fn unknown_create_outcome_reconciles_by_metadata_without_a_second_create() {
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().unknown_create = true;
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "issue", 0, "{}");
        let progress = process_with(&processor, &facts, fresh_progress()).unwrap();
        assert!(progress.finalized);
        let calls = provider.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with("create:"))
                .count(),
            1
        );
        assert!(calls.contains(&"find:inv-1:h001".to_owned()));
        assert!(evidence
            .calls()
            .contains(&"retain-stripe:inv-1:in_test_1".to_owned()));
    }

    #[test]
    fn unreconciled_unknown_create_goes_to_attention_not_retry() {
        let provider = FakeProvider::new();
        {
            let mut state = provider.state.lock().unwrap();
            state.unknown_create = true;
            state.create_found = false;
        }
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        let processor = concrete(&provider, &evidence);
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.attention, 1);
        assert!(repo
            .log()
            .iter()
            .any(|entry| entry.contains(":attention:")
                && entry.ends_with(RECONCILIATION_REQUIRED_CODE)));
        assert_eq!(
            provider
                .calls()
                .iter()
                .filter(|call| call.starts_with("create:"))
                .count(),
            1
        );
    }

    #[test]
    fn unrecorded_unknown_line_fails_reconciliation_without_finalizing() {
        let provider = FakeProvider::new();
        {
            let mut state = provider.state.lock().unwrap();
            state.unknown_line = true;
            state.line_recorded = false;
        }
        let evidence = FakeEvidence::new(
            job_invoice("manual", Some("in_test_1")),
            job_account("manual"),
        );
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "issue", 0, "{}");
        let error = process_with(&processor, &facts, fresh_progress()).unwrap_err();
        assert_eq!(error.code, RECONCILIATION_REQUIRED_CODE);
        let calls = provider.calls();
        assert_eq!(calls.iter().filter(|c| c.starts_with("line:")).count(), 1);
        assert!(!calls.iter().any(|c| c.starts_with("finalize:")));
    }

    #[test]
    fn paid_invoice_void_is_immutable_and_live_objects_are_rejected() {
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().status = "paid".into();
        let evidence = FakeEvidence::new(
            job_invoice("manual", Some("in_test_1")),
            job_account("manual"),
        );
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "void", 0, "{}");
        let error = process_with(&processor, &facts, fresh_progress()).unwrap_err();
        assert_eq!(error.code, PAID_IMMUTABLE_CODE);
        assert!(!provider.calls().iter().any(|c| c.starts_with("void:")));
        let provider = FakeProvider::new();
        {
            let mut state = provider.state.lock().unwrap();
            state.status = "open".into();
            state.test_object = false;
        }
        let processor = concrete(&provider, &evidence);
        let error = process_with(&processor, &facts, fresh_progress()).unwrap_err();
        assert_eq!(error.code, TEST_OBJECT_REQUIRED_CODE);
        assert!(!provider.calls().iter().any(|c| c.starts_with("void:")));
    }

    #[test]
    fn draft_total_mismatch_blocks_configure_and_finalize() {
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().total = Some(999);
        let evidence = FakeEvidence::new(
            job_invoice("manual", Some("in_test_1")),
            job_account("manual"),
        );
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "issue", 0, "{}");
        let mut progress = fresh_progress();
        progress.items = 2;
        let error = process_with(&processor, &facts, progress).unwrap_err();
        assert_eq!(error.code, TOTAL_MISMATCH_CODE);
        assert!(mutations(&provider.calls()).is_empty());
    }

    #[test]
    fn unknown_void_and_pause_outcomes_reconcile_from_provider_readback() {
        let provider = FakeProvider::new();
        {
            let mut state = provider.state.lock().unwrap();
            state.status = "open".into();
            state.unknown_void = true;
        }
        let evidence = FakeEvidence::new(
            job_invoice("manual", Some("in_test_1")),
            job_account("manual"),
        );
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "void", 0, "{}");
        process_with(&processor, &facts, fresh_progress()).unwrap();
        assert_eq!(
            mutations(&provider.calls()).as_slice(),
            ["void:erpx-void-inv-1"]
        );
        assert!(evidence
            .calls()
            .contains(&"mirror:inv-1:void:draft".to_owned()));
        let provider = FakeProvider::new();
        {
            let mut state = provider.state.lock().unwrap();
            state.status = "open".into();
            state.unknown_pause = true;
        }
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "manual", 0, "{}");
        process_with(&processor, &facts, fresh_progress()).unwrap();
        assert_eq!(
            mutations(&provider.calls()).as_slice(),
            ["pause:erpx-manual-job-1"]
        );
        assert_eq!(provider.state.lock().unwrap().auto_advance, Some(false));
    }

    #[test]
    fn unknown_collect_without_auto_advance_goes_to_attention() {
        let provider = FakeProvider::new();
        {
            let mut state = provider.state.lock().unwrap();
            state.unknown_advance = true;
            state.auto_advance = Some(false);
        }
        let evidence = FakeEvidence::new(
            job_invoice("auto", Some("in_test_1")),
            job_account("auto"),
        );
        let processor = concrete(&provider, &evidence);
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.completed, 0);
        assert_eq!(outcome.attention, 1);
        assert!(repo
            .log()
            .iter()
            .any(|entry| entry.contains(":attention:")
                && entry.ends_with(RECONCILIATION_REQUIRED_CODE)));
        assert_eq!(
            provider
                .calls()
                .iter()
                .filter(|call| call.starts_with("advance:"))
                .count(),
            1
        );
        assert!(!repo.log().iter().any(|entry| entry == "complete:job-1"));
        assert!(!evidence
            .calls()
            .iter()
            .any(|call| call.starts_with("mirror:")));
    }

    fn masked_card() -> MaskedCard {
        MaskedCard {
            id: "pm_test_1".into(),
            brand: "visa".into(),
            last4: "4242".into(),
            exp_month: 12,
            exp_year: 2030,
            test_object: true,
        }
    }

    const MASKED_CARD_JSON: &str =
        "{\"id\":\"pm_test_1\",\"brand\":\"visa\",\"last4\":\"4242\",\"exp_month\":12,\"exp_year\":2030}";

    #[test]
    fn drain_runs_advance_card_sync_jobs_events_and_mirror_sweeps_in_ts_order() {
        let mut repo = FakeRepo::new(vec![job("job-1", "issue", 0, "{}")]);
        repo.events = vec![BillingEventFacts {
            id: "evt-1".into(),
            payload_json: "{\"type\":\"invoice.paid\",\"data\":{\"object\":{\"id\":\"in_test_1\"}}}"
                .into(),
            attempts: 0,
        }]
        .into();
        repo.event_invoices = vec!["inv-1".into()];
        repo.stale = vec!["inv-2".into()];
        repo.paid_target = vec!["inv-3".into()];
        let processor = FakeProcessor::ok();
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.completed, 1);
        assert_eq!(outcome.events_applied, 1);
        assert_eq!(outcome.events_rescheduled, 0);
        assert_eq!(outcome.mirrored, 3);
        assert_eq!(
            processor.calls().as_slice(),
            [
                "sync-card:h001",
                "mirror:h001:inv-1",
                "mirror:h001:inv-2",
                "mirror:h001:inv-3",
            ]
        );
        let log = repo.log();
        assert_eq!(log[1], format!("advance:h001:{NOW}"));
        assert_eq!(log[6], format!("events:h001:{NOW}"));
        assert_eq!(log[7], "event-invoices:h001:in_test_1");
        assert_eq!(log[8], format!("apply-event:evt-1:{NOW}"));
        assert_eq!(log[9], format!("stale:h001:{}", NOW - STALE_MIRROR_MILLIS));
        assert_eq!(
            log[10],
            format!("paid-target:h001:{}", NOW - PAID_TARGET_MIRROR_MILLIS)
        );
        assert_eq!(log[11], "unlock:billing:h001");
    }

    #[test]
    fn failed_event_mirror_reschedules_event_and_sweep_continues() {
        let mut repo = FakeRepo::new(vec![]);
        repo.events = vec![BillingEventFacts {
            id: "evt-1".into(),
            payload_json: "{\"type\":\"invoice.paid\",\"data\":{\"object\":{\"id\":\"in_test_1\"}}}"
                .into(),
            attempts: 0,
        }]
        .into();
        repo.event_invoices = vec!["inv-1".into()];
        repo.stale = vec!["inv-2".into()];
        let mut processor = FakeProcessor::ok();
        processor.mirror_fails = true;
        let outcome = drain(&mut repo, &processor, 25).unwrap();
        assert_eq!(outcome.events_applied, 0);
        assert_eq!(outcome.events_rescheduled, 1);
        assert_eq!(outcome.mirrored, 0);
        let log = repo.log();
        assert!(log.contains(&format!(
            "reschedule-event:evt-1:{}:{EVENT_RECONCILIATION_CODE}",
            NOW + EVENT_RETRY_MILLIS
        )));
        assert!(!log.iter().any(|entry| entry.starts_with("apply-event:")));
        assert!(processor.calls().contains(&"mirror:h001:inv-2".to_owned()));
    }

    #[test]
    fn setup_intent_retains_state_and_verified_card_only() {
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().payment_card = Some(masked_card());
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        let processor = concrete(&provider, &evidence);
        block_on(processor.process_setup_intent("h001", "seti_1")).unwrap();
        let calls = evidence.calls();
        assert!(calls.contains(&"retain-setup-state:h001:succeeded".to_owned()));
        assert!(calls
            .iter()
            .any(|call| call == &format!("retain-setup-card:h001:{MASKED_CARD_JSON}")));
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().setup_customer_id = Some("cus_other".into());
        let processor = concrete(&provider, &evidence);
        let error =
            block_on(processor.process_setup_intent("h001", "seti_1")).unwrap_err();
        assert_eq!(error.code, "SETUP_CUSTOMER_MISMATCH");
        assert_eq!(
            evidence
                .calls()
                .iter()
                .filter(|call| call.starts_with("retain-setup-state:"))
                .count(),
            1
        );
    }

    #[test]
    fn card_sync_retains_masked_default_card_only_when_changed() {
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().default_card = Some(masked_card());
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        evidence.state.lock().unwrap().current_card = CurrentCardFacts {
            customer_id: Some("cus_test_1".into()),
            card_json: Some(
                "{\"id\":\"pm_old\",\"brand\":\"visa\",\"last4\":\"1111\",\"exp_month\":1,\"exp_year\":2029}"
                    .into(),
            ),
        };
        let processor = concrete(&provider, &evidence);
        block_on(processor.sync_current_card("h001")).unwrap();
        assert!(evidence
            .calls()
            .iter()
            .any(|call| call == &format!("retain-card:h001:{MASKED_CARD_JSON}")));
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        evidence.state.lock().unwrap().current_card = CurrentCardFacts {
            customer_id: Some("cus_test_1".into()),
            card_json: Some(MASKED_CARD_JSON.into()),
        };
        let processor = concrete(&provider, &evidence);
        block_on(processor.sync_current_card("h001")).unwrap();
        assert!(!evidence
            .calls()
            .iter()
            .any(|call| call.starts_with("retain-card:")));
    }

    #[test]
    fn live_setup_and_card_objects_are_rejected_without_retaining() {
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().setup_test_object = false;
        provider.state.lock().unwrap().payment_card = Some(masked_card());
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        let processor = concrete(&provider, &evidence);
        let error =
            block_on(processor.process_setup_intent("h001", "seti_1")).unwrap_err();
        assert_eq!(error.code, TEST_OBJECT_REQUIRED_CODE);
        assert!(!evidence
            .calls()
            .iter()
            .any(|call| call.starts_with("retain-setup-")));
        let provider = FakeProvider::new();
        let mut live_card = masked_card();
        live_card.test_object = false;
        provider.state.lock().unwrap().payment_card = Some(live_card);
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        let processor = concrete(&provider, &evidence);
        let error =
            block_on(processor.process_setup_intent("h001", "seti_1")).unwrap_err();
        assert_eq!(error.code, TEST_OBJECT_REQUIRED_CODE);
        assert!(evidence
            .calls()
            .contains(&"retain-setup-state:h001:succeeded".to_owned()));
        assert!(!evidence
            .calls()
            .iter()
            .any(|call| call.starts_with("retain-setup-card:")));
        let provider = FakeProvider::new();
        let mut live_card = masked_card();
        live_card.test_object = false;
        provider.state.lock().unwrap().default_card = Some(live_card);
        let evidence = FakeEvidence::new(job_invoice("manual", None), job_account("manual"));
        evidence.state.lock().unwrap().current_card = CurrentCardFacts {
            customer_id: Some("cus_test_1".into()),
            card_json: Some(MASKED_CARD_JSON.into()),
        };
        let processor = concrete(&provider, &evidence);
        let error = block_on(processor.sync_current_card("h001")).unwrap_err();
        assert_eq!(error.code, TEST_OBJECT_REQUIRED_CODE);
        assert!(!evidence
            .calls()
            .iter()
            .any(|call| call.starts_with("retain-card:")));
    }

    #[test]
    fn mirror_by_id_uses_fresh_facts_and_rejects_foreign_holding() {
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().status = "open".into();
        let evidence = FakeEvidence::new(
            job_invoice("manual", Some("in_test_1")),
            job_account("manual"),
        );
        let processor = concrete(&provider, &evidence);
        block_on(processor.mirror_invoice_by_id(
            "h001",
            "inv-1",
            TimestampMillis::new(NOW),
        ))
        .unwrap();
        let calls = evidence.calls();
        assert!(calls.contains(&"invoice-by-id:h001:inv-1".to_owned()));
        assert!(calls.contains(&"mirror:inv-1:open:draft".to_owned()));
        let error = block_on(processor.mirror_invoice_by_id(
            "h002",
            "inv-1",
            TimestampMillis::new(NOW),
        ))
        .unwrap_err();
        assert_eq!(error.code, "BILLING_JOB_FACTS_INVALID");
    }

    #[test]
    fn target_ledger_unavailable_blocks_all_kinds_before_provider_effects() {
        for kind in ["issue", "void", "manual"] {
            let provider = FakeProvider::new();
            provider.state.lock().unwrap().status = "open".into();
            let mut invoice = job_invoice("manual", Some("in_test_1"));
            invoice.rating_model = "target".into();
            let evidence = FakeEvidence::new(invoice, job_account("manual"));
            evidence.state.lock().unwrap().finance_ready = false;
            let processor = concrete(&provider, &evidence);
            let facts = job("job-1", kind, 0, "{}");
            let error = process_with(&processor, &facts, fresh_progress()).unwrap_err();
            assert_eq!(error.code, "TEST_FINANCE_LEDGER_UNAVAILABLE");
            assert!(provider.calls().is_empty());
        }
        let provider = FakeProvider::new();
        provider.state.lock().unwrap().status = "open".into();
        let evidence = FakeEvidence::new(
            job_invoice("manual", Some("in_test_1")),
            job_account("manual"),
        );
        evidence.state.lock().unwrap().finance_ready = false;
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "void", 0, "{}");
        process_with(&processor, &facts, fresh_progress()).unwrap();
        assert_eq!(
            mutations(&provider.calls()).as_slice(),
            ["void:erpx-void-inv-1"]
        );
    }

    #[test]
    fn mirror_failure_replay_does_not_duplicate_advance_or_pause() {
        let provider = FakeProvider::new();
        {
            let mut state = provider.state.lock().unwrap();
            state.status = "open".into();
            state.auto_advance = Some(false);
        }
        let evidence = FakeEvidence::new(
            job_invoice("auto", Some("in_test_1")),
            job_account("auto"),
        );
        evidence.state.lock().unwrap().mirror_fails = true;
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "issue", 0, "{}");
        let progress = JobProgress {
            items: 2,
            finalized: true,
            operation_at: Some(NOW),
            ..JobProgress::default()
        };
        process_with(&processor, &facts, progress.clone()).unwrap_err();
        assert_eq!(
            provider
                .calls()
                .iter()
                .filter(|call| call.starts_with("advance:"))
                .count(),
            1
        );
        evidence.state.lock().unwrap().mirror_fails = false;
        process_with(&processor, &facts, progress).unwrap();
        assert_eq!(
            provider
                .calls()
                .iter()
                .filter(|call| call.starts_with("advance:"))
                .count(),
            1
        );
        assert!(!provider
            .calls()
            .iter()
            .any(|call| call.starts_with("send:")));
        let provider = FakeProvider::new();
        {
            let mut state = provider.state.lock().unwrap();
            state.status = "open".into();
            state.auto_advance = Some(true);
        }
        let evidence = FakeEvidence::new(
            job_invoice("manual", Some("in_test_1")),
            job_account("manual"),
        );
        evidence.state.lock().unwrap().mirror_fails = true;
        let processor = concrete(&provider, &evidence);
        let facts = job("job-1", "manual", 0, "{}");
        process_with(&processor, &facts, fresh_progress()).unwrap_err();
        evidence.state.lock().unwrap().mirror_fails = false;
        process_with(&processor, &facts, fresh_progress()).unwrap();
        assert_eq!(
            provider
                .calls()
                .iter()
                .filter(|call| call.starts_with("pause:"))
                .count(),
            1
        );
    }
}
