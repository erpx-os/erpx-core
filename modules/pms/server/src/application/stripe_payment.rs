//! Native PMS counter-Stripe payment orchestration.
//!
//! Ports retained TS `application/pms-stripe.ts` counter leg: create +
//! PromptPay QR, status reconcile, drain, refund request/process/recovery
//! and the Finance refund list. The repository owns only PMS rows under the
//! caller's transaction; provider, verified-time, money-capture and purchase
//! authority are caller ports. This owner mints no credential, provider
//! result, permission or Finance journal; effects are declarative.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::refund::{PmsRefundEffects, PmsRefundPart, apply_refund_settle, reserve_refund};
use crate::domain::room_board::{PmsBoardActor, PmsRecord, record_not_found};
use crate::domain::stripe_payment::{
    COUNTER_TTL_MS, CounterCreateInput, CounterIntentFacts, CounterPaymentRow, CounterRefundFacts,
    DRAIN_LOOKBACK_MS, DRAIN_MAX_AGE_MS, apply_counter_receipt, finance_rows_visible,
    payment_not_found, pocket_of, provider_mismatch, require_cashier, require_failed_recovery,
    require_guest_open, require_intent_matches, require_key_fresh, require_pos_ready,
    require_promptpay_qr, require_property_ready, require_provider_refund_matches,
    require_qr_issuable, require_recoverable, require_refund_processable,
    require_refund_requestable, require_scope, validate_create,
};
use crate::domain::stripe_refund::provider_unavailable;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Verified Stripe transport for counter PromptPay/refunds. Composition
/// binds the POS Stripe caller; the domain re-checks every returned fact.
pub trait CounterPaymentProvider: Send + Sync {
    fn create_promptpay<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError>;
    fn intent<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError>;
    fn cancel_intent<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, (), BusinessError>;
    fn create_refund<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError>;
    fn provider_refund<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
        refund_id: &'a str,
    ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError>;
}

/// Fail-closed provider until composition binds the verified transport.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableCounterPaymentProvider;
impl CounterPaymentProvider for UnavailableCounterPaymentProvider {
    fn create_promptpay<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
        Box::pin(async { Err(provider_unavailable()) })
    }
    fn intent<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
        Box::pin(async { Err(provider_unavailable()) })
    }
    fn cancel_intent<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async { Err(provider_unavailable()) })
    }
    fn create_refund<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
        Box::pin(async { Err(provider_unavailable()) })
    }
    fn provider_refund<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
        _refund_id: &'a str,
    ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
        Box::pin(async { Err(provider_unavailable()) })
    }
}

/// Verified `payment_intent.succeeded` time lookup (never a local time).
pub trait CounterVerifiedTime: Send + Sync {
    fn verified_time<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
        intent_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, i64, BusinessError>;
}
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableCounterVerifiedTime;
impl CounterVerifiedTime for UnavailableCounterVerifiedTime {
    fn verified_time<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
        _intent_id: &'a str,
        _now: i64,
    ) -> PmsBoardFuture<'a, i64, BusinessError> {
        Box::pin(async { Err(provider_unavailable()) })
    }
}

/// Retained standalone money-capture port. The create facade now runs
/// the capture on the repository unit (`capture_request_money`) so the
/// insert and capture share one transaction; this port type remains for
/// compatibility with existing composition bindings.
pub trait CounterMoneyCapture: Send + Sync {
    fn capture<'a>(
        &'a self,
        actor: &'a PmsBoardActor,
        property_id: &'a str,
        key: &'a str,
        amount_minor: i64,
        business_date: &'a str,
    ) -> PmsBoardFuture<'a, (), BusinessError>;
}
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableCounterMoneyCapture;
impl CounterMoneyCapture for UnavailableCounterMoneyCapture {
    fn capture<'a>(
        &'a self,
        _actor: &'a PmsBoardActor,
        _property_id: &'a str,
        _key: &'a str,
        _amount_minor: i64,
        _business_date: &'a str,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async { Err(provider_unavailable()) })
    }
}

/// Settle-existing/purchase authority guard (TS transaction purchase).
pub trait CounterPurchaseGuard: Send + Sync {
    fn require_purchase<'a>(
        &'a self,
        company_id: &'a str,
        property_id: Option<&'a str>,
        permission: Option<&'a str>,
        now: i64,
    ) -> PmsBoardFuture<'a, (), BusinessError>;
}
#[derive(Clone, Copy, Debug, Default)]
pub struct AllowCounterPurchaseGuard;
impl CounterPurchaseGuard for AllowCounterPurchaseGuard {
    fn require_purchase<'a>(
        &'a self,
        _company_id: &'a str,
        _property_id: Option<&'a str>,
        _permission: Option<&'a str>,
        _now: i64,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// Property snapshot facts the create/reconcile paths read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterPropertyFacts {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub state: String,
    pub currency: String,
    pub business_date: String,
    pub version: i64,
    pub online_approved: bool,
    pub tax_bps: i64,
    pub advance_tax: bool,
    pub edc_account: String,
}

/// One Finance-list row (`readPmsStripePayments15`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterFinanceRow {
    pub id: String,
    pub property_id: String,
    pub guest_account_id: String,
    pub amount_minor: i64,
    pub refund_amount_minor: Option<i64>,
    pub refund_state: String,
    pub last_error: Option<String>,
    pub refund_reason: Option<String>,
    pub payer_email: Option<String>,
}

pub trait CounterPaymentRepository: Send {
    type Error: From<BusinessError> + Send + std::fmt::Debug;
    fn by_key<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsBoardFuture<'a, Option<(String, String)>, Self::Error>;
    fn property<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPropertyFacts>, Self::Error>;
    fn guest_state<'a>(
        &'a mut self,
        property_id: &'a str,
        guest_account_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error>;
    fn pos_connection<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<(String, bool)>, Self::Error>;
    fn pos_clearing<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error>;
    fn insert_payment<'a>(
        &'a mut self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn by_id<'a>(
        &'a mut self,
        id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error>;
    fn by_id_company<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error>;
    fn bind_qr<'a>(
        &'a mut self,
        id: &'a str,
        provider_id: &'a str,
        qr: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn mark_received<'a>(&'a mut self, id: &'a str, at: i64)
    -> PmsBoardFuture<'a, (), Self::Error>;
    fn mark_succeeded_at<'a>(
        &'a mut self,
        id: &'a str,
        at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn property_of<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error>;
    fn locked<'a>(
        &'a mut self,
        id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error>;
    fn locked_company<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error>;
    fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error>;
    fn account<'a>(
        &'a mut self,
        property_id: &'a str,
        account_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error>;
    fn save_account<'a>(
        &'a mut self,
        account: &'a PmsRecord,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn insert_entry<'a>(
        &'a mut self,
        property_id: &'a str,
        entry: &'a PmsRecord,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn bump_property<'a>(
        &'a mut self,
        property_id: &'a str,
        version: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn mark_unallocated<'a>(
        &'a mut self,
        entry_id: &'a str,
        received_at: i64,
        amount: i64,
        now: i64,
        id: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn mark_succeeded<'a>(
        &'a mut self,
        entry_id: &'a str,
        received_at: i64,
        now: i64,
        id: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn mark_cancelled_requested<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn mark_cancelled<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn pending_ids<'a>(
        &'a mut self,
        updated_before: i64,
        expires_after: i64,
    ) -> PmsBoardFuture<'a, Vec<String>, Self::Error>;
    fn refund_queue_ids<'a>(&'a mut self) -> PmsBoardFuture<'a, Vec<String>, Self::Error>;
    fn clear_error<'a>(&'a mut self, id: &'a str) -> PmsBoardFuture<'a, (), Self::Error>;
    fn set_error<'a>(
        &'a mut self,
        id: &'a str,
        message: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn remaining_receipt<'a>(
        &'a mut self,
        property_id: &'a str,
        guest_account_id: &'a str,
        pocket: &'a str,
        entry_id: &'a str,
    ) -> PmsBoardFuture<'a, i64, Self::Error>;
    fn request_refund_mark<'a>(
        &'a mut self,
        id: &'a str,
        amount: i64,
        reason: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn insert_refund_attempt<'a>(
        &'a mut self,
        row: &'a CounterPaymentRow,
        refund_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn bind_refund<'a>(
        &'a mut self,
        id: &'a str,
        refund_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn fail_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn fail_refund<'a>(&'a mut self, id: &'a str, now: i64) -> PmsBoardFuture<'a, (), Self::Error>;
    fn processing_refund<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn processing_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        state: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn succeed_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn succeed_refund<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn recover_failed<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn recover_mark<'a>(
        &'a mut self,
        id: &'a str,
        payer_email: Option<&'a str>,
        note: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
    fn finance_rows<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<CounterFinanceRow>, Self::Error>;
    /// Finance money-capture statement for a new counter request (TS
    /// `snapshotMoney(...).statement.run()`), executed on this
    /// repository's own unit so the insert and the capture commit or
    /// roll back together. The PostgreSQL adapter fail-closes; the
    /// composition wrapper overrides with the Finance producer port on
    /// the same connection (the `capture_money_quotes` precedent).
    fn capture_request_money<'a>(
        &'a mut self,
        company_id: &'a str,
        key: &'a str,
        amount_minor: i64,
        business_date: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error>;
}

/// The retained `visible()` payload: camelCase keys exactly as TS emits,
/// `qrData` present only while the row is `pending` (see `visible()`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterCreateResult {
    pub id: String,
    pub state: String,
    pub kind: String,
    pub amount_minor: i64,
    pub qr_data: Option<String>,
    pub expires_at: i64,
    pub entry_id: Option<String>,
    pub refund_state: Option<String>,
    pub payer_email_provided: bool,
}

fn visible(row: &CounterPaymentRow) -> CounterCreateResult {
    CounterCreateResult {
        id: row.id.clone(),
        state: row.state.clone(),
        kind: row.kind.clone(),
        amount_minor: row.amount_minor,
        qr_data: if row.state == "pending" {
            row.qr_data.clone()
        } else {
            None
        },
        expires_at: row.expires_at,
        entry_id: row.entry_id.clone(),
        refund_state: row.refund_state.clone(),
        payer_email_provided: row.payer_email.as_deref().is_some_and(|v| !v.is_empty()),
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn truncate_error(message: &str) -> String {
    message.chars().take(100).collect()
}

fn sha256_hex(value: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(value.as_bytes()))
}

/// Retained `createPmsStripePayment` facade: compute the canonical and
/// legacy SHA-256 request digests exactly as TS (`hash(JSON.stringify(
/// {actor, company, input}))` over canonicalized then legacy inputs) and
/// delegate to [`create_counter_payment`]. Composition still owns the
/// session/actor, the purchased transaction, the verified Stripe
/// transport and the live-mode flag; the Finance money capture runs on
/// the repository unit via `capture_request_money`.
#[allow(clippy::too_many_arguments)]
pub async fn create_pms_stripe_payment<R, P, G>(
    repository: &mut R,
    provider: &P,
    guard: &G,
    actor: &PmsBoardActor,
    key: &str,
    input: &CounterCreateInput,
    live_enabled: bool,
    now: i64,
) -> Result<CounterCreateResult, R::Error>
where
    R: CounterPaymentRepository,
    P: CounterPaymentProvider,
    G: CounterPurchaseGuard,
{
    let digest = sha256_hex(&crate::domain::stripe_payment::digest_payload(
        &actor.user_id,
        &actor.company_id,
        &crate::domain::stripe_payment::canonical_input_json(input),
    ));
    let legacy_digest = sha256_hex(&crate::domain::stripe_payment::digest_payload(
        &actor.user_id,
        &actor.company_id,
        &crate::domain::stripe_payment::legacy_input_json(input),
    ));
    create_counter_payment(
        repository,
        provider,
        guard,
        actor,
        key,
        input,
        &digest,
        &legacy_digest,
        live_enabled,
        now,
    )
    .await
}

/// Create one counter payment then ensure its PromptPay QR. `digest` and
/// `legacy_digest` are the retained canonical/legacy request hashes bound
/// by composition (Finance hashing stays with its owner).
#[allow(clippy::too_many_arguments)]
pub async fn create_counter_payment<R, P, G>(
    repository: &mut R,
    provider: &P,
    guard: &G,
    actor: &PmsBoardActor,
    key: &str,
    input: &CounterCreateInput,
    digest: &str,
    legacy_digest: &str,
    live_enabled: bool,
    now: i64,
) -> Result<CounterCreateResult, R::Error>
where
    R: CounterPaymentRepository,
    P: CounterPaymentProvider,
    G: CounterPurchaseGuard,
{
    require_cashier(actor)?;
    validate_create(key, input)?;
    // Retained TS order: the purchased transaction wraps the whole
    // create (capability checks + `pms.cashier` provider authority run
    // before the snapshot load), then snapshot + scope, then the
    // idempotency replay decision. A replay therefore still requires an
    // in-scope property, exactly as a fresh request does.
    guard
        .require_purchase(
            &actor.company_id,
            Some(&input.property_id),
            Some("pms.cashier"),
            now,
        )
        .await?;
    let property = repository
        .property(&input.property_id)
        .await?
        .ok_or_else(crate::domain::stripe_payment::scope_not_found)?;
    require_scope(actor, &property.company_id, &property.branch_id)?;
    let id = if let Some((existing_id, stored_hash)) = repository.by_key(key).await? {
        require_key_fresh(&stored_hash, digest, legacy_digest)?;
        existing_id
    } else {
        // Property readiness precedes the guest-record load, so a missing
        // guest record cannot mask the online-accounting / not-ready 409s.
        require_property_ready(
            property.online_approved,
            &property.state,
            &property.currency,
        )?;
        let guest_state = repository
            .guest_state(&property.id, &input.guest_account_id)
            .await?
            .ok_or_else(record_not_found)?;
        require_guest_open(&guest_state)?;
        let connection = repository.pos_connection(&actor.company_id).await?;
        let (account_id, livemode) = match &connection {
            Some((account, live)) => (Some(account.as_str()), *live),
            None => (None, false),
        };
        require_pos_ready(account_id, livemode, live_enabled)?;
        let clearing = repository
            .pos_clearing(&actor.company_id)
            .await?
            .unwrap_or_else(|| property.edc_account.clone());
        let payer_email = if input.payer_email.is_empty() {
            None
        } else {
            Some(input.payer_email.clone())
        };
        let row = CounterPaymentRow {
            id: key.to_owned(),
            request_hash: digest.to_owned(),
            property_id: input.property_id.clone(),
            guest_account_id: input.guest_account_id.clone(),
            company_id: actor.company_id.clone(),
            account_id: account_id.unwrap_or_default().to_owned(),
            livemode,
            kind: input.kind.clone(),
            amount_minor: input.amount_minor,
            payer_email,
            provider_id: None,
            qr_data: None,
            state: "requested".into(),
            expires_at: now + COUNTER_TTL_MS,
            entry_id: None,
            refund_state: None,
            refund_amount_minor: None,
            refund_reason: None,
            refund_requested_by: None,
            refund_id: None,
            clearing_account: clearing,
            provider_succeeded_at: None,
            refund_reserved: false,
            refund_liability_posted: false,
            refund_generation: 0,
            refund_approved_by: None,
            refund_reason_text: None,
            created_by: actor.user_id.clone(),
            created_at: now,
        };
        repository.insert_payment(&row).await?;
        repository
            .capture_request_money(
                &actor.company_id,
                key,
                row.amount_minor,
                &property.business_date,
            )
            .await?;
        key.to_owned()
    };
    ensure_counter_qr(repository, provider, guard, &id, now, None).await
}

/// Ensure the PromptPay QR for a `requested` row; otherwise return visible.
pub async fn ensure_counter_qr<R, P, G>(
    repository: &mut R,
    provider: &P,
    guard: &G,
    id: &str,
    now: i64,
    _unused: Option<()>,
) -> Result<CounterCreateResult, R::Error>
where
    R: CounterPaymentRepository,
    P: CounterPaymentProvider,
    G: CounterPurchaseGuard,
{
    let row = repository.by_id(id).await?.ok_or_else(payment_not_found)?;
    if row.state != "requested" || row.provider_id.is_some() {
        return Ok(visible(&row));
    }
    guard
        .require_purchase(&row.company_id, Some(&row.property_id), None, now)
        .await?;
    require_qr_issuable(&row, now)?;
    let intent = provider.create_promptpay(&row).await?;
    let qr = require_promptpay_qr(&intent)?.to_owned();
    repository.bind_qr(id, &intent.id, &qr, now).await?;
    let mut updated = row.clone();
    updated.provider_id = Some(intent.id);
    updated.qr_data = Some(qr);
    updated.state = "pending".into();
    Ok(visible(&updated))
}

#[derive(Clone, Debug, Default)]
pub struct CounterReconcileOutcome {
    pub effects: PmsRefundEffects,
    pub entry_id: Option<String>,
}

/// Reconcile one counter payment against its verified provider intent.
#[allow(clippy::too_many_arguments)]
pub async fn reconcile_counter_payment<R, P, T, G>(
    repository: &mut R,
    provider: &P,
    verified_time: &T,
    guard: &G,
    id: &str,
    now: i64,
    entry_id: &str,
) -> Result<CounterReconcileOutcome, R::Error>
where
    R: CounterPaymentRepository,
    P: CounterPaymentProvider,
    T: CounterVerifiedTime,
    G: CounterPurchaseGuard,
{
    let row = match repository.by_id(id).await? {
        Some(row) if matches!(row.state.as_str(), "pending" | "requested" | "cancelled") => row,
        _ => return Ok(CounterReconcileOutcome::default()),
    };
    guard
        .require_purchase(&row.company_id, Some(&row.property_id), None, now)
        .await?;
    let Some(provider_id) = row.provider_id.clone() else {
        if row.state == "requested" && row.expires_at <= now {
            repository.mark_cancelled_requested(id, now).await?;
        }
        return Ok(CounterReconcileOutcome::default());
    };
    let intent = provider.intent(&row).await?;
    if intent.status == "succeeded" {
        require_intent_matches(&row, &intent)?;
        repository.mark_received(id, now).await?;
        let succeeded_at = verified_time.verified_time(&row, &provider_id, now).await?;
        repository.mark_succeeded_at(id, succeeded_at).await?;
        repository.write_context().await?;
        let current = match repository.locked(id).await? {
            Some(current) if current.state != "succeeded" && current.state != "refund_review" => {
                current
            }
            _ => return Ok(CounterReconcileOutcome::default()),
        };
        let property = repository
            .property(&current.property_id)
            .await?
            .ok_or_else(record_not_found)?;
        let mut account = repository
            .account(&current.property_id, &current.guest_account_id)
            .await?
            .ok_or_else(record_not_found)?;
        let mut effects = PmsRefundEffects::default();
        let late = current.state == "cancelled"
            || current.provider_succeeded_at.unwrap_or(now) >= current.expires_at;
        let entry = apply_counter_receipt(
            &mut account,
            &current,
            entry_id,
            &property.business_date,
            property.tax_bps,
            property.advance_tax,
            late,
            now,
            &mut effects,
        )?;
        repository.save_account(&account).await?;
        repository
            .insert_entry(&current.property_id, &entry)
            .await?;
        if late {
            repository
                .mark_unallocated(entry_id, now, current.amount_minor, now, id)
                .await?;
        } else {
            repository
                .bump_property(&current.property_id, property.version, now)
                .await?;
            repository.mark_succeeded(entry_id, now, now, id).await?;
        }
        return Ok(CounterReconcileOutcome {
            effects,
            entry_id: Some(entry_id.to_owned()),
        });
    }
    if intent.status == "canceled" {
        repository.mark_cancelled(id, now).await?;
        return Ok(CounterReconcileOutcome::default());
    }
    if now >= row.expires_at || intent.status == "requires_payment_method" {
        provider.cancel_intent(&row).await?;
        // One bounded recursion mirrors TS: re-read once after cancel.
        if let Some(fresh) = repository.by_id(id).await?
            && (fresh.state == "pending" || fresh.state == "requested")
            && let Ok(intent) = provider.intent(&fresh).await
            && intent.status == "canceled"
        {
            repository.mark_cancelled(id, now).await?;
        }
    }
    Ok(CounterReconcileOutcome::default())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CounterDrainReport {
    pub processed: usize,
    pub failed: usize,
}

/// Drain due counter payments then the approved refund queue (TS order).
pub async fn drain_counter_payments<R, P, T, G>(
    repository: &mut R,
    provider: &P,
    verified_time: &T,
    guard: &G,
    now: i64,
    entry_id: &str,
) -> Result<CounterDrainReport, R::Error>
where
    R: CounterPaymentRepository,
    P: CounterPaymentProvider,
    T: CounterVerifiedTime,
    G: CounterPurchaseGuard,
{
    let mut report = CounterDrainReport::default();
    for id in repository
        .pending_ids(now - DRAIN_LOOKBACK_MS, now - DRAIN_MAX_AGE_MS)
        .await?
    {
        match reconcile_counter_payment(
            repository,
            provider,
            verified_time,
            guard,
            &id,
            now,
            entry_id,
        )
        .await
        {
            Ok(_) => {
                repository.clear_error(&id).await?;
                report.processed += 1;
            }
            Err(error) => {
                let message = truncate_error(&format!("{error:?}"));
                let _ = repository.set_error(&id, &message).await;
                report.failed += 1;
            }
        }
    }
    for id in repository.refund_queue_ids().await? {
        match process_counter_refund(repository, provider, guard, &id, now).await {
            Ok(_) => {
                repository.clear_error(&id).await?;
                report.processed += 1;
            }
            Err(error) => {
                let message = truncate_error(&format!("{error:?}"));
                let _ = repository.set_error(&id, &message).await;
                report.failed += 1;
            }
        }
    }
    Ok(report)
}

/// Request one counter refund: reserve the original receipt, then mark.
pub async fn request_counter_refund<R, G>(
    repository: &mut R,
    guard: &G,
    actor: &PmsBoardActor,
    payment_id: &str,
    amount_minor: i64,
    reason: &str,
    now: i64,
) -> Result<(String, String), R::Error>
where
    R: CounterPaymentRepository,
    G: CounterPurchaseGuard,
{
    require_cashier(actor)?;
    let property_id = repository
        .property_of(payment_id, &actor.company_id)
        .await?
        .ok_or_else(payment_not_found)?;
    let property = repository
        .property(&property_id)
        .await?
        .ok_or_else(crate::domain::stripe_payment::scope_not_found)?;
    require_scope(actor, &property.company_id, &property.branch_id)?;
    guard
        .require_purchase(
            &actor.company_id,
            Some(&property_id),
            Some("pms.cashier"),
            now,
        )
        .await?;
    repository.write_context().await?;
    let row = repository
        .locked_company(payment_id, &actor.company_id)
        .await?
        .ok_or_else(payment_not_found)?;
    let entry_id = row.entry_id.clone().unwrap_or_default();
    let pocket = pocket_of(&row.kind);
    let remaining = if entry_id.is_empty() {
        0
    } else {
        repository
            .remaining_receipt(&property_id, &row.guest_account_id, pocket, &entry_id)
            .await?
    };
    require_refund_requestable(actor, &row, amount_minor, reason, remaining)?;
    let mut account = repository
        .account(&property_id, &row.guest_account_id)
        .await?
        .ok_or_else(record_not_found)?;
    reserve_refund(&mut account, pocket, amount_minor, &entry_id, now)?;
    repository.save_account(&account).await?;
    repository
        .request_refund_mark(payment_id, amount_minor, reason.trim(), &actor.user_id, now)
        .await?;
    Ok((payment_id.to_owned(), "requested".into()))
}

#[derive(Clone, Debug, Default)]
pub struct CounterRefundProcessOutcome {
    pub effects: PmsRefundEffects,
    pub entry_id: Option<String>,
}

/// Process one approved counter refund against the verified provider.
pub async fn process_counter_refund<R, P, G>(
    repository: &mut R,
    provider: &P,
    guard: &G,
    id: &str,
    now: i64,
) -> Result<CounterRefundProcessOutcome, R::Error>
where
    R: CounterPaymentRepository,
    P: CounterPaymentProvider,
    G: CounterPurchaseGuard,
{
    let row = match repository.by_id(id).await? {
        Some(row)
            if matches!(
                row.refund_state.as_deref(),
                Some("approved" | "processing" | "requires_action")
            ) =>
        {
            row
        }
        _ => return Ok(CounterRefundProcessOutcome::default()),
    };
    guard
        .require_purchase(&row.company_id, Some(&row.property_id), None, now)
        .await?;
    require_refund_processable(&row)?;
    let mut refund_id = row.refund_id.clone();
    if refund_id.is_none() {
        let intent = provider.intent(&row).await?;
        if intent.status != "succeeded"
            || intent.amount_received != Some(row.amount_minor)
            || intent
                .metadata
                .get("pms_counter_payment_id")
                .map(String::as_str)
                != Some(id)
        {
            return Err(R::Error::from(conflict(
                "PMS_REFUND_PAYMENT_MISMATCH",
                "Provider payment does not match",
            )));
        }
        let created = provider.create_refund(&row).await?;
        refund_id = Some(created.id.clone());
        repository
            .insert_refund_attempt(&row, &created.id, now)
            .await?;
        repository.bind_refund(id, &created.id, now).await?;
    }
    let refund_id = refund_id.unwrap_or_default();
    let refund = provider.provider_refund(&row, &refund_id).await?;
    require_provider_refund_matches(&row, &refund)?;
    if refund.status == "failed" || refund.status == "canceled" {
        repository
            .fail_attempt(id, row.refund_generation, now)
            .await?;
        repository.fail_refund(id, now).await?;
        return Ok(CounterRefundProcessOutcome::default());
    }
    if refund.status != "succeeded" {
        let state = if refund.status == "requires_action" {
            "requires_action"
        } else {
            "processing"
        };
        repository.processing_refund(id, state, now).await?;
        repository
            .processing_attempt(id, row.refund_generation, state, now)
            .await?;
        return Ok(CounterRefundProcessOutcome::default());
    }
    repository.write_context().await?;
    let current = repository
        .locked(id)
        .await?
        .ok_or_else(|| R::Error::from(conflict("PMS_REFUND_STATE", "Refund state changed")))?;
    if current.refund_state.as_deref() == Some("succeeded") {
        return Ok(CounterRefundProcessOutcome::default());
    }
    if !matches!(
        current.refund_state.as_deref(),
        Some("processing" | "requires_action")
    ) {
        return Err(R::Error::from(conflict(
            "PMS_REFUND_STATE",
            "Refund state changed",
        )));
    }
    let mut effects = PmsRefundEffects::default();
    let mut entry_id = None;
    if matches!(current.state.as_str(), "succeeded" | "refund_review") {
        let property = repository
            .property(&current.property_id)
            .await?
            .ok_or_else(record_not_found)?;
        let entry = current.entry_id.clone().ok_or_else(|| {
            R::Error::from(conflict(
                "PMS_ORIGINAL_RECEIPT_MISSING",
                "Original receipt requires recovery",
            ))
        })?;
        let part = PmsRefundPart {
            stay_id: String::new(),
            guest_account_id: current.guest_account_id.clone(),
            entry_id: entry.clone(),
            amount: current.refund_amount_minor.unwrap_or(0),
        };
        let settled = apply_refund_settle(
            &part,
            id,
            &refund_id,
            &property.business_date,
            "system:stripe",
            now,
            &mut effects,
        )?;
        repository
            .insert_entry(&current.property_id, &settled)
            .await?;
        entry_id = Some(settled.id.clone());
        repository
            .bump_property(&current.property_id, property.version, now)
            .await?;
    }
    repository
        .succeed_attempt(id, current.refund_generation, now)
        .await?;
    repository.succeed_refund(id, now).await?;
    Ok(CounterRefundProcessOutcome { effects, entry_id })
}

/// Recover one independently approved provider refund (TS recovery leg).
pub struct CounterRecovery<'a> {
    pub actor: &'a PmsBoardActor,
    pub person_ids: &'a [String],
    pub id: &'a str,
    pub reason: &'a str,
    pub payer_email: Option<&'a str>,
    pub now: i64,
}

pub async fn recover_counter_refund<R, P, G>(
    repository: &mut R,
    provider: &P,
    guard: &G,
    recovery: CounterRecovery<'_>,
) -> Result<(String, String), R::Error>
where
    R: CounterPaymentRepository,
    P: CounterPaymentProvider,
    G: CounterPurchaseGuard,
{
    let CounterRecovery {
        actor,
        person_ids,
        id,
        reason,
        payer_email,
        now,
    } = recovery;
    let found = repository.by_id_company(id, &actor.company_id).await?;
    require_recoverable(actor, person_ids, found.as_ref(), reason)?;
    let found = found.ok_or_else(|| {
        conflict(
            "PMS_REFUND_RECOVERY_UNAVAILABLE",
            "Choose an independently approved provider refund",
        )
    })?;
    guard
        .require_purchase(
            &actor.company_id,
            Some(&found.property_id),
            Some("pms.approve"),
            now,
        )
        .await?;
    let provider_status = match found.refund_id.as_deref() {
        Some(refund_id) => Some(provider.provider_refund(&found, refund_id).await?.status),
        None => None,
    };
    require_failed_recovery(&found, provider_status.as_deref())?;
    let property = repository
        .property(&found.property_id)
        .await?
        .ok_or_else(crate::domain::stripe_payment::scope_not_found)?;
    require_scope(actor, &property.company_id, &property.branch_id)?;
    let current = repository.locked(id).await?;
    let changed = match &current {
        Some(current) => {
            current.refund_id != found.refund_id || current.refund_state != found.refund_state
        }
        None => true,
    };
    if changed {
        return Err(R::Error::from(conflict(
            "PMS_REFUND_CHANGED",
            "Reload before recovering this refund",
        )));
    }
    if found.refund_state.as_deref() == Some("failed") {
        repository.recover_failed(id, now).await?;
    }
    let note = format!("Recovery approved by {}: {}", actor.user_id, reason.trim());
    let note: String = note.chars().take(500).collect();
    repository.recover_mark(id, payer_email, &note, now).await?;
    Ok((id.to_owned(), "recovery_approved".into()))
}

/// Finance refund list: empty outside Company finance scope (TS rule).
pub async fn counter_refunds_for_finance<R>(
    repository: &mut R,
    actor: &PmsBoardActor,
) -> Result<Vec<CounterFinanceRow>, R::Error>
where
    R: CounterPaymentRepository,
{
    if !finance_rows_visible(actor) {
        return Ok(Vec::new());
    }
    repository.finance_rows(&actor.company_id).await
}

fn _unused_mismatch(_row: &CounterPaymentRow) -> BusinessError {
    provider_mismatch()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn actor(perm: &str) -> PmsBoardActor {
        PmsBoardActor {
            user_id: "cashier".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: vec![perm.into()],
            modules: vec!["pms".into()],
            expires_at: i64::MAX,
        }
    }
    fn row() -> CounterPaymentRow {
        CounterPaymentRow {
            id: "pay-1".into(),
            request_hash: "h".into(),
            property_id: "prop".into(),
            guest_account_id: "guest".into(),
            company_id: "company".into(),
            account_id: "acct".into(),
            livemode: false,
            kind: "receipt".into(),
            amount_minor: 2500,
            payer_email: Some("g@x.test".into()),
            provider_id: Some("pi_1".into()),
            qr_data: Some("qr".into()),
            state: "succeeded".into(),
            expires_at: 10_000,
            entry_id: Some("entry-1".into()),
            refund_state: Some("approved".into()),
            refund_amount_minor: Some(1000),
            refund_reason: Some("Guest asked".into()),
            refund_requested_by: Some("cashier".into()),
            refund_id: None,
            clearing_account: "edc".into(),
            provider_succeeded_at: Some(5),
            refund_reserved: true,
            refund_liability_posted: true,
            refund_generation: 0,
            refund_approved_by: Some("mgr".into()),
            refund_reason_text: None,
            created_by: "cashier".into(),
            created_at: 1,
        }
    }
    fn property() -> CounterPropertyFacts {
        CounterPropertyFacts {
            id: "prop".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            state: "open".into(),
            currency: "THB".into(),
            business_date: "2026-12-11".into(),
            version: 3,
            online_approved: true,
            tax_bps: 700,
            advance_tax: true,
            edc_account: "edc".into(),
        }
    }
    fn account() -> PmsRecord {
        PmsRecord {
            id: "guest".into(),
            kind: "guest_account".into(),
            version: 1,
            updated_at: 0,
            data: json!({"state":"open","due":0,"advance":2500,"advanceTax":175,"deposit":0,"refundReserved":0,"depositRefundReserved":0,"refundHolds":[]}),
        }
    }

    #[derive(Default)]
    struct Fake {
        row: Option<CounterPaymentRow>,
        property: Option<CounterPropertyFacts>,
        account: Option<PmsRecord>,
        remaining: i64,
        finance: Vec<CounterFinanceRow>,
        guest_missing: bool,
        capture_fail: bool,
        binds: usize,
        attempts: usize,
        succeeded_marks: usize,
        saved: Option<PmsRecord>,
    }

    impl CounterPaymentRepository for Fake {
        type Error = BusinessError;
        fn by_key<'a>(
            &'a mut self,
            k: &'a str,
        ) -> PmsBoardFuture<'a, Option<(String, String)>, Self::Error> {
            let stored = self
                .row
                .as_ref()
                .filter(|row| row.id == k)
                .map(|row| (row.id.clone(), row.request_hash.clone()));
            Box::pin(async move { Ok(stored) })
        }
        fn property<'a>(
            &'a mut self,
            _p: &'a str,
        ) -> PmsBoardFuture<'a, Option<CounterPropertyFacts>, Self::Error> {
            let v = self.property.clone();
            Box::pin(async move { Ok(v) })
        }
        fn guest_state<'a>(
            &'a mut self,
            _p: &'a str,
            _g: &'a str,
        ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
            let state = if self.guest_missing {
                None
            } else {
                Some("open".to_owned())
            };
            Box::pin(async move { Ok(state) })
        }
        fn pos_connection<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Option<(String, bool)>, Self::Error> {
            Box::pin(async { Ok(Some(("acct".into(), false))) })
        }
        fn pos_clearing<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
            Box::pin(async { Ok(Some("edc".into())) })
        }
        fn insert_payment<'a>(
            &'a mut self,
            r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.row = Some(r.clone());
            Box::pin(async { Ok(()) })
        }
        fn by_id<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
            let v = self.row.clone();
            Box::pin(async move { Ok(v) })
        }
        fn by_id_company<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
            let v = self.row.clone();
            Box::pin(async move { Ok(v) })
        }
        fn bind_qr<'a>(
            &'a mut self,
            _id: &'a str,
            p: &'a str,
            q: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            if let Some(row) = &mut self.row {
                row.provider_id = Some(p.to_owned());
                row.qr_data = Some(q.to_owned());
                row.state = "pending".into();
            }
            Box::pin(async { Ok(()) })
        }
        fn mark_received<'a>(
            &'a mut self,
            _id: &'a str,
            _a: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn mark_succeeded_at<'a>(
            &'a mut self,
            _id: &'a str,
            _a: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn property_of<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
            Box::pin(async { Ok(Some("prop".into())) })
        }
        fn locked<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
            let v = self.row.clone();
            Box::pin(async move { Ok(v) })
        }
        fn locked_company<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
            let v = self.row.clone();
            Box::pin(async move { Ok(v) })
        }
        fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn account<'a>(
            &'a mut self,
            _p: &'a str,
            _a: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
            let v = self.account.clone();
            Box::pin(async move { Ok(v) })
        }
        fn save_account<'a>(&'a mut self, a: &'a PmsRecord) -> PmsBoardFuture<'a, (), Self::Error> {
            self.saved = Some(a.clone());
            Box::pin(async { Ok(()) })
        }
        fn insert_entry<'a>(
            &'a mut self,
            _p: &'a str,
            _e: &'a PmsRecord,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn bump_property<'a>(
            &'a mut self,
            _p: &'a str,
            _v: i64,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn mark_unallocated<'a>(
            &'a mut self,
            _e: &'a str,
            _r: i64,
            _a: i64,
            _n: i64,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn mark_succeeded<'a>(
            &'a mut self,
            _e: &'a str,
            _r: i64,
            _n: i64,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn mark_cancelled_requested<'a>(
            &'a mut self,
            _id: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn mark_cancelled<'a>(
            &'a mut self,
            _id: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn pending_ids<'a>(
            &'a mut self,
            _u: i64,
            _e: i64,
        ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn refund_queue_ids<'a>(&'a mut self) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn clear_error<'a>(&'a mut self, _id: &'a str) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn set_error<'a>(
            &'a mut self,
            _id: &'a str,
            _m: &'a str,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn remaining_receipt<'a>(
            &'a mut self,
            _p: &'a str,
            _g: &'a str,
            _pk: &'a str,
            _e: &'a str,
        ) -> PmsBoardFuture<'a, i64, Self::Error> {
            let v = self.remaining;
            Box::pin(async move { Ok(v) })
        }
        fn request_refund_mark<'a>(
            &'a mut self,
            _id: &'a str,
            _a: i64,
            _r: &'a str,
            _u: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn insert_refund_attempt<'a>(
            &'a mut self,
            _r: &'a CounterPaymentRow,
            _rf: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.attempts += 1;
            Box::pin(async { Ok(()) })
        }
        fn bind_refund<'a>(
            &'a mut self,
            _id: &'a str,
            rf: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.binds += 1;
            if let Some(r) = &mut self.row {
                r.refund_id = Some(rf.to_owned());
                r.refund_state = Some("processing".into());
            }
            Box::pin(async { Ok(()) })
        }
        fn fail_attempt<'a>(
            &'a mut self,
            _id: &'a str,
            _g: i64,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn fail_refund<'a>(
            &'a mut self,
            _id: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn processing_refund<'a>(
            &'a mut self,
            _id: &'a str,
            _s: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn processing_attempt<'a>(
            &'a mut self,
            _id: &'a str,
            _g: i64,
            _s: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn succeed_attempt<'a>(
            &'a mut self,
            _id: &'a str,
            _g: i64,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn succeed_refund<'a>(
            &'a mut self,
            _id: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.succeeded_marks += 1;
            Box::pin(async { Ok(()) })
        }
        fn recover_failed<'a>(
            &'a mut self,
            _id: &'a str,
            _n: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn recover_mark<'a>(
            &'a mut self,
            _id: &'a str,
            _e: Option<&'a str>,
            _n: &'a str,
            _nw: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }
        fn finance_rows<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> PmsBoardFuture<'a, Vec<CounterFinanceRow>, Self::Error> {
            let v = self.finance.clone();
            Box::pin(async move { Ok(v) })
        }
        fn capture_request_money<'a>(
            &'a mut self,
            _c: &'a str,
            _k: &'a str,
            _a: i64,
            _d: &'a str,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            let fail = self.capture_fail;
            Box::pin(async move {
                if fail {
                    Err(provider_unavailable())
                } else {
                    Ok(())
                }
            })
        }
    }

    struct FakeProvider {
        refund_status: &'static str,
        refund_amount: Option<i64>,
    }
    impl CounterPaymentProvider for FakeProvider {
        fn create_promptpay<'a>(
            &'a self,
            _r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
            Box::pin(async { Ok(CounterIntentFacts::default()) })
        }
        fn intent<'a>(
            &'a self,
            r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
            let mut metadata = BTreeMap::new();
            metadata.insert("pms_counter_payment_id".into(), r.id.clone());
            let facts = CounterIntentFacts {
                id: r.provider_id.clone().unwrap_or_default(),
                status: "succeeded".into(),
                amount_received: Some(r.amount_minor),
                currency: Some("thb".into()),
                metadata,
                qr_data: None,
            };
            Box::pin(async move { Ok(facts) })
        }
        fn cancel_intent<'a>(
            &'a self,
            _r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            Box::pin(async { Ok(()) })
        }
        fn create_refund<'a>(
            &'a self,
            r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
            let mut metadata = BTreeMap::new();
            metadata.insert("pms_counter_payment_id".into(), r.id.clone());
            let facts = CounterRefundFacts {
                id: "re_1".into(),
                status: "processing".into(),
                amount: r.refund_amount_minor,
                metadata,
            };
            Box::pin(async move { Ok(facts) })
        }
        fn provider_refund<'a>(
            &'a self,
            r: &'a CounterPaymentRow,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
            let mut metadata = BTreeMap::new();
            metadata.insert("pms_counter_payment_id".into(), r.id.clone());
            let facts = CounterRefundFacts {
                id: "re_1".into(),
                status: self.refund_status.into(),
                amount: self.refund_amount.or(r.refund_amount_minor),
                metadata,
            };
            Box::pin(async move { Ok(facts) })
        }
    }

    #[tokio::test]
    async fn request_reserves_receipt_then_marks() {
        let mut fake = Fake {
            row: Some(row()),
            property: Some(property()),
            account: Some(account()),
            remaining: 2500,
            ..Fake::default()
        };
        let mut pending = row();
        pending.refund_state = None;
        fake.row = Some(pending);
        let result = request_counter_refund(
            &mut fake,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            "pay-1",
            1000,
            "Guest asked",
            20,
        )
        .await
        .unwrap();
        assert_eq!(result, ("pay-1".into(), "requested".into()));
        assert_eq!(fake.saved.unwrap().data["refundReserved"], 1000);
    }

    #[tokio::test]
    async fn process_rejects_provider_amount_mismatch_without_settling() {
        let mut fake = Fake {
            row: Some(row()),
            property: Some(property()),
            ..Fake::default()
        };
        let provider = FakeProvider {
            refund_status: "succeeded",
            refund_amount: Some(999),
        };
        let error = process_counter_refund(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            "pay-1",
            20,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_PROVIDER_MISMATCH");
        assert_eq!(fake.succeeded_marks, 0);
    }

    #[tokio::test]
    async fn process_settles_matching_provider_refund() {
        let mut fake = Fake {
            row: Some(row()),
            property: Some(property()),
            ..Fake::default()
        };
        let provider = FakeProvider {
            refund_status: "succeeded",
            refund_amount: None,
        };
        let outcome = process_counter_refund(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            "pay-1",
            20,
        )
        .await
        .unwrap();
        assert_eq!(fake.attempts, 1);
        assert_eq!(fake.binds, 1);
        assert_eq!(fake.succeeded_marks, 1);
        assert!(outcome.entry_id.is_some());
        assert!(!outcome.effects.postings.is_empty());
    }

    struct CreateProvider {
        status: &'static str,
        qr: Option<String>,
    }
    impl CounterPaymentProvider for CreateProvider {
        fn create_promptpay<'a>(
            &'a self,
            r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
            let mut metadata = BTreeMap::new();
            metadata.insert("pms_counter_payment_id".into(), r.id.clone());
            let facts = CounterIntentFacts {
                id: "pi_1".into(),
                status: self.status.into(),
                amount_received: None,
                currency: Some("thb".into()),
                metadata,
                qr_data: self.qr.clone(),
            };
            Box::pin(async move { Ok(facts) })
        }
        fn intent<'a>(
            &'a self,
            _r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
            Box::pin(async { Err(provider_unavailable()) })
        }
        fn cancel_intent<'a>(
            &'a self,
            _r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            Box::pin(async { Err(provider_unavailable()) })
        }
        fn create_refund<'a>(
            &'a self,
            _r: &'a CounterPaymentRow,
        ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
            Box::pin(async { Err(provider_unavailable()) })
        }
        fn provider_refund<'a>(
            &'a self,
            _r: &'a CounterPaymentRow,
            _id: &'a str,
        ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
            Box::pin(async { Err(provider_unavailable()) })
        }
    }

    fn create_input() -> CounterCreateInput {
        CounterCreateInput {
            property_id: "prop".into(),
            guest_account_id: "guest".into(),
            kind: "receipt".into(),
            amount_minor: 2500,
            payer_email: "g@x.test".into(),
        }
    }

    const CREATE_KEY: &str = "11111111-2222-3333-4444-555555555555";

    #[tokio::test]
    async fn create_mints_promptpay_qr_with_retained_digest() {
        let mut fake = Fake {
            property: Some(property()),
            ..Fake::default()
        };
        let provider = CreateProvider {
            status: "requires_action",
            qr: Some("qr-data".into()),
        };
        let result = create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap();
        assert_eq!(result.id, CREATE_KEY);
        assert_eq!(result.state, "pending");
        assert_eq!(result.qr_data.as_deref(), Some("qr-data"));
        assert_eq!(result.expires_at, 100 + COUNTER_TTL_MS);
        assert!(result.payer_email_provided);
        let stored = fake.row.unwrap();
        assert_eq!(
            stored.request_hash,
            "daff87d31339a41b0ec857f784cc262638f25ff7f90b27dc252c55aef5e8d0a2"
        );
        assert_eq!(stored.provider_id.as_deref(), Some("pi_1"));
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(value["amountMinor"], 2500);
        assert_eq!(value["qrData"], "qr-data");
        assert!(value.get("amount_minor").is_none());
    }

    #[tokio::test]
    async fn create_replay_rejects_reused_key_and_bad_provider_status() {
        let mut fake = Fake {
            property: Some(property()),
            ..Fake::default()
        };
        let provider = CreateProvider {
            status: "requires_action",
            qr: Some("qr-data".into()),
        };
        create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap();
        let mut other = create_input();
        other.amount_minor = 999;
        let error = create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &other,
            false,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_PAYMENT_KEY_REUSED");

        let mut fresh = Fake {
            property: Some(property()),
            ..Fake::default()
        };
        let bad = CreateProvider {
            status: "requires_payment_method",
            qr: None,
        };
        let error = create_pms_stripe_payment(
            &mut fresh,
            &bad,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_PROMPTPAY_QR_UNAVAILABLE");
    }

    #[tokio::test]
    async fn create_gates_cashier_uuid_and_live_mode() {
        let mut fake = Fake {
            property: Some(property()),
            ..Fake::default()
        };
        let provider = CreateProvider {
            status: "requires_action",
            qr: Some("qr-data".into()),
        };
        let error = create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.read"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_CASHIER_REQUIRED");
        let error = create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            "not-a-uuid",
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_PAYMENT_INPUT_INVALID");
        fake.capture_fail = true;
        let error = create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_UNAVAILABLE");
    }

    #[tokio::test]
    async fn create_gate_order_mirrors_retained_ts() {
        let provider = CreateProvider {
            status: "requires_action",
            qr: Some("qr-data".into()),
        };
        // A replay against a foreign-company property fails scope before
        // the idempotency decision, exactly as TS snapshot+scope precede
        // the key lookup inside the purchased transaction.
        let mut fake = Fake {
            property: Some(property()),
            ..Fake::default()
        };
        create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap();
        let mut foreign = property();
        foreign.company_id = "other-company".into();
        fake.property = Some(foreign);
        let error = create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_NOT_FOUND");

        // Property readiness precedes the guest-record load: an unapproved
        // property reports its 409 even when the guest record is missing,
        // while a ready property surfaces the missing record itself.
        let mut unapproved = property();
        unapproved.online_approved = false;
        let mut fake = Fake {
            property: Some(unapproved),
            guest_missing: true,
            ..Fake::default()
        };
        let error = create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_ONLINE_ACCOUNTING_REQUIRED");

        let mut fake = Fake {
            property: Some(property()),
            guest_missing: true,
            ..Fake::default()
        };
        let error = create_pms_stripe_payment(
            &mut fake,
            &provider,
            &AllowCounterPurchaseGuard,
            &actor("pms.cashier"),
            CREATE_KEY,
            &create_input(),
            false,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
    }

    #[tokio::test]
    async fn finance_list_is_empty_outside_scope() {
        let mut fake = Fake::default();
        assert!(
            counter_refunds_for_finance(&mut fake, &actor("pms.cashier"))
                .await
                .unwrap()
                .is_empty()
        );
    }
}
