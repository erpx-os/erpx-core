//! Native PMS public-booking link and private-mail orchestration.
//!
//! Composition supplies the current Account/purchase authority, the runtime
//! secret, the public origin, the provider transport and the database unit. The
//! sealed mail payload is a cipher port so no key material is stored, printed
//! or asserted here. Retained behavior preserved: one signed seven-day link per
//! mail, a 120s delivery lease with `FOR UPDATE SKIP LOCKED`, attempt-preserving
//! package refusals, exponential retry after eight attempts, and a public
//! request bucket that fails only above the limit.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::booking::{
    DEFAULT_RATE_LIMIT, DELIVERY_BATCH, PmsBookingEmailClaim, PmsBookingEmailRow,
    PmsBookingLinkKind, PmsBookingMailFacts, PmsBookingMailKind, PmsBookingMailPayload,
    PmsBookingQueuedMail, PmsBookingSummary, PmsBookingTokenRef, PmsBookingTokenRow, TOKEN_TTL_MS,
    booking_link_token, booking_mail_payload, booking_public_url, booking_summary,
    booking_token_hash, delivery_failure_outcome, encode_uri_component, link_expired,
    mail_lease_deadline, normalize_recovery_email, rate_limit_bucket, rate_limit_exceeded,
    rate_limited, record_invalid, sign_booking_change_value, sign_booking_value,
    split_booking_link, stale_rate_limit_bucket, validate_presented_token,
};
use crate::domain::import_simulate::{
    JiffLocalDeadline, ReservationContext, ReservationCreateInput, ReservationGuestInput,
    ReservationLineInput, SimulateError, plan_reservation_create,
};
use crate::domain::money_capture::{MoneyCaptureFacts, PmsMoneyQuote, plan_money_capture};
use crate::domain::property_cutover::{CutoverFacts, project_cutover_facts};
use crate::domain::room_board::{PmsPropertyRow, PmsRecord, ecma_trim, not_found};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Runtime delivery configuration. The secret is private runtime material and
/// is never debug-printed or serialized by this module.
pub struct PmsBookingMailConfig {
    secret: String,
    from: String,
    origin: String,
    holding_origins: BTreeMap<String, String>,
}

impl PmsBookingMailConfig {
    pub fn new(secret: String, from: String, origin: String) -> Self {
        Self {
            secret,
            from,
            origin,
            holding_origins: BTreeMap::new(),
        }
    }

    /// Registered Holding origins, keyed by Holding slug. The retained routing
    /// prefers the exact registered Holding public URL.
    pub fn with_holding_origins(mut self, origins: BTreeMap<String, String>) -> Self {
        self.holding_origins = origins;
        self
    }

    fn public_url(&self, slug: &str, suffix: &str) -> String {
        booking_public_url(
            &self.origin,
            self.holding_origins.get(slug).map(String::as_str),
            slug,
            suffix,
        )
    }
}

/// At-rest private-mail cipher. Composition owns the key derivation and AEAD
/// implementation; the owner module never stores plaintext or logs the secret.
///
/// The retained stored envelope is the existing TypeScript format so a mail
/// queued by either runtime is deliverable by the other:
/// `{"iv":"<b64>","body":"<b64 ciphertext+tag>","tag":"<b64>"}`, AES-256-GCM,
/// key `sha256("pms-mail:" + BETTER_AUTH_SECRET)`, 12-byte random IV and the
/// mail id as AAD.
pub trait PmsBookingMailCipher: Send + Sync {
    fn protect(&self, mail_id: &str, plaintext: &str) -> Result<String, BusinessError>;
    fn unprotect(&self, mail_id: &str, sealed: &str) -> Result<String, BusinessError>;
}

/// Provider transport (retained Resend POST). The stable idempotency key lets a
/// retried attempt reuse the provider's deduplication window.
pub trait PmsBookingMailProvider: Send + Sync {
    fn send<'a>(
        &'a self,
        idempotency_key: &'a str,
        body: &'a str,
    ) -> PmsBoardFuture<'a, (), BusinessError>;
}

/// Commercial package authority for the mail's property. A refusal pauses the
/// mail without consuming its attempt budget.
pub trait PmsBookingPurchaseGuard: Send + Sync {
    fn require_history<'a>(&'a self, property_id: &'a str)
    -> PmsBoardFuture<'a, (), BusinessError>;
}

/// PMS-owned persistence used by link issuing, delivery turns and the public
/// request bucket. The caller owns the transaction; this trait never commits.
pub trait PmsBookingMailRepository: Send {
    type Error: From<BusinessError> + Send;

    fn load_mail_facts<'a>(
        &'a mut self,
        property_id: &'a str,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsBookingMailFacts, Self::Error>;

    fn insert_token<'a>(
        &'a mut self,
        row: &'a PmsBookingTokenRow,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    fn insert_email<'a>(
        &'a mut self,
        row: &'a PmsBookingEmailRow,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Claim the oldest pending or lease-expired mail for one bounded turn.
    fn claim_next_email<'a>(
        &'a mut self,
        lease_until: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, Option<PmsBookingEmailClaim>, Self::Error>;

    fn renew_token<'a>(
        &'a mut self,
        token_id: &'a str,
        expires_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    fn mark_sent<'a>(&'a mut self, id: &'a str, now: i64) -> PmsBoardFuture<'a, (), Self::Error>;

    fn mark_retry<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        next_attempt_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    fn mark_blocked<'a>(
        &'a mut self,
        id: &'a str,
        code: &'a str,
        next_attempt_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    fn prune_rate_limits<'a>(
        &'a mut self,
        oldest_bucket: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Increment and return the current count for this hashed key and bucket.
    fn bump_rate_limit<'a>(
        &'a mut self,
        key_hash: &'a str,
        bucket: i64,
    ) -> PmsBoardFuture<'a, i64, Self::Error>;

    fn read_access_token<'a>(
        &'a mut self,
        token_hash: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, Option<PmsBookingTokenRef>, Self::Error>;
}

/// Issue one private management link and queue its mail payload.
///
/// Both rows are written together by the caller's unit. `token_id` and
/// `email_id` are supplied by composition (retained `randomUUID`).
#[allow(clippy::too_many_arguments)]
pub async fn queue_booking_mail<R, C>(
    repository: &mut R,
    cipher: &C,
    config: &PmsBookingMailConfig,
    property_id: &str,
    reservation_id: &str,
    holding_slug: &str,
    kind: PmsBookingMailKind,
    token_id: &str,
    email_id: &str,
    now: i64,
) -> Result<PmsBookingQueuedMail, R::Error>
where
    R: PmsBookingMailRepository,
    C: PmsBookingMailCipher + ?Sized,
{
    if token_id.is_empty() || email_id.is_empty() || holding_slug.is_empty() {
        return Err(record_invalid().into());
    }
    let facts = repository
        .load_mail_facts(property_id, reservation_id)
        .await?;
    if facts.property.id != property_id || facts.reservation.id != reservation_id {
        return Err(record_invalid().into());
    }
    let summary = booking_summary(&facts, now)?;
    let token = booking_link_token(&config.secret, PmsBookingLinkKind::Access, token_id);
    let link = config.public_url(holding_slug, &format!("/manage#token={token}"));
    let payload = booking_mail_payload(kind, &config.from, &summary, &link);
    let plaintext = serde_json::to_string(&payload).map_err(|_| record_invalid())?;
    let sealed = cipher.protect(email_id, &plaintext)?;
    let expires_at = now.saturating_add(TOKEN_TTL_MS);
    repository
        .insert_token(&PmsBookingTokenRow {
            id: token_id.to_owned(),
            property_id: property_id.to_owned(),
            reservation_id: reservation_id.to_owned(),
            token_hash: booking_token_hash(&token),
            expires_at,
            created_at: now,
        })
        .await?;
    repository
        .insert_email(&PmsBookingEmailRow {
            id: email_id.to_owned(),
            property_id: property_id.to_owned(),
            reservation_id: reservation_id.to_owned(),
            token_id: token_id.to_owned(),
            holding_slug: holding_slug.to_owned(),
            kind,
            payload_json: sealed.clone(),
            next_attempt_at: now,
            created_at: now,
        })
        .await?;
    Ok(PmsBookingQueuedMail {
        token,
        token_id: token_id.to_owned(),
        email_id: email_id.to_owned(),
        expires_at,
        payload_json: sealed,
    })
}

/// Outcome counters for one bounded delivery turn.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PmsBookingDeliveryReport {
    pub sent: usize,
    pub retried: usize,
    pub blocked: usize,
}

/// Deliver at most ten queued mails. Every claimed mail is settled exactly once
/// for this turn; a crash after provider acceptance and before `sent` reuses the
/// provider idempotency key on the next lease.
pub async fn deliver_booking_emails<R, P, G, C>(
    repository: &mut R,
    provider: &P,
    guard: &G,
    cipher: &C,
    configured: bool,
    now: i64,
) -> Result<PmsBookingDeliveryReport, R::Error>
where
    R: PmsBookingMailRepository,
    P: PmsBookingMailProvider + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
{
    // Retained early return: an unconfigured Resend key/from never touches the
    // queue, so mails stay pending until delivery is configured.
    if !configured {
        return Ok(PmsBookingDeliveryReport::default());
    }
    repository
        .prune_rate_limits(stale_rate_limit_bucket(now))
        .await?;
    let mut report = PmsBookingDeliveryReport::default();
    for _ in 0..DELIVERY_BATCH {
        let Some(claim) = repository
            .claim_next_email(mail_lease_deadline(now), now)
            .await?
        else {
            break;
        };
        // Keep the provider body stable across retries even if staff edit a
        // guest later: the link token is renewed before the plaintext read.
        // Repository failures abort the turn; only an authority, cipher or
        // provider refusal consumes or pauses the mail attempt.
        let mut failure: Option<BusinessError> = None;
        match guard.require_history(&claim.property_id).await {
            Ok(()) => {
                repository
                    .renew_token(&claim.token_id, now.saturating_add(TOKEN_TTL_MS))
                    .await?;
                match cipher.unprotect(&claim.id, &claim.payload_json) {
                    Ok(plaintext) => {
                        if let Err(error) = provider
                            .send(&format!("pms-booking-{}", claim.id), &plaintext)
                            .await
                        {
                            failure = Some(error);
                        }
                    }
                    Err(error) => failure = Some(error),
                }
            }
            Err(error) => failure = Some(error),
        }
        match failure {
            None => {
                repository.mark_sent(&claim.id, now).await?;
                report.sent += 1;
            }
            Some(error) => match delivery_failure_outcome(claim.attempts, Some(error.code), now) {
                crate::domain::booking::PmsBookingDeliveryOutcome::Blocked {
                    code,
                    next_attempt_at,
                } => {
                    repository
                        .mark_blocked(&claim.id, &code, next_attempt_at)
                        .await?;
                    report.blocked += 1;
                }
                crate::domain::booking::PmsBookingDeliveryOutcome::Retry {
                    state,
                    next_attempt_at,
                } => {
                    repository
                        .mark_retry(&claim.id, state, next_attempt_at)
                        .await?;
                    report.retried += 1;
                }
                crate::domain::booking::PmsBookingDeliveryOutcome::Sent => {}
            },
        }
    }
    Ok(report)
}

/// Resolve a presented management link. Only the hash is looked up; the
/// returned identity grants nothing until the package guard passes.
pub async fn authorize_booking_link<R, G>(
    repository: &mut R,
    guard: &G,
    token: &str,
    now: i64,
) -> Result<PmsBookingTokenRef, R::Error>
where
    R: PmsBookingMailRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    validate_presented_token(token)?;
    // Reject a payment signature presented as a management link.
    split_booking_link(PmsBookingLinkKind::Access, token)?;
    let hash = booking_token_hash(token);
    let Some(reference) = repository.read_access_token(&hash, now).await? else {
        return Err(crate::domain::booking::link_expired().into());
    };
    guard.require_history(&reference.property_id).await?;
    Ok(reference)
}

/// Retained public request bucket. The key is the caller's bounded identity
/// material (hashed here); no raw IP or email is stored.
pub async fn booking_rate_limit<R>(
    repository: &mut R,
    key: &str,
    limit: Option<i64>,
    now: i64,
) -> Result<(), R::Error>
where
    R: PmsBookingMailRepository,
{
    // Retained default parameter: an omitted limit is 30, an explicit limit is
    // used verbatim (an explicit 0 refuses the first request).
    let limit = limit.unwrap_or(DEFAULT_RATE_LIMIT);
    let count = repository
        .bump_rate_limit(&booking_token_hash(key), rate_limit_bucket(now))
        .await?;
    if rate_limit_exceeded(count, limit) {
        return Err(rate_limited().into());
    }
    Ok(())
}

/// Retained `bookingSummary` read used by the management page and the private
/// mail. Exposed for composition; it is a projection, not a receipt.
pub async fn booking_management_summary<R>(
    repository: &mut R,
    property_id: &str,
    reservation_id: &str,
    now: i64,
) -> Result<crate::domain::booking::PmsBookingSummary, R::Error>
where
    R: PmsBookingMailRepository,
{
    let facts = repository
        .load_mail_facts(property_id, reservation_id)
        .await?;
    Ok(booking_summary(&facts, now)?)
}

// ---------------------------------------------------------------------------
// Public website reservation creation (retained `createPublicReservation`,
// `pms-booking.ts:558-655`).
//
// The caller owns the transaction and wraps it with the retained purchase
// authority (`new-work`, hide-unavailable) exactly as the TS
// `db.transaction(..., { propertyId, purpose: "new-work", hideUnavailable:
// true, receipt: { kind: "reservation", id: key } })` wrapper does; this
// module still has no `require_new_work` guard port, so that slice stays
// with composition. The snapshot load must take the same Property row lock
// (and, like `bookingSnapshot`, hydrate receipt-allocation credits — the
// missing `hydrate_receipt_allocation_credits` snapshot step is reported
// next to this producer instead of being invented here).
// ---------------------------------------------------------------------------

/// Retained public-booking attempt lifetime (`now + 30 * 60 * 1000`).
pub const PUBLIC_BOOKING_ATTEMPT_TTL_MS: i64 = 30 * 60 * 1000;
/// Retained public quote lifetime (`now + 15 * 60 * 1000`).
pub const PUBLIC_BOOKING_QUOTE_TTL_MS: i64 = 15 * 60 * 1000;

/// `PublicBookingResponse`: the booking summary plus the retained optional
/// management/attempt/checkout fields. `summary.state` carries
/// `payment_pending` on the Stripe checkout shape.
#[derive(Clone, Debug, PartialEq)]
pub struct PublicBookingResponse {
    pub summary: PmsBookingSummary,
    pub management_token: Option<String>,
    pub attempt_token: Option<String>,
    pub checkout_url: Option<String>,
    pub expires_at: Option<i64>,
}

/// Retained `publicQuote` result: the fresh quote plus its signed token.
#[derive(Clone, Debug, PartialEq)]
pub struct PublicQuoteResponse {
    pub quote: Value,
    pub token: String,
}

/// One published-hotel row of the retained `bookingCatalog` read
/// (`readPmsProperties3`): id, name and the raw `config_json` the catalog
/// rendering projects the booking facts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsBookingCatalogRow {
    pub id: String,
    pub name: String,
    pub config_json: String,
}

/// The retained `bookingCatalog` read: every published hotel row plus the
/// approved attachment-publication ids its booking images may reference.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PmsBookingCatalog {
    pub hotels: Vec<PmsBookingCatalogRow>,
    pub approved_publications: Vec<String>,
}

/// One `{hotel, offers}` entry of the retained `publicOffers` result: the
/// rendered catalog hotel and its public quotes sorted by total.
#[derive(Clone, Debug, PartialEq)]
pub struct PmsPublicOffersHotel {
    pub hotel: Value,
    pub offers: Vec<Value>,
}

/// One `pms_booking_receipts` row read by idempotency key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingReceipt {
    pub body_hash: String,
    pub reservation_id: String,
    pub response_json: Option<String>,
}

/// The retained POS Stripe connection facts for one Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPosConnection {
    pub account_id: String,
    pub livemode: bool,
    pub card_enabled: bool,
    pub promptpay_enabled: bool,
}

/// One `pms_booking_payments` row read back for checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingPaymentRow {
    pub id: String,
    pub property_id: String,
    pub reservation_id: String,
    pub company_id: String,
    pub holding_slug: String,
    pub account_id: String,
    pub livemode: bool,
    pub amount_minor: i64,
    pub checkout_id: Option<String>,
    pub checkout_url: Option<String>,
    pub status: String,
    pub expires_at: i64,
    pub refund_state: Option<String>,
    pub allocation_json: String,
    pub methods_json: String,
    pub clearing_account: Option<String>,
    pub created_at: i64,
    pub payment_intent_id: Option<String>,
    pub provider_succeeded_at: Option<i64>,
    /// `reservation` (website attempt) or `change` (revision attempt); the
    /// retained row defaults to `reservation` when the column is null.
    pub purpose: String,
}

/// The `writePmsBookingAllocations1` insert facts (`pms_w035`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingAllocationInsert {
    pub id: String,
    pub payment_id: String,
    pub stay_id: String,
    pub guest_account_id: String,
    pub entry_id: String,
    pub amount_minor: i64,
    pub created_at: i64,
}

/// One locked `pms_booking_changes` row (`PMS_LOCK_BOOKING_CHANGE`, the
/// retained `readPmsBookingChanges3` read): the `proposal_id` link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingChangeRow {
    pub id: String,
    pub state: String,
    pub proposal_json: String,
    pub reservation_version: i64,
}

/// One online refund source for a stay (`readPmsBookingRefundRequests2`):
/// the retained booking refund request backing a receipt entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingRefundSourceRow {
    pub entry_id: String,
    pub payment_id: String,
    pub amount_minor: i64,
    pub refunded: i64,
}

/// The `writePmsBookingPayments1` insert facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingPaymentInsert {
    pub attempt_id: String,
    pub property_id: String,
    pub reservation_id: String,
    pub company_id: String,
    pub holding_slug: String,
    pub account_id: String,
    pub livemode: bool,
    pub amount_minor: i64,
    pub expires_at: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub allocation_json: String,
    pub methods_json: String,
    pub clearing_account: Option<String>,
}

/// The `insertPmsBookingChanges` insert facts (`pms_w003`): the change
/// row id is the caller's idempotency key, exactly as retained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingChangeInsert {
    pub id: String,
    pub property_id: String,
    pub reservation_id: String,
    pub request_hash: String,
    pub reservation_version: i64,
    pub proposal_json: String,
    pub state: String,
    pub expires_at: i64,
    pub created_at: i64,
}

/// One `pms_booking_changes` row read by proposal id and reservation
/// (`PMS_RD_BOOKING_CHANGE`, the retained `readPmsBookingChanges` read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingChangeLookup {
    pub request_hash: String,
    pub state: String,
}

/// The `insertPmsBookingPayments` insert facts (`pms_w004`): a
/// `purpose='change'` attempt bound to its proposal row id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingChangePaymentInsert {
    pub attempt_id: String,
    pub property_id: String,
    pub reservation_id: String,
    pub company_id: String,
    pub holding_slug: String,
    pub account_id: String,
    pub livemode: bool,
    pub amount_minor: i64,
    pub expires_at: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub allocation_json: String,
    pub methods_json: String,
    pub clearing_account: Option<String>,
    pub proposal_id: String,
}

/// Retained `publicChangeQuote` result: the signed proposal plus its token.
#[derive(Clone, Debug, PartialEq)]
pub struct PublicChangeQuoteResponse {
    pub proposal: Value,
    pub token: String,
}

/// The locked owner snapshot `bookingSnapshot(tx, propertyId, undefined,
/// true)` reads: the property row (locked by the adapter) and every PMS
/// record of the property.
#[derive(Clone, Debug)]
pub struct PmsPublicBookingSnapshot {
    pub property: PmsPropertyRow,
    pub records: Vec<PmsRecord>,
}

/// PMS-owned persistence for public reservation creation. The caller owns
/// the transaction (including the retained new-work purchase wrapper); the
/// adapter takes the Property lock in `load_locked_snapshot`.
pub trait PmsPublicBookingRepository: PmsBookingMailRepository {
    /// Lock the property row (`FOR UPDATE`) and load every owner record.
    /// A missing property is the adapter's `PMS_NOT_FOUND` error.
    fn load_locked_snapshot<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsPublicBookingSnapshot, Self::Error>;

    /// Property owning one reservation record (`readPmsRecords({reservationId})`
    /// in the retained staff lane). Default fails closed until bound.
    fn property_id_for_reservation<'a>(
        &'a mut self,
        _reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, String, Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// The retained `bookingCatalog` read: published hotels and the
    /// approved publication ids referenced by their booking images.
    fn load_public_catalog<'a>(&'a mut self) -> PmsBoardFuture<'a, PmsBookingCatalog, Self::Error>;

    /// Replay probe: the committed receipt for this exact request key.
    fn read_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingReceipt>, Self::Error>;

    fn read_pos_connection<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPosConnection>, Self::Error>;

    /// The Company's parsed POS settings `accounts_json` object.
    fn read_pos_settings<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<Value>, Self::Error>;

    /// Insert/update the records changed against `initial` (the retained
    /// `persistPmsRecords` diff) and touch the property row
    /// (`version` unchanged, `updated_at = now`, the retained
    /// `writePmsProperties1`) in the caller's transaction.
    fn persist_snapshot<'a>(
        &'a mut self,
        property: &'a PmsPropertyRow,
        initial: &'a [PmsRecord],
        records: &'a [PmsRecord],
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Execute retained money-snapshot quotes on the caller's unit (the
    /// `snapshotMoney(...).statement.run()` / capture batch effect).
    fn capture_money_quotes<'a>(
        &'a mut self,
        company_id: &'a str,
        quotes: &'a [PmsMoneyQuote],
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Insert the committed receipt.
    #[allow(clippy::too_many_arguments)]
    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        property_id: &'a str,
        body_hash: &'a str,
        reservation_id: &'a str,
        response_json: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    fn insert_payment<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingPaymentInsert,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    fn read_payment<'a>(
        &'a mut self,
        attempt_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingPaymentRow>, Self::Error>;

    /// Record the created Stripe checkout session (`checkout_id IS NULL`
    /// and still `payment_pending` guard, as retained).
    fn write_checkout_session<'a>(
        &'a mut self,
        attempt_id: &'a str,
        session_id: &'a str,
        checkout_url: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Locked payment row read inside the settlement unit
    /// (`PMS_LOCK_BOOKING_PAYMENT_BY_ID`, `FOR UPDATE`).
    fn lock_payment<'a>(
        &'a mut self,
        attempt_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingPaymentRow>, Self::Error>;

    /// Retain the verified receipt observation (`pms_w032`): intent id and
    /// `paid_at` coalesced, before any local accounting.
    fn record_payment_intent<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Observed paid facts outside the settlement unit (`pms_w033`):
    /// `provider_succeeded_at` coalesced with the stored value.
    #[allow(clippy::too_many_arguments)]
    fn mark_payment_paid_observed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: Option<&'a str>,
        provider_succeeded_at: Option<i64>,
        paid_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Locked paid facts inside the settlement unit (`pms_w034`): the
    /// provider time overwrites, as retained.
    #[allow(clippy::too_many_arguments)]
    fn mark_payment_paid_locked<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: Option<&'a str>,
        provider_succeeded_at: Option<i64>,
        paid_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// One settled allocation leg (`pms_w035`).
    fn insert_allocation<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingAllocationInsert,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Mark the attempt confirmed after every allocation leg (`pms_w036`).
    fn mark_payment_confirmed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Refund-review request for an unassignable paid attempt (`pms_w037`;
    /// the retained reason and actor are fixed in the statement).
    fn insert_payment_refund_request<'a>(
        &'a mut self,
        id: &'a str,
        attempt_id: &'a str,
        amount_minor: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Terminal unpaid/review settlement mark (`pms_w038`).
    #[allow(clippy::too_many_arguments)]
    fn mark_payment_settled_out<'a>(
        &'a mut self,
        attempt_id: &'a str,
        status: &'a str,
        refund_state: Option<&'a str>,
        refund_requested_at: Option<i64>,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error>;

    /// Locked change-proposal row for one change attempt
    /// (`readPmsBookingChanges3` via the payment's `proposal_id`). Default
    /// fails closed until the adapter binds it.
    fn read_booking_change<'a>(
        &'a mut self,
        _payment_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingChangeRow>, Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Terminal change-proposal mark (`pms_w007`): `applied` or `expired`.
    /// Default fails closed until the adapter binds it.
    fn mark_booking_change<'a>(
        &'a mut self,
        _change_id: &'a str,
        _state: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Online refund sources retained for one stay
    /// (`readPmsBookingRefundRequests2`). Default fails closed until the
    /// adapter binds it.
    fn read_online_refund_sources<'a>(
        &'a mut self,
        _stay_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsPublicBookingRefundSourceRow>, Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Retained `requestBookingRefund` for one online-source leg of a
    /// change proposal: reserve the traced receipt on the snapshot and
    /// insert the refund request. Default fails closed until the refunds
    /// producer is bound.
    #[allow(clippy::too_many_arguments)]
    fn request_booking_refund<'a>(
        &'a mut self,
        _payment_id: &'a str,
        _stay_id: &'a str,
        _amount_minor: i64,
        _reason: &'a str,
        _requested_by: &'a str,
        _now: i64,
        _records: &'a mut [PmsRecord],
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Retained write-context guard (`PMS_RD_WRITE_CONTEXT`,
    /// `SELECT set_config('erpx.pms_write','on',true)`), run by the
    /// change-confirm producer before its first mutation, exactly as the
    /// retained `readWriteContext` call. Default fails closed until the
    /// adapter binds it.
    fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Prior change row for this idempotency key and reservation
    /// (`PMS_RD_BOOKING_CHANGE`). Default fails closed until bound.
    fn read_booking_change_by_key<'a>(
        &'a mut self,
        _key: &'a str,
        _reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingChangeLookup>, Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Attempt id bound to one change proposal (`PMS_RD_BOOKING_PAYMENT`).
    /// Default fails closed until bound.
    fn read_change_payment_id<'a>(
        &'a mut self,
        _proposal_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// The one still-pending change for a reservation
    /// (`PMS_RD_BOOKING_CHANGE_PENDING`). Default fails closed until bound.
    fn read_pending_booking_change<'a>(
        &'a mut self,
        _reservation_id: &'a str,
        _now: i64,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Expire stale pending changes for a reservation (`pms_w002`).
    /// Default fails closed until bound.
    fn expire_pending_booking_changes<'a>(
        &'a mut self,
        _reservation_id: &'a str,
        _now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Insert the change proposal row (`pms_w003`). Default fails closed
    /// until bound.
    fn insert_booking_change<'a>(
        &'a mut self,
        _row: &'a PmsPublicBookingChangeInsert,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Insert the `purpose='change'` payment attempt (`pms_w004`).
    /// Default fails closed until bound.
    fn insert_change_payment<'a>(
        &'a mut self,
        _row: &'a PmsPublicBookingChangePaymentInsert,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(change_settlement_unavailable().into()) })
    }

    /// Due attempt ids for one drain turn
    /// (`PMS_RD_BOOKING_PAYMENT_PENDING`, binds `now - 300000` then
    /// `now - 30d`, `ORDER BY updated_at LIMIT 20`). Default fails closed
    /// until the adapter binds it.
    fn read_due_booking_payment_ids<'a>(
        &'a mut self,
        _pending_updated_before: i64,
        _expired_expires_after: i64,
    ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async { Err(booking_drain_unavailable().into()) })
    }

    /// Due refund attempt ids for one drain turn
    /// (`PMS_RD_BOOKING_PAYMENT_REFUNDS`, no binds, `LIMIT 20`). Default
    /// fails closed until the adapter binds it.
    fn read_due_booking_refund_ids<'a>(
        &'a mut self,
    ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async { Err(booking_drain_unavailable().into()) })
    }

    /// Clear one drained attempt's error (`pms_w039`). Default fails
    /// closed until the adapter binds it.
    fn mark_payment_drained<'a>(
        &'a mut self,
        _attempt_id: &'a str,
        _now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(booking_drain_unavailable().into()) })
    }

    /// Record one attempt's drain failure (`pms_w040`). Default fails
    /// closed until the adapter binds it.
    fn mark_payment_drain_failed<'a>(
        &'a mut self,
        _attempt_id: &'a str,
        _code: &'a str,
        _now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(booking_drain_unavailable().into()) })
    }

    /// Record one attempt's refund drain failure on its open refund
    /// requests (`pms_w041`). Default fails closed until bound.
    fn mark_refund_drain_failed<'a>(
        &'a mut self,
        _attempt_id: &'a str,
        _code: &'a str,
        _now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async { Err(booking_drain_unavailable().into()) })
    }

    /// Committed creation receipt response for this attempt
    /// (`PMS_RD_BOOKING_RECEIPT_BY_ATTEMPT`), for the status read's
    /// management token.
    fn read_attempt_receipt_response<'a>(
        &'a mut self,
        reservation_id: &'a str,
        attempt_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error>;

    /// Booking refund briefs for the manage view (`PMS_RD_REFUND_BRIEF`).
    /// Default fails closed until the adapter binds it.
    fn read_manage_refunds<'a>(
        &'a mut self,
        _reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsManageRefundRow>, Self::Error> {
        Box::pin(async { Err(booking_manage_unavailable().into()) })
    }

    /// Issued documents for the manage view (`PMS_RD_BOOKING_DOCUMENTS`).
    /// Default fails closed until the adapter binds it.
    fn read_manage_documents<'a>(
        &'a mut self,
        _property_id: &'a str,
        _reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsManageDocumentRow>, Self::Error> {
        Box::pin(async { Err(booking_manage_unavailable().into()) })
    }

    /// Still-pending change attempt for the manage view
    /// (`PMS_RD_CHANGE_PAYMENT_PENDING`). Default fails closed until bound.
    fn read_pending_change_payment<'a>(
        &'a mut self,
        _reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPendingChangePayment>, Self::Error> {
        Box::pin(async { Err(booking_manage_unavailable().into()) })
    }

    /// Rate records for the manage view's editable-rate projection.
    /// Default fails closed until the adapter binds it.
    fn read_manage_rates<'a>(
        &'a mut self,
        _property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async { Err(booking_manage_unavailable().into()) })
    }

    /// Commercial purchase flags for the property (`pmsPropertyPurchaseFlags`:
    /// `new-work`/`settle-existing`/`history`). Default fails closed until
    /// the commercial read is bound.
    fn purchase_flags<'a>(
        &'a mut self,
        _property_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsBookingPurchaseFlags, Self::Error> {
        Box::pin(async { Err(booking_manage_unavailable().into()) })
    }

    /// One issued document snapshot for the guest download
    /// (`PMS_RD_GUEST_BOOKING_DOCUMENT`). Default fails closed until bound.
    fn read_guest_document<'a>(
        &'a mut self,
        _document_id: &'a str,
        _property_id: &'a str,
        _reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsGuestDocumentRow>, Self::Error> {
        Box::pin(async { Err(booking_manage_unavailable().into()) })
    }

    /// Recovery match by booking number and guest email
    /// (`PMS_RD_BOOKING_RECORD_MATCH`). Default fails closed until bound.
    fn find_reservation_by_number_and_email<'a>(
        &'a mut self,
        _number: &'a str,
        _email: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRecoveryMatch>, Self::Error> {
        Box::pin(async { Err(booking_manage_unavailable().into()) })
    }
}

fn booking_manage_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_BOOKING_MANAGE_UNAVAILABLE",
        "Booking management reads are unavailable.",
    )
}

/// One `pms_booking_refund_requests` brief row (`PMS_RD_REFUND_BRIEF`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsManageRefundRow {
    pub id: String,
    pub amount_minor: i64,
    pub state: String,
    pub reason: String,
}

/// One issued-document brief row (`PMS_RD_BOOKING_DOCUMENTS`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsManageDocumentRow {
    pub id: String,
    pub kind: String,
    pub created_at: i64,
}

/// The still-pending change attempt (`PMS_RD_CHANGE_PAYMENT_PENDING`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPendingChangePayment {
    pub id: String,
    pub expires_at: i64,
}

/// One issued document row (`PMS_RD_GUEST_BOOKING_DOCUMENT`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsGuestDocumentRow {
    pub kind: String,
    pub snapshot_json: String,
    pub created_at: i64,
}

/// Recovery match: the reservation and its property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsRecoveryMatch {
    pub property_id: String,
    pub reservation_id: String,
}

/// Commercial purchase flags (`pmsPropertyPurchaseFlags`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmsBookingPurchaseFlags {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// One Stripe Checkout session creation request (`bookingCheckout`, pinned
/// fields; the transport port renders the retained form body).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingCheckoutRequest {
    pub livemode: bool,
    pub account_id: String,
    pub payment_id: String,
    pub guest_email: String,
    pub methods: Vec<String>,
    pub amount_minor: i64,
    pub success_url: String,
    /// Attempt expiry in ms; the transport renders
    /// `floor((expires_at + 60000) / 1000)` as retained.
    pub expires_at: i64,
}

/// One created Stripe Checkout session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingCheckoutSession {
    pub id: String,
    pub url: String,
}

/// Stripe transport port for the public checkout step. Composition binds
/// the retained `checkout/sessions` call (`key = pms-booking-{attempt}`).
pub trait PmsPublicBookingStripe: Send + Sync {
    /// Retained `PMS_STRIPE_LIVE_ENABLED === 'true'` gate for live accounts.
    fn live_enabled(&self) -> bool;
    fn create_checkout_session<'a>(
        &'a self,
        request: &'a PmsPublicBookingCheckoutRequest,
    ) -> PmsBoardFuture<'a, PmsPublicBookingCheckoutSession, BusinessError>;
}

/// One Stripe Checkout session read (`checkout/sessions/{id}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingCheckoutFacts {
    pub payment_status: String,
    pub status: String,
    pub payment_intent_id: Option<String>,
}

/// One Stripe PaymentIntent read (`payment_intents/{id}`); `payment_id` is
/// the retained `metadata[pms_booking_payment_id]` binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPublicBookingPaymentIntentFacts {
    pub id: String,
    pub status: String,
    pub amount_received: i64,
    pub currency: String,
    pub payment_id: Option<String>,
}

/// Stripe read transport for settlement reconciliation. Composition binds
/// the retained session/intent reads, the open-session expiry and the
/// verified provider success time (POS `verifiedStripePaymentTime`); this
/// module mints no provider result.
pub trait PmsPublicBookingStripeReader: Send + Sync {
    fn checkout_session<'a>(
        &'a self,
        livemode: bool,
        account_id: &'a str,
        checkout_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsPublicBookingCheckoutFacts, BusinessError>;
    fn expire_checkout_session<'a>(
        &'a self,
        livemode: bool,
        account_id: &'a str,
        checkout_id: &'a str,
        payment_id: &'a str,
    ) -> PmsBoardFuture<'a, (), BusinessError>;
    fn payment_intent<'a>(
        &'a self,
        livemode: bool,
        account_id: &'a str,
        intent_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsPublicBookingPaymentIntentFacts, BusinessError>;
    /// Verified provider completion time in ms (retained row value when
    /// known, else the verified `payment_intent.succeeded` event time).
    #[allow(clippy::too_many_arguments)]
    fn verified_payment_time<'a>(
        &'a self,
        livemode: bool,
        account_id: &'a str,
        intent_id: &'a str,
        known: Option<i64>,
        created_at: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, i64, BusinessError>;
}

fn stripe_reader_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_STRIPE_UNAVAILABLE",
        "Booking payment status needs the Stripe reader port.",
    )
}

/// Fail-closed default reader: no provider fact is ever minted.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailablePmsBookingStripeReader;

impl PmsPublicBookingStripeReader for UnavailablePmsBookingStripeReader {
    fn checkout_session<'a>(
        &'a self,
        _livemode: bool,
        _account_id: &'a str,
        _checkout_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsPublicBookingCheckoutFacts, BusinessError> {
        Box::pin(async { Err(stripe_reader_unavailable()) })
    }

    fn expire_checkout_session<'a>(
        &'a self,
        _livemode: bool,
        _account_id: &'a str,
        _checkout_id: &'a str,
        _payment_id: &'a str,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async { Err(stripe_reader_unavailable()) })
    }

    fn payment_intent<'a>(
        &'a self,
        _livemode: bool,
        _account_id: &'a str,
        _intent_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsPublicBookingPaymentIntentFacts, BusinessError> {
        Box::pin(async { Err(stripe_reader_unavailable()) })
    }

    fn verified_payment_time<'a>(
        &'a self,
        _livemode: bool,
        _account_id: &'a str,
        _intent_id: &'a str,
        _known: Option<i64>,
        _created_at: i64,
        _now: i64,
    ) -> PmsBoardFuture<'a, i64, BusinessError> {
        Box::pin(async { Err(stripe_reader_unavailable()) })
    }
}

/// Settlement outcome: the terminal (or untouched) attempt status and
/// whether the provider reported this attempt paid in this reconcile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsBookingSettlementOutcome {
    pub status: String,
    pub paid: bool,
}

/// Outcome counters for one bounded booking-payment drain turn.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PmsBookingPaymentDrainReport {
    pub reconciled: usize,
    pub reconcile_failed: usize,
    pub refunds_processed: usize,
    pub refunds_failed: usize,
}

fn booking_drain_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_BOOKING_DRAIN_UNAVAILABLE",
        "Booking payment drain is not available yet.",
    )
}

/// Retained drain failure code: a business error's code, else the
/// phase fallback (`PMS_PAYMENT_REVIEW` / `PMS_REFUND_REVIEW`).
pub trait PmsBookingFailureCode {
    fn failure_code(&self, fallback: &str) -> String;
}

impl PmsBookingFailureCode for BusinessError {
    fn failure_code(&self, _fallback: &str) -> String {
        self.code.to_owned()
    }
}

/// Retained `String(code).slice(0, 100)` bound on recorded failures.
fn drain_failure_text(code: &str) -> String {
    code.chars().take(100).collect()
}

/// Retained `processBookingRefund` port for one due refund attempt.
/// Composition binds the retained request headers and Holding id; this
/// module mints no refund result.
pub trait PmsBookingRefundProcessor: Send + Sync {
    fn process_booking_refund<'a>(
        &'a self,
        payment_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), BusinessError>;
}

/// Fail-closed default processor: no refund is ever minted.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailablePmsBookingRefundProcessor;

impl PmsBookingRefundProcessor for UnavailablePmsBookingRefundProcessor {
    fn process_booking_refund<'a>(
        &'a self,
        _payment_id: &'a str,
        _now: i64,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async { Err(booking_drain_unavailable()) })
    }
}

fn payment_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_PAYMENT_NOT_FOUND",
        "Booking payment not found",
    )
}

fn payment_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_PAYMENT_MISMATCH",
        "Payment needs Finance review",
    )
}

fn payment_token_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "PMS_PAYMENT_TOKEN",
        "Invalid booking payment token",
    )
}

fn public_invalid() -> BusinessError {
    BusinessError::invalid("PMS_PUBLIC_BOOKING_INVALID", "Review the booking details.")
}

fn quote_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PMS_QUOTE_INVALID",
        "Search again for a fresh quote",
    )
}

fn quote_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_QUOTE_CHANGED",
        "Price or policy changed. Review a fresh quote",
    )
}

struct PublicRequest {
    property_id: String,
    quote_token: String,
    guest_name: String,
    guest_email: String,
    guest_phone: String,
    notes: String,
}

fn text_field(object: &Value, key: &str) -> Result<String, BusinessError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(public_invalid)
}

/// Retained `publicReservationSchema` parse (trimmed bounds only; the
/// planner re-validates the guest/room semantics it consumes).
fn parse_public_request(raw: &Value) -> Result<PublicRequest, BusinessError> {
    let object = raw.as_object().ok_or_else(public_invalid)?;
    let property_id = text_field(raw, "propertyId")?;
    if property_id.is_empty() || property_id.chars().count() > 128 {
        return Err(public_invalid());
    }
    let quote_token = text_field(raw, "quoteToken")?;
    if quote_token.is_empty() || quote_token.chars().count() > 100_000 {
        return Err(public_invalid());
    }
    let guest = object.get("guest").ok_or_else(public_invalid)?;
    let name = ecma_trim(&text_field(guest, "name")?).to_owned();
    let email = ecma_trim(&text_field(guest, "email")?).to_owned();
    let phone = ecma_trim(&text_field(guest, "phone")?).to_owned();
    if !(1..=200).contains(&name.chars().count())
        || email.is_empty()
        || email.chars().count() > 254
        || !email.contains('@')
        || email.chars().any(|c| c.is_whitespace() || c.is_control())
        || !(1..=80).contains(&phone.chars().count())
    {
        return Err(public_invalid());
    }
    let notes = match object.get("notes") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) => ecma_trim(value).to_owned(),
        Some(_) => return Err(public_invalid()),
    };
    if notes.chars().count() > 2_000 {
        return Err(public_invalid());
    }
    Ok(PublicRequest {
        property_id,
        quote_token,
        guest_name: name,
        guest_email: email,
        guest_phone: phone,
        notes,
    })
}

fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.chars().count() == 36
        && [8, 13, 18, 23].iter().all(|&i| bytes[i] == b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| [8, 13, 18, 23].contains(&i) || b.is_ascii_hexdigit())
}

fn valid_date(value: &str) -> bool {
    let mut parts = value.split('-');
    let (Some(y), Some(m), Some(d), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if y.chars().count() != 4 || m.chars().count() != 2 || d.chars().count() != 2 {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<i64>(), m.parse::<u32>(), d.parse::<u32>()) else {
        return false;
    };
    if !(1..=12).contains(&m) {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ][(m - 1) as usize];
    (1..=days).contains(&d)
}

fn b64url_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(ALPHABET[(first >> 2) as usize] as char);
        out.push(ALPHABET[(((first & 0b11) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(third & 0b11_1111) as usize] as char);
        }
    }
    out
}

fn b64url_decode(value: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some(u32::from(byte - b'A')),
            b'a'..=b'z' => Some(u32::from(byte - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(byte - b'0' + 52)),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    };
    if value.is_empty() || value.chars().count() % 4 == 1 || !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(value.len() / 4 * 3 + 2);
    for chunk in bytes.chunks(4) {
        let mut buffer: u32 = 0;
        for byte in chunk {
            buffer = (buffer << 6) | digit(*byte)?;
        }
        let padding = 4 - chunk.len();
        buffer <<= 6 * padding as u32;
        out.push((buffer >> 16) as u8);
        if chunk.len() > 2 {
            out.push((buffer >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(buffer as u8);
        }
    }
    Some(out)
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let mut difference = (left.len() ^ right.len()) as u8;
    for i in 0..left.len().max(right.len()) {
        difference |= left.get(i).copied().unwrap_or(0) ^ right.get(i).copied().unwrap_or(0);
    }
    difference == 0
}

/// Retained `readQuote`: signed `{quote, expires}` base64url payload.
fn read_quote(token: &str, secret: &str, now: i64) -> Result<Value, BusinessError> {
    let mut pieces = token.split('.');
    let (payload, signature) = match (pieces.next(), pieces.next()) {
        (Some(payload), Some(signature))
            if pieces.next().is_none() && !payload.is_empty() && !signature.is_empty() =>
        {
            (payload, signature)
        }
        _ => return Err(quote_invalid()),
    };
    if !constant_time_eq(
        signature.as_bytes(),
        sign_booking_value(secret, payload).as_bytes(),
    ) {
        return Err(quote_invalid());
    }
    let decoded = b64url_decode(payload)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(quote_invalid)?;
    let data: Value = serde_json::from_str(&decoded).map_err(|_| quote_invalid())?;
    let expires = data
        .get("expires")
        .and_then(Value::as_i64)
        .ok_or_else(quote_invalid)?;
    if expires <= now {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "PMS_QUOTE_EXPIRED",
            "Your quote expired. Review a fresh quote",
        ));
    }
    data.get("quote").cloned().ok_or_else(quote_invalid)
}

fn json_string(value: &str) -> String {
    serde_json::to_string(&Value::from(value)).unwrap_or_default()
}

/// Render one collection policy in the planner's canonical key order
/// (the order `JSON.stringify(bookingQuote(...))` carries it).
fn render_collection(value: &Value) -> Result<String, BusinessError> {
    let object = value.as_object().ok_or_else(quote_changed)?;
    let method = object.get("method").and_then(Value::as_str).unwrap_or("");
    let deposit = object
        .get("depositPercent")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut parts = vec![
        format!("\"method\":{}", json_string(method)),
        format!("\"depositPercent\":{deposit}"),
    ];
    match object.get("changesAllowed") {
        Some(value) => parts.push(format!("\"changesAllowed\":{value}")),
        None => parts.push("\"changesAllowed\":true".to_owned()),
    }
    for key in [
        "cancellationsAllowed",
        "cancellationDays",
        "cancellationTime",
        "cancellationFeePercent",
    ] {
        if let Some(value) = object.get(key) {
            parts.push(format!("\"{key}\":{value}"));
        }
    }
    Ok(format!("{{{}}}", parts.join(",")))
}

fn render_policy(value: &Value) -> Result<String, BusinessError> {
    let deadline = value
        .get("deadline")
        .and_then(Value::as_i64)
        .ok_or_else(quote_changed)?;
    let timezone = value
        .get("timezone")
        .and_then(Value::as_str)
        .ok_or_else(quote_changed)?;
    let payment = value
        .get("payment")
        .and_then(Value::as_str)
        .ok_or_else(quote_changed)?;
    let fee = value
        .get("feeTaxBps")
        .and_then(Value::as_i64)
        .ok_or_else(quote_changed)?;
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(quote_changed)?;
    let mut parts = vec![
        format!("\"deadline\":{deadline}"),
        format!("\"timezone\":{}", json_string(timezone)),
        format!("\"payment\":{}", json_string(payment)),
    ];
    if let Some(collection) = value.get("collection")
        && !collection.is_null() {
            parts.push(format!("\"collection\":{}", render_collection(collection)?));
        }
    parts.push(format!("\"feeTaxBps\":{fee}"));
    parts.push(format!("\"text\":{}", json_string(text)));
    Ok(format!("{{{}}}", parts.join(",")))
}

/// Re-render the signed quote in the canonical `bookingQuote` field order
/// so the planner's string comparison is the retained
/// `JSON.stringify(fresh) !== JSON.stringify(quoted)` check. Any missing
/// or mistyped field reads as "changed", never as fresh.
fn render_quoted_quote(quoted: &Value, currency_fallback: &str) -> Result<String, BusinessError> {
    let property_id = quoted
        .get("propertyId")
        .and_then(Value::as_str)
        .ok_or_else(quote_changed)?;
    let currency = quoted
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or(currency_fallback);
    let lines = quoted
        .get("lines")
        .and_then(Value::as_array)
        .ok_or_else(quote_changed)?;
    let mut rendered_lines = Vec::with_capacity(lines.len());
    for line in lines {
        let text = |key: &str| {
            line.get(key)
                .and_then(Value::as_str)
                .ok_or_else(quote_changed)
                .map(str::to_owned)
        };
        let int = |key: &str| {
            line.get(key)
                .and_then(Value::as_i64)
                .ok_or_else(quote_changed)
        };
        let child_ages = line
            .get("childAges")
            .and_then(Value::as_array)
            .ok_or_else(quote_changed)?;
        let mut child_rendered = Vec::with_capacity(child_ages.len());
        for age in child_ages {
            child_rendered.push(age.as_i64().ok_or_else(quote_changed)?.to_string());
        }
        let nights = line
            .get("nights")
            .and_then(Value::as_array)
            .ok_or_else(quote_changed)?;
        let mut nights_rendered = Vec::with_capacity(nights.len());
        for night in nights {
            let date = night
                .get("date")
                .and_then(Value::as_str)
                .ok_or_else(quote_changed)?;
            let net = night
                .get("net")
                .and_then(Value::as_i64)
                .ok_or_else(quote_changed)?;
            let service = night
                .get("service")
                .and_then(Value::as_i64)
                .ok_or_else(quote_changed)?;
            let tax = night
                .get("tax")
                .and_then(Value::as_i64)
                .ok_or_else(quote_changed)?;
            let total_night = night
                .get("total")
                .and_then(Value::as_i64)
                .ok_or_else(quote_changed)?;
            nights_rendered.push(format!(
                "{{\"date\":{},\"net\":{net},\"service\":{service},\"tax\":{tax},\"total\":{total_night}}}",
                json_string(date)
            ));
        }
        let policy_part = match line.get("policy") {
            None | Some(Value::Null) => String::new(),
            Some(policy) => format!(",\"policy\":{}", render_policy(policy)?),
        };
        rendered_lines.push(format!(
            "{{\"typeId\":{},\"rateId\":{},\"arrival\":{},\"departure\":{},\"adults\":{},\"childAges\":[{}],\"quantity\":{},\"roomName\":{},\"rateName\":{},\"inclusions\":{}{},\"nights\":[{}],\"total\":{},\"dueNow\":{},\"dueAtHotel\":{},\"collection\":{}}}",
            json_string(&text("typeId")?),
            json_string(&text("rateId")?),
            json_string(&text("arrival")?),
            json_string(&text("departure")?),
            int("adults")?,
            child_rendered.join(","),
            int("quantity")?,
            json_string(&text("roomName")?),
            json_string(&text("rateName")?),
            json_string(&text("inclusions")?),
            policy_part,
            nights_rendered.join(","),
            int("total")?,
            int("dueNow")?,
            int("dueAtHotel")?,
            render_collection(line.get("collection").ok_or_else(quote_changed)?)?,
        ));
    }
    let total = quoted
        .get("total")
        .and_then(Value::as_i64)
        .ok_or_else(quote_changed)?;
    let due_now = quoted
        .get("dueNow")
        .and_then(Value::as_i64)
        .ok_or_else(quote_changed)?;
    let due_at_hotel = quoted
        .get("dueAtHotel")
        .and_then(Value::as_i64)
        .ok_or_else(quote_changed)?;
    let policy_part = match quoted.get("policy") {
        None | Some(Value::Null) => String::new(),
        Some(policy) => format!(",\"policy\":{}", render_policy(policy)?),
    };
    Ok(format!(
        "{{\"propertyId\":{},\"currency\":{},\"lines\":[{}],\"total\":{total},\"dueNow\":{due_now},\"dueAtHotel\":{due_at_hotel}{policy_part}}}",
        json_string(property_id),
        json_string(currency),
        rendered_lines.join(","),
    ))
}

/// Map the simulate planner's failures onto the retained static business
/// codes. Abort-class (structural) failures keep the landed closed-set
/// mapping; collect-class codes keep their code with a static message.
fn simulate_business(error: &SimulateError) -> BusinessError {
    if error.abort {
        return error.abort_business_error();
    }
    let message = match error.code.as_str() {
        "PMS_QUOTE_CHANGED" => "Price or policy changed. Review a fresh quote",
        "PMS_SOLD_OUT" => "Not enough rooms on the requested date",
        "PMS_INVALID_DATES" => "Review the stay dates",
        "PMS_RATE_UNAVAILABLE" => "Rate is unavailable for these dates",
        "PMS_RATE_RESTRICTION" => "Stay length or occupancy exceeds this room's limits",
        "PMS_CHILD_RATE_REQUIRED" => "This rate has no configured price for a child's age",
        "PMS_MONEY_OVERFLOW" => "Booking total exceeds supported amount",
        "PMS_BLOCK_UNAVAILABLE" => "Group quota is unavailable or full",
        "PMS_EXTERNAL_REF_EXISTS" => "A booking reference for this channel already exists",
        "PMS_GUEST_REQUIRED" => "Enter guest details",
        "PMS_POLICY_TIME" => "Cancellation time does not exist on this date; contact the hotel",
        "PMS_RECORD_NOT_FOUND" => "Hotel item not found in this workspace.",
        _ => return record_invalid(),
    };
    let code: &'static str = match error.code.as_str() {
        "PMS_QUOTE_CHANGED" => "PMS_QUOTE_CHANGED",
        "PMS_SOLD_OUT" => "PMS_SOLD_OUT",
        "PMS_INVALID_DATES" => "PMS_INVALID_DATES",
        "PMS_RATE_UNAVAILABLE" => "PMS_RATE_UNAVAILABLE",
        "PMS_RATE_RESTRICTION" => "PMS_RATE_RESTRICTION",
        "PMS_CHILD_RATE_REQUIRED" => "PMS_CHILD_RATE_REQUIRED",
        "PMS_MONEY_OVERFLOW" => "PMS_MONEY_OVERFLOW",
        "PMS_BLOCK_UNAVAILABLE" => "PMS_BLOCK_UNAVAILABLE",
        "PMS_EXTERNAL_REF_EXISTS" => "PMS_EXTERNAL_REF_EXISTS",
        "PMS_GUEST_REQUIRED" => "PMS_GUEST_REQUIRED",
        "PMS_POLICY_TIME" => "PMS_POLICY_TIME",
        _ => "PMS_RECORD_NOT_FOUND",
    };
    BusinessError::new(error.kind, code, message)
}

/// Deterministic uuid-shaped identity for one row this producer creates,
/// derived from the idempotency key (the retained engine mints a UUID;
/// one key stays on one record).
fn public_booking_id(key: &str, ordinal: &str) -> String {
    let digest = Sha256::digest(format!("pms-public-booking:{key}:{ordinal}").as_bytes());
    let hexed = hex::encode(digest);
    format!(
        "{}-{}-{}-{}-{}",
        &hexed[0..8],
        &hexed[8..12],
        &hexed[12..16],
        &hexed[16..20],
        &hexed[20..32]
    )
}

fn planner_uuids(key: &str, total_quantity: i64) -> Vec<String> {
    let mut uuids = vec![
        public_booking_id(key, "guest"),
        public_booking_id(key, "number"),
        public_booking_id(key, "reservation"),
    ];
    for index in 0..total_quantity {
        uuids.push(public_booking_id(key, &format!("account-{index}")));
        uuids.push(public_booking_id(key, &format!("stay-{index}")));
    }
    uuids
}

/// Retained `publicSelections` over the quoted lines.
fn public_selections(
    _property: &PmsPropertyRow,
    config: &Value,
    records: &[PmsRecord],
    quoted: &Value,
    now: i64,
) -> Result<Vec<ReservationLineInput>, BusinessError> {
    let booking = config.get("booking").ok_or_else(not_found)?;
    if booking.get("published").and_then(Value::as_bool) != Some(true) {
        return Err(not_found());
    }
    let rate_ids: Vec<&str> = booking
        .get("rateIds")
        .and_then(Value::as_array)
        .ok_or_else(record_invalid)?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let lines = quoted
        .get("lines")
        .and_then(Value::as_array)
        .ok_or_else(public_invalid)?;
    if lines.is_empty() || lines.len() > 10 {
        return Err(public_invalid());
    }
    let timezone = config
        .get("timezone")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?;
    let zone = jiff::tz::TimeZone::get(timezone).map_err(|_| record_invalid())?;
    let stamp = jiff::Timestamp::from_millisecond(now).map_err(|_| record_invalid())?;
    let today = stamp.to_zoned(zone).date().to_string();
    let mut parsed = Vec::with_capacity(lines.len());
    let mut quantity_total: i64 = 0;
    for line in lines {
        let field = |key: &str| -> Result<String, BusinessError> {
            line.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(public_invalid)
        };
        let type_id = field("typeId")?;
        let rate_id = field("rateId")?;
        let arrival = field("arrival")?;
        let departure = field("departure")?;
        if type_id.is_empty()
            || type_id.chars().count() > 128
            || rate_id.is_empty()
            || rate_id.chars().count() > 128
            || !valid_date(&arrival)
            || !valid_date(&departure)
        {
            return Err(public_invalid());
        }
        let adults = line
            .get("adults")
            .and_then(Value::as_i64)
            .ok_or_else(public_invalid)?;
        if !(1..=50).contains(&adults) {
            return Err(public_invalid());
        }
        let child_ages: Vec<i64> = match line.get("childAges") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(values)) if values.len() <= 20 => values
                .iter()
                .map(|value| value.as_i64().ok_or_else(public_invalid))
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err(public_invalid()),
        };
        if child_ages.iter().any(|age| !(0..=17).contains(age)) {
            return Err(public_invalid());
        }
        let quantity = match line.get("quantity") {
            None | Some(Value::Null) => 1,
            Some(value) => value.as_i64().ok_or_else(public_invalid)?,
        };
        if !(1..=200).contains(&quantity) {
            return Err(public_invalid());
        }
        quantity_total += quantity;
        if quantity_total > 20 {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "PMS_ROOM_LIMIT",
                "Book at most 20 rooms online; contact the hotel for groups",
            ));
        }
        let rate = records
            .iter()
            .find(|r| r.kind == "rate" && r.id == rate_id)
            .ok_or_else(record_invalid)?;
        if !rate_ids.contains(&rate_id.as_str())
            || rate.data.get("market").and_then(Value::as_str) != Some("public")
        {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "PMS_RATE_UNAVAILABLE",
                "Choose an available public rate",
            ));
        }
        if arrival < today {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "PMS_PAST_ARRIVAL",
                "Choose a current or future arrival date",
            ));
        }
        parsed.push(ReservationLineInput {
            type_id,
            rate_id,
            arrival,
            departure,
            adults,
            child_ages,
            quantity,
        });
    }
    Ok(parsed)
}

fn valid_checkout_url(url: &str) -> bool {
    let Some((_, host)) = url.split_once("://") else {
        return false;
    };
    let host = host.split(['/', ':', '?', '#']).next().unwrap_or("");
    host == "checkout.stripe.com"
}

/// Retained `collectionAmounts` due-now for one stay's allocation leg.
fn stay_due_now(total: i64, collection: Option<&Value>) -> Result<i64, BusinessError> {
    let method = collection
        .and_then(|c| c.get("method"))
        .and_then(Value::as_str)
        .unwrap_or("pay_at_hotel");
    match method {
        "full" => Ok(total),
        "deposit" => {
            let percent = collection
                .and_then(|c| c.get("depositPercent"))
                .and_then(Value::as_i64)
                .unwrap_or(30);
            let due = (i128::from(total) * i128::from(percent) + 99) / 100;
            i64::try_from(due).map_err(|_| record_invalid())
        }
        _ => Ok(0),
    }
}

/// Retained `bookingCheckout`. A payment that already left
/// `payment_pending` (or whose attempt expired) delegates to
/// `bookingPaymentStatus` (`pms-booking.ts:636-639`), threaded with the
/// caller's Stripe reader, mail cipher and history guard; composition
/// binds the real reader/guard.
struct BookingCheckout<'a, R, S: ?Sized, T: ?Sized, C: ?Sized, G: ?Sized> {
    repository: &'a mut R,
    stripe: &'a S,
    reader: &'a T,
    cipher: &'a C,
    guard: &'a G,
    config: &'a PmsBookingMailConfig,
    attempt_id: &'a str,
    management_token: Option<String>,
    now: i64,
}

async fn booking_checkout<R, S, T, C, G>(
    checkout: BookingCheckout<'_, R, S, T, C, G>,
) -> Result<PublicBookingResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripe + ?Sized,
    T: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    let BookingCheckout {
        repository,
        stripe,
        reader,
        cipher,
        guard,
        config,
        attempt_id,
        management_token,
        now,
    } = checkout;
    let row = repository.read_payment(attempt_id).await?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "PMS_PAYMENT_NOT_FOUND",
            "Booking payment not found",
        )
    })?;
    let attempt_token = booking_link_token(&config.secret, PmsBookingLinkKind::Payment, attempt_id);
    if row.status != "payment_pending" || row.expires_at <= now {
        let status = booking_payment_status(
            repository,
            reader,
            cipher,
            guard,
            config,
            &attempt_token,
            now,
        )
        .await?;
        let mut summary = status.summary;
        summary.state = status.status.clone();
        return Ok(PublicBookingResponse {
            summary,
            management_token: management_token.or(status.management_token),
            attempt_token: Some(status.attempt_token),
            checkout_url: status.checkout_url,
            expires_at: Some(status.expires_at),
        });
    }
    let facts = repository
        .load_mail_facts(&row.property_id, &row.reservation_id)
        .await?;
    let mut summary = booking_summary(&facts, now)?;
    let mut checkout_url = row.checkout_url.clone();
    if row.checkout_id.is_none() {
        let guest_email = facts
            .guest
            .data
            .get("email")
            .and_then(Value::as_str)
            .filter(|email| !email.is_empty())
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Conflict,
                    "PMS_GUEST_EMAIL_REQUIRED",
                    "Guest email is required for booking payment",
                )
            })?
            .to_owned();
        let methods: Vec<String> = serde_json::from_str::<Vec<Value>>(&row.methods_json)
            .map_err(|_| record_invalid())?
            .iter()
            .map(|method| {
                method
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(record_invalid)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let success_url = config.public_url(
            &row.holding_slug,
            &format!(
                "/{}?attempt={}",
                encode_uri_component(&row.property_id),
                encode_uri_component(&attempt_token)
            ),
        );
        let session = stripe
            .create_checkout_session(&PmsPublicBookingCheckoutRequest {
                livemode: row.livemode,
                account_id: row.account_id.clone(),
                payment_id: row.id.clone(),
                guest_email,
                methods,
                amount_minor: row.amount_minor,
                success_url,
                expires_at: row.expires_at,
            })
            .await?;
        if !valid_checkout_url(&session.url) {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_CHECKOUT_URL_INVALID",
                "Stripe did not return a valid checkout URL",
            )
            .into());
        }
        repository
            .write_checkout_session(&row.id, &session.id, &session.url, now)
            .await?;
        checkout_url = Some(session.url);
    }
    summary.state = "payment_pending".to_owned();
    Ok(PublicBookingResponse {
        summary,
        management_token,
        attempt_token: Some(attempt_token),
        checkout_url,
        expires_at: Some(row.expires_at),
    })
}

/// Create one public website reservation (retained `createPublicReservation`).
///
/// `raw` is the retained `publicReservationSchema` body; `key` is the
/// caller-supplied idempotency UUID. Pay-at-hotel completes inline
/// (summary + management token, confirmation mail queued); a positive
/// due-now instead inserts the payment attempt, captures the requested
/// money, issues the management token without mail, and returns the
/// Stripe checkout shape (`state: payment_pending`). The reader, cipher
/// and guard thread through to `booking_checkout`, whose non-pending
/// branch reconciles via `booking_payment_status`.
#[allow(clippy::too_many_arguments)]
pub async fn create_public_reservation<R, S, T, C, G>(
    repository: &mut R,
    stripe: &S,
    reader: &T,
    cipher: &C,
    guard: &G,
    config: &PmsBookingMailConfig,
    slug: &str,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<PublicBookingResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripe + ?Sized,
    T: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    let request = parse_public_request(raw)?;
    if !valid_uuid(key) {
        return Err(public_invalid().into());
    }
    // Retained digest over `JSON.stringify(parsed request)` in schema order.
    let rendered_request = format!(
        "{{\"propertyId\":{},\"quoteToken\":{},\"guest\":{{\"name\":{},\"email\":{},\"phone\":{}}},\"notes\":{}}}",
        json_string(&request.property_id),
        json_string(&request.quote_token),
        json_string(&request.guest_name),
        json_string(&request.guest_email),
        json_string(&request.guest_phone),
        json_string(&request.notes),
    );
    let digest = booking_token_hash(&rendered_request);

    let snapshot = repository
        .load_locked_snapshot(&request.property_id)
        .await?;
    if snapshot.property.id != request.property_id {
        return Err(not_found().into());
    }
    let property = snapshot.property.clone();
    let initial_records = snapshot.records.clone();
    let config_value: Value =
        serde_json::from_str(&property.config_json).map_err(|_| record_invalid())?;

    if let Some(old) = repository.read_receipt(key).await? {
        if old.body_hash != digest {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PMS_KEY_REUSED",
                "Use a new request key for a different booking",
            )
            .into());
        }
        let Some(response_json) = old.response_json else {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PMS_ALREADY_CONFIRMED",
                "This booking was already confirmed. Use your confirmation email to manage it",
            )
            .into());
        };
        let receipt: Value = serde_json::from_str(&response_json).map_err(|_| record_invalid())?;
        if let Some(attempt_id) = receipt.get("attemptId").and_then(Value::as_str) {
            if attempt_id.is_empty() {
                return Err(record_invalid().into());
            }
            let attempt_id = attempt_id.to_owned();
            let management = receipt
                .get("managementToken")
                .and_then(Value::as_str)
                .map(str::to_owned);
            return booking_checkout(BookingCheckout {
                repository,
                stripe,
                reader,
                cipher,
                guard,
                config,
                attempt_id: &attempt_id,
                management_token: management,
                now,
            })
            .await;
        }
        let management_token = receipt
            .get("managementToken")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(record_invalid)?;
        let mut summary_value = receipt.clone();
        if let Some(object) = summary_value.as_object_mut() {
            object.remove("managementToken");
        }
        let summary: PmsBookingSummary =
            serde_json::from_value(summary_value).map_err(|_| record_invalid())?;
        return Ok(PublicBookingResponse {
            summary,
            management_token: Some(management_token),
            attempt_token: None,
            checkout_url: None,
            expires_at: None,
        });
    }

    let quoted = read_quote(&request.quote_token, &config.secret, now)?;
    if quoted.get("propertyId").and_then(Value::as_str) != Some(property.id.as_str()) {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "PMS_QUOTE_INVALID",
            "Quote belongs to another hotel",
        )
        .into());
    }
    let lines = public_selections(&property, &config_value, &initial_records, &quoted, now)?;

    let cutover = project_cutover_facts(&property, &property.company_id)
        .map_err(R::Error::from)?
        .ok_or_else(|| R::Error::from(not_found()))?;
    let currency_fallback = cutover.currency.clone().unwrap_or_default();
    let rendered_quote = render_quoted_quote(&quoted, &currency_fallback)?;
    let uuids = planner_uuids(key, lines.iter().map(|line| line.quantity).sum());
    let uuid_refs: Vec<&str> = uuids.iter().map(String::as_str).collect();
    let deadline_port = JiffLocalDeadline;
    let make_context = |booking_policy| ReservationContext {
        business_date: &property.business_date,
        property_id: &property.id,
        currency: &currency_fallback,
        user_id: "guest:website",
        now,
        pricing: cutover.pricing,
        booking_policy,
        deadline_port: &deadline_port,
    };
    let booking_policy = cutover.booking.as_ref().map(|facts| facts.simulate_facts());
    let make_input = |payment_pending: bool| ReservationCreateInput {
        guest_id: None,
        guest: Some(ReservationGuestInput {
            name: request.guest_name.clone(),
            email: request.guest_email.clone(),
            phone: request.guest_phone.clone(),
        }),
        source: "website".to_owned(),
        campaign_code: String::new(),
        external_ref: String::new(),
        group_name: String::new(),
        notes: request.notes.clone(),
        block_id: String::new(),
        payment_pending,
        quote: Some(rendered_quote.clone()),
        rooms: lines.clone(),
    };

    // Fresh-quote revalidation on a throwaway clone (the retained
    // `bookingQuote` + stringify comparison), before any gate or write.
    let mut trial = initial_records.clone();
    plan_reservation_create(
        &mut trial,
        &make_input(false),
        &uuid_refs,
        &make_context(booking_policy),
    )
    .map_err(|error| R::Error::from(simulate_business(&error)))?;

    let currency = quoted
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or(&currency_fallback)
        .to_owned();
    let total = quoted
        .get("total")
        .and_then(Value::as_i64)
        .ok_or_else(record_invalid)?;
    let due_now = quoted
        .get("dueNow")
        .and_then(Value::as_i64)
        .ok_or_else(record_invalid)?;
    if currency != "THB" || total <= 0 {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "PMS_STRIPE_CURRENCY",
            "Booking requires a positive THB quote",
        )
        .into());
    }
    let stripe_booking = due_now > 0;
    let connection = if stripe_booking {
        repository.read_pos_connection(&property.company_id).await?
    } else {
        None
    };
    if stripe_booking {
        let usable = connection.as_ref().is_some_and(|c| {
            !c.account_id.is_empty()
                && !(c.livemode && !stripe.live_enabled())
                && (c.card_enabled || c.promptpay_enabled)
        });
        if !usable {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PAYMENT_UNAVAILABLE",
                "Online booking payment is unavailable for this company",
            )
            .into());
        }
        let approved = config_value
            .get("onlineAccounting")
            .and_then(|o| o.get("approvedBy"))
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty());
        if !approved {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PMS_ONLINE_ACCOUNTING_REQUIRED",
                "Finance must approve refund and unallocated receipt accounts before online payment",
            )
            .into());
        }
    }

    let mut records = initial_records.clone();
    let reservation_id = plan_reservation_create(
        &mut records,
        &make_input(stripe_booking),
        &uuid_refs,
        &make_context(booking_policy),
    )
    .map_err(|error| R::Error::from(simulate_business(&error)))?;

    let money_facts = MoneyCaptureFacts {
        business_date: property.business_date.clone(),
        currency: currency.clone(),
        currency_scale: Some(cutover.currency_scale),
    };
    let money_plan = plan_money_capture(&initial_records, &records, &money_facts, &[], &[])?;
    if !money_plan.entries.is_empty() {
        // Retained `PUBLIC_BOOKING_FINANCIAL_EFFECT` guard: creation
        // must not post Finance entries.
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PUBLIC_BOOKING_FINANCIAL_EFFECT",
            "PUBLIC_BOOKING_FINANCIAL_EFFECT",
        )
        .into());
    }
    repository
        .persist_snapshot(&property, &initial_records, &records, now)
        .await?;
    if !money_plan.quotes.is_empty() {
        repository
            .capture_money_quotes(&property.company_id, &money_plan.quotes)
            .await?;
    }

    if !stripe_booking {
        let queued = queue_booking_mail(
            repository,
            cipher,
            config,
            &property.id,
            &reservation_id,
            slug,
            PmsBookingMailKind::Confirmation,
            &public_booking_id(key, "token"),
            &public_booking_id(key, "mail"),
            now,
        )
        .await?;
        let summary =
            booking_management_summary(repository, &property.id, &reservation_id, now).await?;
        let mut response_value = serde_json::to_value(&summary).map_err(|_| record_invalid())?;
        if let Some(object) = response_value.as_object_mut() {
            object.insert(
                "managementToken".to_owned(),
                Value::String(queued.token.clone()),
            );
        }
        let response_json = serde_json::to_string(&response_value).map_err(|_| record_invalid())?;
        repository
            .insert_receipt(
                key,
                &property.id,
                &digest,
                &reservation_id,
                &response_json,
                now,
            )
            .await?;
        return Ok(PublicBookingResponse {
            summary,
            management_token: Some(queued.token),
            attempt_token: None,
            checkout_url: None,
            expires_at: None,
        });
    }

    let connection = connection.ok_or_else(record_invalid)?;
    let attempt_id = public_booking_id(key, "attempt");
    let expires_at = now.saturating_add(PUBLIC_BOOKING_ATTEMPT_TTL_MS);
    let mut stays: Vec<&PmsRecord> = records
        .iter()
        .filter(|r| {
            r.kind == "stay"
                && r.data.get("reservationId").and_then(Value::as_str)
                    == Some(reservation_id.as_str())
        })
        .collect();
    stays.sort_by(|a, b| a.id.cmp(&b.id));
    let mut allocation = Vec::new();
    for stay in stays {
        let prices = stay
            .data
            .get("prices")
            .and_then(Value::as_array)
            .ok_or_else(record_invalid)?;
        let mut stay_total: i64 = 0;
        for price in prices {
            stay_total = stay_total
                .checked_add(
                    price
                        .get("total")
                        .and_then(Value::as_i64)
                        .ok_or_else(record_invalid)?,
                )
                .ok_or_else(record_invalid)?;
        }
        let collection = stay
            .data
            .get("bookingPolicy")
            .and_then(|policy| policy.get("collection"));
        let amount = stay_due_now(stay_total, collection)?;
        if amount > 0 {
            let guest_account_id = stay
                .data
                .get("guestAccountId")
                .and_then(Value::as_str)
                .ok_or_else(record_invalid)?
                .to_owned();
            allocation.push(serde_json::json!({
                "stayId": stay.id,
                "guestAccountId": guest_account_id,
                "amount": amount,
            }));
        }
    }
    let settings = repository.read_pos_settings(&property.company_id).await?;
    let clearing = settings
        .as_ref()
        .and_then(|s| s.get("stripe"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            config_value
                .get("accounts")
                .and_then(|a| a.get("edc"))
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        });
    let mut methods = Vec::new();
    if connection.card_enabled {
        methods.push("card".to_owned());
    }
    if connection.promptpay_enabled {
        methods.push("promptpay".to_owned());
    }
    repository
        .insert_payment(&PmsPublicBookingPaymentInsert {
            attempt_id: attempt_id.clone(),
            property_id: property.id.clone(),
            reservation_id: reservation_id.clone(),
            company_id: property.company_id.clone(),
            holding_slug: slug.to_owned(),
            account_id: connection.account_id.clone(),
            livemode: connection.livemode,
            amount_minor: due_now,
            expires_at,
            created_at: now,
            updated_at: now,
            allocation_json: serde_json::to_string(&allocation).map_err(|_| record_invalid())?,
            methods_json: serde_json::to_string(&methods).map_err(|_| record_invalid())?,
            clearing_account: clearing,
        })
        .await?;
    repository
        .capture_money_quotes(
            &property.company_id,
            &[PmsMoneyQuote {
                source_type: "pms_booking_payment".to_owned(),
                source_id: attempt_id.clone(),
                amount_kind: "requested".to_owned(),
                transaction_date: property.business_date.clone(),
                currency: "THB".to_owned(),
                currency_scale: Some(cutover.currency_scale),
                amount_units: due_now,
            }],
        )
        .await?;
    let token_id = public_booking_id(key, "payment-token");
    let management_token =
        booking_link_token(&config.secret, PmsBookingLinkKind::Access, &token_id);
    repository
        .insert_token(&PmsBookingTokenRow {
            id: token_id,
            property_id: property.id.clone(),
            reservation_id: reservation_id.clone(),
            token_hash: booking_token_hash(&management_token),
            expires_at: now.saturating_add(TOKEN_TTL_MS),
            created_at: now,
        })
        .await?;
    let response_json = serde_json::json!({
        "attemptId": attempt_id,
        "managementToken": management_token,
    })
    .to_string();
    repository
        .insert_receipt(
            key,
            &property.id,
            &digest,
            &reservation_id,
            &response_json,
            now,
        )
        .await?;
    booking_checkout(BookingCheckout {
        repository,
        stripe,
        reader,
        cipher,
        guard,
        config,
        attempt_id: &attempt_id,
        management_token: Some(management_token),
        now,
    })
    .await
}

// ---------------------------------------------------------------------------
// Public quote issuance (retained `publicQuote`, `pms-booking.ts:451-465`).
//
// Mirrors the `create_public_reservation` sibling above: locked snapshot,
// `public_selections` gate, cutover facts, then a throwaway planner trial.
// The planner's `bookingQuote` pre-pass is the pricing engine; the quoted
// lines are read back from the trial stays it stamped (nightly prices and
// the earliest-policy mutation included), so a token issued here verifies
// in `create_public_reservation` by the retained string comparison. No
// record is persisted: the caller owns the (read-only in TS) unit.
// ---------------------------------------------------------------------------

/// Issue one signed public quote (`{quote, token}`, 15-minute TTL).
pub async fn public_quote<R>(
    repository: &mut R,
    config: &PmsBookingMailConfig,
    property_id: &str,
    raw: &Value,
    now: i64,
) -> Result<PublicQuoteResponse, R::Error>
where
    R: PmsPublicBookingRepository,
{
    let rooms = raw.as_array().ok_or_else(public_invalid)?;
    if rooms.is_empty() || rooms.len() > 10 {
        return Err(public_invalid().into());
    }
    let snapshot = repository.load_locked_snapshot(property_id).await?;
    if snapshot.property.id != property_id {
        return Err(not_found().into());
    }
    let property = snapshot.property.clone();
    let initial_records = snapshot.records.clone();
    let config_value: Value =
        serde_json::from_str(&property.config_json).map_err(|_| record_invalid())?;
    let synthetic_quoted = serde_json::json!({ "lines": raw });
    let lines = public_selections(
        &property,
        &config_value,
        &initial_records,
        &synthetic_quoted,
        now,
    )?;

    let cutover = project_cutover_facts(&property, &property.company_id)
        .map_err(R::Error::from)?
        .ok_or_else(|| R::Error::from(not_found()))?;
    let quote = trial_quote(
        &property,
        &cutover,
        &initial_records,
        &lines,
        now,
        "public-quote",
    )
    .map_err(R::Error::from)?;
    let payload = serde_json::to_string(&serde_json::json!({
        "quote": quote.clone(),
        "expires": now.saturating_add(PUBLIC_BOOKING_QUOTE_TTL_MS),
    }))
    .map_err(|_| record_invalid())?;
    let encoded = b64url_encode(payload.as_bytes());
    let token = format!("{encoded}.{}", sign_booking_value(&config.secret, &encoded));
    Ok(PublicQuoteResponse { quote, token })
}

/// Render one throwaway planner trial as a retained `bookingQuote` value
/// (see the `public_quote` notes above). Offer probing discards each
/// line's `Err`, mirroring the retained per-rate `PmsError` catch.
fn trial_quote(
    property: &PmsPropertyRow,
    cutover: &CutoverFacts,
    initial_records: &[PmsRecord],
    lines: &[ReservationLineInput],
    now: i64,
    uuid_key: &str,
) -> Result<Value, BusinessError> {
    let currency_fallback = cutover.currency.clone().unwrap_or_default();
    let booking_policy = cutover.booking.as_ref().map(|facts| facts.simulate_facts());
    let uuids = planner_uuids(uuid_key, lines.iter().map(|line| line.quantity).sum());
    let uuid_refs: Vec<&str> = uuids.iter().map(String::as_str).collect();
    let deadline_port = JiffLocalDeadline;
    let trial_input = ReservationCreateInput {
        guest_id: None,
        guest: Some(ReservationGuestInput {
            name: "Guest".to_owned(),
            email: "guest@example.com".to_owned(),
            phone: "+66".to_owned(),
        }),
        source: "website".to_owned(),
        campaign_code: String::new(),
        external_ref: String::new(),
        group_name: String::new(),
        notes: String::new(),
        block_id: String::new(),
        payment_pending: false,
        quote: None,
        rooms: lines.to_vec(),
    };
    let context = ReservationContext {
        business_date: &property.business_date,
        property_id: &property.id,
        currency: &currency_fallback,
        user_id: "guest:website",
        now,
        pricing: cutover.pricing,
        booking_policy,
        deadline_port: &deadline_port,
    };
    let mut trial = initial_records.to_vec();
    let reservation_id = plan_reservation_create(&mut trial, &trial_input, &uuid_refs, &context)
        .map_err(|error| simulate_business(&error))?;

    let stays: Vec<&PmsRecord> = trial
        .iter()
        .filter(|record| {
            record.kind == "stay"
                && record.data.get("reservationId").and_then(Value::as_str)
                    == Some(reservation_id.as_str())
        })
        .collect();
    let mut cursor = 0_usize;
    let mut rendered_lines = Vec::with_capacity(lines.len());
    let mut grand_total: i64 = 0;
    let mut grand_due_now: i64 = 0;
    for line in lines {
        let stay = stays.get(cursor).ok_or_else(record_invalid)?;
        cursor += line.quantity as usize;
        let prices = stay
            .data
            .get("prices")
            .and_then(Value::as_array)
            .ok_or_else(record_invalid)?;
        let mut single_total: i64 = 0;
        for price in prices {
            single_total = single_total
                .checked_add(
                    price
                        .get("total")
                        .and_then(Value::as_i64)
                        .ok_or_else(record_invalid)?,
                )
                .ok_or_else(record_invalid)?;
        }
        let rate = trial
            .iter()
            .find(|record| record.kind == "rate" && record.id == line.rate_id)
            .ok_or_else(record_invalid)?;
        let room_name = trial
            .iter()
            .find(|record| record.kind == "room_type" && record.id == line.type_id)
            .and_then(|record| record.data.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(record_invalid)?
            .to_owned();
        let collection = rate
            .data
            .get("collection")
            .filter(|value| value.is_object())
            .cloned()
            .unwrap_or_else(|| {
                serde_json::json!({
                    "method": "pay_at_hotel",
                    "depositPercent": 30,
                    "changesAllowed": true,
                })
            });
        let total = single_total
            .checked_mul(line.quantity)
            .ok_or_else(record_invalid)?;
        let due_now = stay_due_now(single_total, Some(&collection))?
            .checked_mul(line.quantity)
            .ok_or_else(record_invalid)?;
        grand_total = grand_total.checked_add(total).ok_or_else(record_invalid)?;
        grand_due_now = grand_due_now
            .checked_add(due_now)
            .ok_or_else(record_invalid)?;
        let mut object = serde_json::Map::new();
        object.insert("typeId".into(), Value::String(line.type_id.clone()));
        object.insert("rateId".into(), Value::String(line.rate_id.clone()));
        object.insert("arrival".into(), Value::String(line.arrival.clone()));
        object.insert("departure".into(), Value::String(line.departure.clone()));
        object.insert("adults".into(), Value::from(line.adults));
        object.insert(
            "childAges".into(),
            Value::Array(
                line.child_ages
                    .iter()
                    .map(|age| Value::from(*age))
                    .collect(),
            ),
        );
        object.insert("quantity".into(), Value::from(line.quantity));
        object.insert("roomName".into(), Value::String(room_name));
        object.insert(
            "rateName".into(),
            Value::String(
                rate.data
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            ),
        );
        object.insert(
            "inclusions".into(),
            Value::String(
                rate.data
                    .get("package")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            ),
        );
        if let Some(policy) = stay.data.get("bookingPolicy").filter(|v| !v.is_null()) {
            object.insert("policy".into(), policy.clone());
        }
        object.insert("nights".into(), Value::Array(prices.clone()));
        object.insert("total".into(), Value::from(total));
        object.insert("dueNow".into(), Value::from(due_now));
        object.insert("dueAtHotel".into(), Value::from(total - due_now));
        object.insert("collection".into(), collection);
        rendered_lines.push(Value::Object(object));
    }
    // Quote-level policy: the retained earliest-deadline line policy
    // (stable on ties), already carrying the planner's mutation.
    let earliest_policy = rendered_lines
        .iter()
        .filter_map(|line| line.get("policy"))
        .min_by_key(|policy| {
            policy
                .get("deadline")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX)
        })
        .cloned();
    let mut quote_object = serde_json::Map::new();
    quote_object.insert("propertyId".into(), Value::String(property.id.clone()));
    quote_object.insert("currency".into(), Value::String(currency_fallback));
    quote_object.insert("lines".into(), Value::Array(rendered_lines));
    quote_object.insert("total".into(), Value::from(grand_total));
    quote_object.insert("dueNow".into(), Value::from(grand_due_now));
    quote_object.insert(
        "dueAtHotel".into(),
        Value::from(grand_total - grand_due_now),
    );
    if let Some(policy) = earliest_policy {
        quote_object.insert("policy".into(), policy);
    }
    Ok(Value::Object(quote_object))
}

// ---------------------------------------------------------------------------
// Public offers (retained `bookingCatalog` + `publicOffers`,
// `pms-booking.ts:405-434`, over `bookingOffers` in
// `pms-booking-domain.ts:273-301`).
//
// The catalog read lists every published hotel (optionally narrowed to
// one property); each hotel's offers are one throwaway planner trial per
// public rate the property publishes, failures skipped per rate and the
// survivors sorted by total — the retained per-rate catch. Nothing is
// persisted: snapshots load through the same locked read `public_quote`
// reuses (the retained read-only transaction stays with composition).
// ---------------------------------------------------------------------------

/// Days-from-civil ordinal for one `valid_date` value (Hinnant's
/// algorithm), used only for the retained 1..=365-night search bound.
fn date_ordinal(value: &str) -> Option<i64> {
    let mut parts = value.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// The retained `searchSchema` (`pms-booking-domain.ts:90-99`) after Zod
/// defaults (`childAges` `[]`, `quantity` 1).
struct BookingSearchInput {
    arrival: String,
    departure: String,
    adults: i64,
    child_ages: Vec<i64>,
    quantity: i64,
}

fn parse_booking_search(raw: &Value) -> Result<BookingSearchInput, BusinessError> {
    let field = |key: &str| -> Result<String, BusinessError> {
        raw.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(public_invalid)
    };
    let arrival = field("arrival")?;
    let departure = field("departure")?;
    if !valid_date(&arrival) || !valid_date(&departure) {
        return Err(public_invalid());
    }
    let nights = date_ordinal(&departure)
        .zip(date_ordinal(&arrival))
        .map(|(end, start)| end - start)
        .ok_or_else(public_invalid)?;
    if !(1..=365).contains(&nights) {
        return Err(public_invalid());
    }
    let adults = raw
        .get("adults")
        .and_then(Value::as_i64)
        .ok_or_else(public_invalid)?;
    if !(1..=50).contains(&adults) {
        return Err(public_invalid());
    }
    let child_ages: Vec<i64> = match raw.get("childAges") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(values)) if values.len() <= 20 => values
            .iter()
            .map(|value| value.as_i64().ok_or_else(public_invalid))
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(public_invalid()),
    };
    if child_ages.iter().any(|age| !(0..=17).contains(age)) {
        return Err(public_invalid());
    }
    let quantity = match raw.get("quantity") {
        None | Some(Value::Null) => 1,
        Some(value) => value.as_i64().ok_or_else(public_invalid)?,
    };
    if !(1..=20).contains(&quantity) {
        return Err(public_invalid());
    }
    Ok(BookingSearchInput {
        arrival,
        departure,
        adults,
        child_ages,
        quantity,
    })
}

/// Render one catalog row exactly as the retained `bookingCatalog`
/// (`pms-booking.ts:408-424`): absent keys stay absent (the retained
/// `undefined` reads), images keep only approved publications.
fn booking_catalog_hotel(
    row: &PmsBookingCatalogRow,
    approved: &std::collections::HashSet<&str>,
) -> Result<Value, BusinessError> {
    let config: Value = serde_json::from_str(&row.config_json).map_err(|_| record_invalid())?;
    let booking = config.get("booking").ok_or_else(record_invalid)?;
    let mut hotel = serde_json::Map::new();
    hotel.insert("id".into(), Value::String(row.id.clone()));
    hotel.insert("name".into(), Value::String(row.name.clone()));
    let copy = |hotel: &mut serde_json::Map<String, Value>, key: &str, from: &Value| {
        if let Some(value) = from.get(key) {
            hotel.insert(key.to_owned(), value.clone());
        }
    };
    for key in ["description", "address", "contactEmail", "contactPhone"] {
        copy(&mut hotel, key, booking);
    }
    for key in ["currency", "checkIn", "checkOut", "timezone"] {
        copy(&mut hotel, key, &config);
    }
    let images = |value: Option<&Value>| -> Value {
        Value::Array(
            value
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter(|image| {
                            image
                                .get("publicationId")
                                .and_then(Value::as_str)
                                .is_some_and(|id| approved.contains(id))
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default(),
        )
    };
    hotel.insert("images".into(), images(booking.get("images")));
    let rooms = booking
        .get("roomContent")
        .and_then(Value::as_array)
        .ok_or_else(record_invalid)?;
    let mut room_content = Vec::with_capacity(rooms.len());
    for room in rooms {
        let mut rendered = room.as_object().cloned().ok_or_else(record_invalid)?;
        rendered.insert("images".into(), images(room.get("images")));
        room_content.push(Value::Object(rendered));
    }
    hotel.insert("roomContent".into(), Value::Array(room_content));
    Ok(Value::Object(hotel))
}

/// List public offers for every published hotel, or only `property_id`
/// when given (`publicOffers`, `pms-booking.ts:426-434`).
pub async fn public_offers<R>(
    repository: &mut R,
    input: &Value,
    property_id: Option<&str>,
    now: i64,
) -> Result<Vec<PmsPublicOffersHotel>, R::Error>
where
    R: PmsPublicBookingRepository,
{
    let search = parse_booking_search(input).map_err(R::Error::from)?;
    let catalog = repository.load_public_catalog().await?;
    let approved: std::collections::HashSet<&str> = catalog
        .approved_publications
        .iter()
        .map(String::as_str)
        .collect();
    let mut out = Vec::new();
    for row in &catalog.hotels {
        if property_id.is_some_and(|id| id != row.id) {
            continue;
        }
        let hotel = booking_catalog_hotel(row, &approved).map_err(R::Error::from)?;
        let snapshot = repository.load_locked_snapshot(&row.id).await?;
        if snapshot.property.id != row.id {
            return Err(not_found().into());
        }
        let property = snapshot.property.clone();
        let config_value: Value = serde_json::from_str(&property.config_json)
            .map_err(|_| R::Error::from(record_invalid()))?;
        let rate_ids: Vec<String> = config_value
            .get("booking")
            .and_then(|booking| booking.get("rateIds"))
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        // A hotel that is not open quotes nothing: the retained
        // `bookingQuote` open-state refusal is caught per rate there.
        let mut offers = Vec::new();
        if property.state == "open" {
            let cutover = project_cutover_facts(&property, &property.company_id)
                .map_err(R::Error::from)?
                .ok_or_else(|| R::Error::from(not_found()))?;
            for rate in snapshot
                .records
                .iter()
                .filter(|record| record.kind == "rate")
            {
                if rate.data.get("market").and_then(Value::as_str) != Some("public")
                    || !rate_ids.contains(&rate.id)
                {
                    continue;
                }
                let Some(type_id) = rate.data.get("typeId").and_then(Value::as_str) else {
                    continue;
                };
                let line = ReservationLineInput {
                    type_id: type_id.to_owned(),
                    rate_id: rate.id.clone(),
                    arrival: search.arrival.clone(),
                    departure: search.departure.clone(),
                    adults: search.adults,
                    child_ages: search.child_ages.clone(),
                    quantity: search.quantity,
                };
                let key = format!("public-offer:{}:{}", property.id, rate.id);
                if let Ok(quote) =
                    trial_quote(&property, &cutover, &snapshot.records, &[line], now, &key)
                {
                    offers.push(quote);
                }
            }
        }
        offers.sort_by_key(|quote| {
            quote
                .get("total")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX)
        });
        out.push(PmsPublicOffersHotel { hotel, offers });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Stripe settlement (retained `reconcileBookingPayment` +
// `bookingPaymentStatus`, `pms-booking.ts:656-772`).
//
// The caller owns the unit and wraps it with the retained settle-existing
// purchase authority (`db.requirePurchase`/`db.transaction(..., purchase)`
// stay with composition, exactly as the new-work wrapper does for
// `create_public_reservation`); the Stripe reads come from the reader port
// above. The locked snapshot is the same `load_locked_snapshot` the create
// producer uses. `purpose == 'change'` attempts settle through
// `settle_booking_change` below (retained `settleBookingChange`,
// `pms-booking-changes.ts:589-651`); its change-row, online-refund-source
// and refund-request ports fail closed by default until the adapter binds
// them, and the Finance entry legs of the retained `persistPmsEffects`
// (postings/documents) stay with composition's money capture binding —
// this producer persists the entry records and captures the money quotes,
// as the create producer does. The clearing-account (`edc`) swap in TS
// only retargets those postings, so it moves with them.
// ---------------------------------------------------------------------------

fn settlement_conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn settle_money(data: &Value, key: &str) -> Result<i64, BusinessError> {
    data.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(record_invalid)
}

fn settle_money_or_zero(data: &Value, key: &str) -> i64 {
    data.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn settle_touch(record: &mut PmsRecord, now: i64) {
    record.version += 1;
    record.updated_at = now;
}

fn settle_record_ref<'a>(
    records: &'a [PmsRecord],
    kind: &str,
    id: &str,
) -> Result<&'a PmsRecord, BusinessError> {
    records
        .iter()
        .find(|record| record.kind == kind && record.id == id)
        .ok_or_else(not_found)
}

fn settle_record_mut<'a>(
    records: &'a mut [PmsRecord],
    kind: &str,
    id: &str,
) -> Result<&'a mut PmsRecord, BusinessError> {
    records
        .iter_mut()
        .find(|record| record.kind == kind && record.id == id)
        .ok_or_else(not_found)
}

/// One entry record exactly as the retained engine `entry(...)` stamps it
/// (`pms-engine.ts:163-182`), with the `system:stripe` actor.
#[allow(clippy::too_many_arguments)]
fn settlement_entry(
    id: &str,
    guest_account_id: &str,
    business_date: &str,
    kind: &str,
    description: &str,
    total: i64,
    tax: i64,
    method: &str,
    reference: &str,
    now: i64,
) -> PmsRecord {
    PmsRecord {
        id: id.to_owned(),
        kind: "entry".to_owned(),
        version: 1,
        updated_at: now,
        data: serde_json::json!({
            "guestAccountId": guest_account_id,
            "stayId": "",
            "date": business_date,
            "kind": kind,
            "description": description,
            "net": 0,
            "service": 0,
            "tax": tax,
            "total": total,
            "method": method,
            "reference": reference,
            "sourceKey": "",
            "originalId": "",
            "shiftId": "",
            "actorId": "system:stripe",
            "at": now,
        }),
    }
}

fn settle_funding_parts(entry: &PmsRecord) -> Vec<(String, i64)> {
    entry
        .data
        .get("funding")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    Some((
                        part.get("entryId")?.as_str()?.to_owned(),
                        part.get("amount")?.as_i64()?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn settle_subtract(budgets: &mut [(String, i64)], entry_id: &str, amount: i64) {
    if let Some(budget) = budgets.iter_mut().find(|(id, _)| id == entry_id) {
        budget.1 -= amount;
    }
}

/// Retained `availableReceiptSources(..., 'advance')`
/// (`pms-receipt-funding.ts:17-54`) over the snapshot: payment-entry budgets
/// minus refund-liability/refund funding, minus allocation funding (or the
/// legacy FIFO consumption), minus the account's advance refund holds. The
/// correction-release pass reads snapshot-local allocation credits hydrated
/// by a snapshot step this producer does not own yet (see the create
/// producer's `hydrate_receipt_allocation_credits` note), so it is not
/// invented here.
fn available_advance_sources(records: &[PmsRecord], guest_account_id: &str) -> Vec<(String, i64)> {
    let mut entries: Vec<&PmsRecord> = records
        .iter()
        .filter(|record| {
            record.kind == "entry"
                && record.data.get("guestAccountId").and_then(Value::as_str)
                    == Some(guest_account_id)
        })
        .collect();
    entries.sort_by(|left, right| {
        settle_money_or_zero(&left.data, "at")
            .cmp(&settle_money_or_zero(&right.data, "at"))
            .then_with(|| left.id.cmp(&right.id))
    });
    let mut budgets: Vec<(String, i64)> = entries
        .iter()
        .filter(|entry| {
            entry.data.get("kind").and_then(Value::as_str) == Some("payment")
                && entry.data.get("reference").and_then(Value::as_str)
                    != Some("deposit-application")
        })
        .map(|entry| (entry.id.clone(), settle_money_or_zero(&entry.data, "total")))
        .collect();
    for entry in &entries {
        let description = entry
            .data
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let kind = entry.data.get("kind").and_then(Value::as_str).unwrap_or("");
        let reference = entry
            .data
            .get("reference")
            .and_then(Value::as_str)
            .unwrap_or("");
        if reference == "deposit-application" {
            continue;
        }
        if description == "payment.refund_liability"
            || (kind == "refund" && description != "payment.refund_settle")
        {
            let pocket = entry
                .data
                .get("refundPocket")
                .and_then(Value::as_str)
                .or_else(|| {
                    let original = entry.data.get("originalId").and_then(Value::as_str)?;
                    records
                        .iter()
                        .find(|record| record.kind == "refund" && record.id == original)
                        .and_then(|refund| refund.data.get("pocket").and_then(Value::as_str))
                })
                .unwrap_or("advance");
            if pocket == "advance" {
                for (entry_id, amount) in settle_funding_parts(entry) {
                    settle_subtract(&mut budgets, &entry_id, amount);
                }
            }
        } else if kind == "allocation" && description == "Allocate advance payment" {
            let parts = settle_funding_parts(entry);
            if !parts.is_empty() {
                for (entry_id, amount) in parts {
                    settle_subtract(&mut budgets, &entry_id, amount);
                }
            } else {
                let mut remaining = settle_money_or_zero(&entry.data, "total");
                for budget in budgets.iter_mut() {
                    let taken = remaining.min(budget.1.max(0));
                    budget.1 -= taken;
                    remaining -= taken;
                    if remaining == 0 {
                        break;
                    }
                }
            }
        }
    }
    if let Ok(account) = settle_record_ref(records, "guest_account", guest_account_id)
        && let Some(holds) = account.data.get("refundHolds").and_then(Value::as_array) {
            for part in holds {
                if part.get("pocket").and_then(Value::as_str) == Some("advance")
                    && let (Some(entry_id), Some(amount)) = (
                        part.get("entryId").and_then(Value::as_str),
                        part.get("amount").and_then(Value::as_i64),
                    ) {
                        settle_subtract(&mut budgets, entry_id, amount);
                    }
            }
        }
    budgets
        .into_iter()
        .filter(|(_, amount)| *amount > 0)
        .collect()
}

/// Retained engine `allocate(f)` (`pms-engine.ts:228-250`): apply the
/// account's advance to its due, funded by the traced receipt sources.
fn allocate_advance(
    records: &mut Vec<PmsRecord>,
    guest_account_id: &str,
    business_date: &str,
    allocation_entry_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let (due, advance, advance_tax, refund_reserved) = {
        let account = settle_record_ref(records, "guest_account", guest_account_id)?;
        (
            settle_money(&account.data, "due")?,
            settle_money(&account.data, "advance")?,
            settle_money_or_zero(&account.data, "advanceTax"),
            settle_money_or_zero(&account.data, "refundReserved"),
        )
    };
    let amount = due.min((advance - refund_reserved).max(0));
    if amount == 0 {
        return Ok(());
    }
    let tax = if amount == advance {
        advance_tax
    } else {
        crate::domain::refund::proportion(advance_tax, amount, advance)
            .ok_or_else(record_invalid)?
    };
    let mut funding: Vec<(String, i64)> = Vec::new();
    let mut remaining = amount;
    for (entry_id, budget) in available_advance_sources(records, guest_account_id) {
        if remaining == 0 {
            break;
        }
        let taken = remaining.min(budget);
        if taken > 0 {
            funding.push((entry_id, taken));
            remaining -= taken;
        }
    }
    if remaining != 0 {
        return Err(settlement_conflict(
            "PMS_RECEIPT_TRACE_REQUIRED",
            "Original payment receipts do not cover the full amount",
        ));
    }
    let mut entry = settlement_entry(
        allocation_entry_id,
        guest_account_id,
        business_date,
        "allocation",
        "Allocate advance payment",
        amount,
        tax,
        "",
        "",
        now,
    );
    entry.data["funding"] = Value::Array(
        funding
            .iter()
            .map(|(entry_id, amount)| serde_json::json!({"entryId": entry_id, "amount": amount}))
            .collect(),
    );
    records.push(entry);
    let account = settle_record_mut(records, "guest_account", guest_account_id)?;
    account.data["advance"] = serde_json::json!(advance - amount);
    account.data["advanceTax"] = serde_json::json!(advance_tax - tax);
    account.data["due"] = serde_json::json!(due - amount);
    settle_touch(account, now);
    Ok(())
}

/// Retained engine `payment.stripe` for one allocation leg
/// (`pms-engine.ts:1570-1592`): open-account and no-pending-refund guards,
/// receipt entry, advance (plus prepaid tax on the excess over due), then
/// the advance allocation. The caller stamps `sourceKey` /
/// `providerPaymentOffset` on the created entry, as retained.
#[allow(clippy::too_many_arguments)]
fn apply_stripe_receipt(
    records: &mut Vec<PmsRecord>,
    config: &Value,
    business_date: &str,
    guest_account_id: &str,
    amount: i64,
    reference: &str,
    receipt_entry_id: &str,
    allocation_entry_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let (state, refund_reserved, deposit_reserved, due) = {
        let account = settle_record_ref(records, "guest_account", guest_account_id)?;
        (
            account
                .data
                .get("state")
                .and_then(Value::as_str)
                .map(str::to_owned),
            settle_money_or_zero(&account.data, "refundReserved"),
            settle_money_or_zero(&account.data, "depositRefundReserved"),
            settle_money(&account.data, "due")?,
        )
    };
    if !matches!(state.as_deref(), Some("open" | "credit")) {
        return Err(settlement_conflict(
            "PMS_GUEST_ACCOUNT_CLOSED",
            "The bill is closed",
        ));
    }
    let pending_refund = records.iter().any(|record| {
        record.kind == "refund"
            && record.data.get("guestAccountId").and_then(Value::as_str) == Some(guest_account_id)
            && matches!(
                record.data.get("state").and_then(Value::as_str),
                Some("requested" | "approved")
            )
    });
    if refund_reserved != 0 || deposit_reserved != 0 || pending_refund {
        return Err(settlement_conflict(
            "PMS_REFUND_PENDING",
            "Complete pending refunds first",
        ));
    }
    let prepaid_tax = if config.get("advanceTax").and_then(Value::as_bool) == Some(true) {
        let tax_bps = config.get("taxBps").and_then(Value::as_i64).unwrap_or(0);
        let excess = (amount - due).max(0);
        crate::domain::refund::proportion(excess, tax_bps, 10000 + tax_bps)
            .ok_or_else(record_invalid)?
    } else {
        0
    };
    records.push(settlement_entry(
        receipt_entry_id,
        guest_account_id,
        business_date,
        "payment",
        "PromptPay room payment",
        amount,
        0,
        "stripe",
        reference,
        now,
    ));
    {
        let account = settle_record_mut(records, "guest_account", guest_account_id)?;
        let advance = settle_money(&account.data, "advance")?;
        account.data["advance"] = serde_json::json!(advance + amount);
        let advance_tax = settle_money_or_zero(&account.data, "advanceTax");
        account.data["advanceTax"] = serde_json::json!(advance_tax + prepaid_tax);
    }
    allocate_advance(
        records,
        guest_account_id,
        business_date,
        allocation_entry_id,
        now,
    )?;
    let account = settle_record_mut(records, "guest_account", guest_account_id)?;
    settle_touch(account, now);
    Ok(())
}

/// Retained engine `payment.unallocated` for an unassignable paid attempt
/// (`pms-engine.ts:1287-1308`): the receipt lands as an unallocated
/// allocation entry tagged `online-payment:<attempt>`.
#[allow(clippy::too_many_arguments)]
fn apply_unallocated_receipt(
    records: &mut Vec<PmsRecord>,
    config: &Value,
    business_date: &str,
    guest_account_id: &str,
    amount: i64,
    reference: &str,
    entry_id: &str,
    payment_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let approved = config
        .get("onlineAccounting")
        .and_then(|value| value.get("approvedBy"))
        .and_then(Value::as_str)
        .is_some_and(|value| !value.is_empty());
    if !approved {
        return Err(settlement_conflict(
            "PMS_ONLINE_ACCOUNTING_REQUIRED",
            "Finance must approve online liability mappings",
        ));
    }
    let _ = settle_record_ref(records, "guest_account", guest_account_id)?;
    let mut entry = settlement_entry(
        entry_id,
        guest_account_id,
        business_date,
        "allocation",
        "payment.unallocated",
        amount,
        0,
        "stripe",
        reference,
        now,
    );
    entry.data["sourceKey"] = serde_json::json!(format!("online-payment:{payment_id}"));
    entry.data["refundPocket"] = serde_json::json!("advance");
    entry.data["funding"] = serde_json::json!([]);
    records.push(entry);
    let account = settle_record_mut(records, "guest_account", guest_account_id)?;
    settle_touch(account, now);
    Ok(())
}

/// Retained engine `reservation.cancel` zero-fee leg for the
/// `payment_pending` settlement case (`pms-engine.ts:976-1018`): stays and
/// reservation cancel, reason appended to notes. The confirmed-reservation
/// staff path stays with the reservation command producer.
fn apply_reservation_cancel(
    records: &mut [PmsRecord],
    reservation_id: &str,
    reason: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let state = {
        let reservation = settle_record_ref(records, "reservation", reservation_id)?;
        reservation
            .data
            .get("state")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    if !matches!(state.as_deref(), Some("confirmed" | "payment_pending")) {
        return Err(settlement_conflict(
            "PMS_RESERVATION_CLOSED",
            "Booking is not confirmed",
        ));
    }
    let mut stay_indexes = Vec::new();
    for (index, record) in records.iter().enumerate() {
        if record.kind == "stay"
            && record.data.get("reservationId").and_then(Value::as_str) == Some(reservation_id)
        {
            if record.data.get("state").and_then(Value::as_str) != Some("reserved") {
                return Err(settlement_conflict(
                    "PMS_ALREADY_CHECKED_IN",
                    "Handle the checked-in stay first",
                ));
            }
            stay_indexes.push(index);
        }
    }
    for index in stay_indexes {
        records[index].data["state"] = serde_json::json!("cancelled");
        settle_touch(&mut records[index], now);
    }
    let reservation = settle_record_mut(records, "reservation", reservation_id)?;
    let notes = reservation
        .data
        .get("notes")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    reservation.data["notes"] = serde_json::json!(format!("{notes}\n{reason}"));
    reservation.data["state"] = serde_json::json!("cancelled");
    settle_touch(reservation, now);
    Ok(())
}

fn settle_data_str<'a>(data: &'a Value, field: &str) -> &'a str {
    data.get(field).and_then(Value::as_str).unwrap_or("")
}

fn settle_stay_type_on_date<'a>(data: &'a Value, date: &str) -> &'a str {
    if let Some(periods) = data.get("roomTypePeriods").and_then(Value::as_array) {
        for period in periods {
            if settle_data_str(period, "from") <= date && date < settle_data_str(period, "to") {
                return settle_data_str(period, "typeId");
            }
        }
    }
    settle_data_str(data, "typeId")
}

fn settle_expiry(data: &Value, field: &str) -> Option<i64> {
    match data.get(field).and_then(Value::as_i64) {
        Some(value) if value != 0 => Some(value),
        _ => None,
    }
}

/// Retained `groupPickupCount(s, blockId, date)` (`pms-inventory-domain.ts`),
/// ported beside its only caller here; the import-simulate planner keeps
/// its own copy for simulation.
fn settle_group_pickup_count(
    records: &[PmsRecord],
    block_id: &str,
    date: &str,
    as_of: i64,
    exclude_stay: &str,
) -> i64 {
    let Some(block) = records
        .iter()
        .find(|record| record.kind == "block" && record.id == block_id)
    else {
        return 0;
    };
    let picked: Vec<&str> = block
        .data
        .get("pickedStayIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let live: Vec<&PmsRecord> = records
        .iter()
        .filter(|record| {
            record.kind == "stay"
                && record.id.as_str() != exclude_stay
                && picked.contains(&record.id.as_str())
                && matches!(
                    record.data.get("state").and_then(Value::as_str),
                    Some("reserved" | "in_house")
                )
        })
        .collect();
    let mut used: Vec<&str> = live
        .iter()
        .filter(|stay| {
            settle_data_str(&stay.data, "arrival") <= date
                && date < settle_data_str(&stay.data, "departure")
                && settle_stay_type_on_date(&stay.data, date)
                    == settle_data_str(&block.data, "typeId")
        })
        .map(|stay| stay.id.as_str())
        .collect();
    for hold in records.iter().filter(|record| record.kind == "block") {
        let applies = settle_data_str(&hold.data, "state") == "active"
            && !settle_data_str(&hold.data, "bookingChangeId").is_empty()
            && settle_data_str(&hold.data, "from") <= date
            && date < settle_data_str(&hold.data, "to")
            && settle_expiry(&hold.data, "expiresAt").is_none_or(|expiry| expiry > as_of);
        if !applies {
            continue;
        }
        if let Some(claims) = hold.data.get("groupPickupClaims").and_then(Value::as_array) {
            for claim in claims {
                let stay_id = settle_data_str(claim, "stayId");
                if settle_data_str(claim, "blockId") == block_id
                    && live.iter().any(|stay| stay.id == stay_id)
                    && !used.contains(&stay_id)
                {
                    used.push(stay_id);
                }
            }
        }
    }
    used.len() as i64
}

/// Retained `availability(s, typeId, date).available` with no exclusions
/// (`pms-inventory-domain.ts`), ported beside its only caller here.
fn settle_available_on(
    records: &[PmsRecord],
    type_id: &str,
    date: &str,
    business_date: &str,
    as_of: i64,
) -> i64 {
    settle_available_on_excluding(records, type_id, date, business_date, as_of, "")
}

/// The same retained availability with one stay excluded from occupancy
/// and group-pickup counts (the engine `checkCapacity` exclusion).
fn settle_available_on_excluding(
    records: &[PmsRecord],
    type_id: &str,
    date: &str,
    business_date: &str,
    as_of: i64,
    exclude_stay: &str,
) -> i64 {
    let unavailable: Vec<&str> = records
        .iter()
        .filter(|record| {
            record.kind == "block"
                && settle_data_str(&record.data, "kind") == "maintenance"
                && settle_data_str(&record.data, "state") == "active"
                && settle_data_str(&record.data, "from") <= date
        })
        .map(|block| settle_data_str(&block.data, "roomId"))
        .collect();
    let capacity = records
        .iter()
        .filter(|record| {
            record.kind == "room"
                && settle_data_str(&record.data, "typeId") == type_id
                && record.data.get("active").and_then(Value::as_bool) == Some(true)
                && !unavailable.contains(&record.id.as_str())
        })
        .count() as i64;
    let occupied = records
        .iter()
        .filter(|record| {
            record.kind == "stay"
                && record.id.as_str() != exclude_stay
                && settle_stay_type_on_date(&record.data, date) == type_id
                && matches!(
                    record.data.get("state").and_then(Value::as_str),
                    Some("reserved" | "in_house")
                )
                && settle_data_str(&record.data, "arrival") <= date
                && date < settle_data_str(&record.data, "departure")
        })
        .count() as i64;
    let held: i64 = records
        .iter()
        .filter(|record| record.kind == "block")
        .filter(|block| {
            settle_data_str(&block.data, "state") == "active"
                && block.data.get("quotaOnly").and_then(Value::as_bool) != Some(true)
                && settle_expiry(&block.data, "expiresAt").is_none_or(|expiry| expiry > as_of)
                && settle_data_str(&block.data, "typeId") == type_id
                && settle_data_str(&block.data, "from") <= date
                && date < settle_data_str(&block.data, "to")
                && settle_data_str(&block.data, "releaseDate") > business_date
                && settle_data_str(&block.data, "kind") == "group"
        })
        .map(|block| {
            (settle_money_or_zero(&block.data, "quantity")
                - settle_group_pickup_count(records, &block.id, date, as_of, exclude_stay))
            .max(0)
        })
        .sum();
    capacity - occupied - held
}

fn reservation_stays_available(
    records: &[PmsRecord],
    reservation_id: &str,
    business_date: &str,
    now: i64,
) -> Result<bool, BusinessError> {
    for stay in records.iter().filter(|record| {
        record.kind == "stay"
            && record.data.get("reservationId").and_then(Value::as_str) == Some(reservation_id)
    }) {
        let type_id = stay
            .data
            .get("typeId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(record_invalid)?;
        let prices = stay
            .data
            .get("prices")
            .and_then(Value::as_array)
            .ok_or_else(record_invalid)?;
        for price in prices {
            let date = price
                .get("date")
                .and_then(Value::as_str)
                .ok_or_else(record_invalid)?;
            if settle_available_on(records, type_id, date, business_date, now) < 0 {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Persist the settled snapshot and capture its money quotes on the
/// caller's unit (the retained `persistPmsRecords` + quote half of
/// `persistPmsEffects`); the Finance entry legs stay with composition's
/// capture binding, as noted at the section head.
async fn persist_settlement<R>(
    repository: &mut R,
    property: &PmsPropertyRow,
    config: &Value,
    initial: &[PmsRecord],
    records: &[PmsRecord],
    now: i64,
) -> Result<(), R::Error>
where
    R: PmsPublicBookingRepository,
{
    repository
        .persist_snapshot(property, initial, records, now)
        .await?;
    let facts = MoneyCaptureFacts {
        business_date: property.business_date.clone(),
        currency: config
            .get("currency")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or("THB")
            .to_owned(),
        currency_scale: config.get("minorUnit").and_then(Value::as_i64),
    };
    let plan = plan_money_capture(initial, records, &facts, &[], &[])?;
    if !plan.quotes.is_empty() {
        repository
            .capture_money_quotes(&property.company_id, &plan.quotes)
            .await?;
    }
    Ok(())
}

fn change_settlement_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_BOOKING_CHANGE_SETTLEMENT_UNAVAILABLE",
        "Booking change settlement is not available yet.",
    )
}

fn change_missing() -> BusinessError {
    settlement_conflict("PMS_CHANGE_MISSING", "Change proposal is missing")
}

/// Retained `releaseHolds(s, changeId, now)` (`pms-booking-changes.ts:434`).
fn settle_release_holds(records: &mut [PmsRecord], change_id: &str, now: i64) {
    for record in records.iter_mut() {
        if record.kind == "block"
            && settle_data_str(&record.data, "bookingChangeId") == change_id
            && settle_data_str(&record.data, "state") == "active"
        {
            record.data["state"] = serde_json::json!("released");
            settle_touch(record, now);
        }
    }
}

/// Civil-from-days inverse of `date_ordinal` (Hinnant), for the retained
/// `dates(from, to)` nightly enumeration.
fn date_from_ordinal(ordinal: i64) -> String {
    let z = ordinal + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

fn settle_dates(from: &str, to: &str) -> Result<Vec<String>, BusinessError> {
    let start = date_ordinal(from).ok_or_else(record_invalid)?;
    let end = date_ordinal(to).ok_or_else(record_invalid)?;
    if end < start {
        return Err(record_invalid());
    }
    Ok((start..end).map(date_from_ordinal).collect())
}

/// Retained `stayGroupAllowance` (`pms-inventory-domain.ts:30-33`): credit
/// only this stay's unused allotment on nights still held by its group.
fn settle_stay_group_allowance(
    records: &[PmsRecord],
    stay_id: &str,
    type_id: &str,
    date: &str,
    business_date: &str,
    as_of: i64,
) -> Option<i64> {
    let block = records.iter().find(|record| {
        record.kind == "block"
            && settle_data_str(&record.data, "kind") == "group"
            && settle_data_str(&record.data, "state") == "active"
            && record
                .data
                .get("pickedStayIds")
                .and_then(Value::as_array)
                .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(stay_id)))
            && settle_data_str(&record.data, "typeId") == type_id
            && settle_data_str(&record.data, "from") <= date
            && date < settle_data_str(&record.data, "to")
            && settle_data_str(&record.data, "releaseDate") > business_date
            && settle_expiry(&record.data, "expiresAt").is_none_or(|expiry| expiry > as_of)
    })?;
    Some(
        (settle_money_or_zero(&block.data, "quantity")
            - settle_group_pickup_count(records, &block.id, date, as_of, stay_id))
        .max(0),
    )
}

/// Retained engine `checkCapacity(typeId, from, to, excludeStay)`
/// (`pms-engine.ts:381-397`).
fn settle_check_capacity(
    records: &[PmsRecord],
    type_id: &str,
    from: &str,
    to: &str,
    exclude_stay: &str,
    business_date: &str,
    now: i64,
) -> Result<(), BusinessError> {
    for date in settle_dates(from, to)? {
        let allowance =
            settle_stay_group_allowance(records, exclude_stay, type_id, &date, business_date, now);
        if allowance == Some(0) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PMS_BLOCK_UNAVAILABLE",
                "Group quota is full on the requested date",
            ));
        }
        let available = settle_available_on_excluding(
            records,
            type_id,
            &date,
            business_date,
            now,
            exclude_stay,
        ) + allowance.unwrap_or(0);
        if available <= 0 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PMS_SOLD_OUT",
                "Not enough rooms on the requested date",
            ));
        }
    }
    Ok(())
}

/// Retained engine `reconcileCapacity()` (`pms-engine.ts:459-481`).
fn settle_reconcile_capacity(
    records: &[PmsRecord],
    business_date: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let room_types: Vec<String> = records
        .iter()
        .filter(|record| record.kind == "room_type")
        .map(|record| record.id.clone())
        .collect();
    for type_id in room_types {
        let mut days: Vec<String> = Vec::new();
        let mut collect = |from: &str, to: &str| -> Result<(), BusinessError> {
            for date in settle_dates(from, to)? {
                if !days.contains(&date) {
                    days.push(date);
                }
            }
            Ok(())
        };
        for stay in records.iter().filter(|record| {
            record.kind == "stay"
                && matches!(
                    settle_data_str(&record.data, "state"),
                    "reserved" | "in_house"
                )
        }) {
            collect(
                settle_data_str(&stay.data, "arrival"),
                settle_data_str(&stay.data, "departure"),
            )?;
        }
        for block in records.iter().filter(|record| {
            record.kind == "block"
                && settle_data_str(&record.data, "state") == "active"
                && (settle_data_str(&record.data, "typeId") == type_id
                    || !settle_data_str(&record.data, "roomId").is_empty())
        }) {
            collect(
                settle_data_str(&block.data, "from"),
                settle_data_str(&block.data, "to"),
            )?;
        }
        for date in days {
            if settle_available_on(records, &type_id, &date, business_date, now) < 0 {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "PMS_SOLD_OUT",
                    "Not enough rooms on the requested date",
                ));
            }
        }
    }
    Ok(())
}

/// Retained `eligible(s, stayId, at, change, override)`
/// (`pms-booking-changes.ts:339-348`); returns the stay's guest account.
fn settle_change_eligible(
    records: &[PmsRecord],
    property_state: &str,
    stay_id: &str,
    at: i64,
    change: bool,
    staff_override: bool,
) -> Result<String, BusinessError> {
    let stay = settle_record_ref(records, "stay", stay_id)?;
    let reservation_id = stay
        .data
        .get("reservationId")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?
        .to_owned();
    let reservation = settle_record_ref(records, "reservation", &reservation_id)?;
    let policy = stay
        .data
        .get("bookingPolicy")
        .filter(|value| !value.is_null())
        .or_else(|| reservation.data.get("bookingPolicy"))
        .filter(|value| !value.is_null());
    let deadline = policy
        .and_then(|value| value.get("deadline"))
        .and_then(Value::as_i64);
    if !staff_override && deadline.is_some_and(|deadline| at >= deadline) {
        return Err(settlement_conflict(
            "PMS_CONTACT_HOTEL",
            "The free-cancellation deadline has passed. Contact the hotel",
        ));
    }
    let blocked = policy
        .and_then(|value| value.get("collection"))
        .and_then(|collection| {
            collection.get(if change {
                "changesAllowed"
            } else {
                "cancellationsAllowed"
            })
        })
        .and_then(Value::as_bool)
        == Some(false);
    if property_state != "open"
        || settle_data_str(&stay.data, "state") != "reserved"
        || settle_data_str(&reservation.data, "state") != "confirmed"
        || policy.is_none()
        || (!staff_override && (deadline.is_some_and(|deadline| at >= deadline) || blocked))
    {
        return Err(settlement_conflict(
            "PMS_CONTACT_HOTEL",
            "This room can no longer be changed online. Contact the hotel",
        ));
    }
    let guest_account_id = stay
        .data
        .get("guestAccountId")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?
        .to_owned();
    let has_financial_activity = records.iter().any(|record| {
        record.kind == "entry"
            && record.data.get("guestAccountId").and_then(Value::as_str)
                == Some(guest_account_id.as_str())
            && (matches!(
                settle_data_str(&record.data, "kind"),
                "charge" | "adjustment"
            ) || (settle_data_str(&record.data, "kind") == "allocation"
                && settle_data_str(&record.data, "description") != "payment.refund_liability"))
    });
    if has_financial_activity {
        return Err(settlement_conflict(
            "PMS_CONTACT_HOTEL",
            "This room has financial activity. Contact the hotel",
        ));
    }
    Ok(guest_account_id)
}

/// Retained `assertManualFunding` (`pms-booking-changes.ts:366-376`): the
/// proposal's captured manual advance sources must still match, online
/// receipt sources excluded. Reads snapshot-local advance sources only;
/// no allocation-credit hydrate step is invented here.
async fn settle_assert_manual_funding<R>(
    repository: &mut R,
    records: &[PmsRecord],
    proposal: &Value,
) -> Result<(), R::Error>
where
    R: PmsPublicBookingRepository,
{
    let items = proposal
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| R::Error::from(record_invalid()))?;
    for item in items {
        let Some(manual) = item.get("manualFunding").filter(|value| !value.is_null()) else {
            continue;
        };
        let stay_id = item
            .get("stayId")
            .and_then(Value::as_str)
            .ok_or_else(|| R::Error::from(record_invalid()))?;
        let stay = settle_record_ref(records, "stay", stay_id).map_err(R::Error::from)?;
        let guest_account_id = stay
            .data
            .get("guestAccountId")
            .and_then(Value::as_str)
            .ok_or_else(|| R::Error::from(record_invalid()))?
            .to_owned();
        let online_ids: Vec<String> = repository
            .read_online_refund_sources(stay_id)
            .await?
            .into_iter()
            .map(|source| source.entry_id)
            .collect();
        let current = Value::Array(
            available_advance_sources(records, &guest_account_id)
                .into_iter()
                .filter(|(entry_id, _)| !online_ids.contains(entry_id))
                .map(
                    |(entry_id, amount)| serde_json::json!({"entryId": entry_id, "amount": amount}),
                )
                .collect(),
        );
        if current != *manual {
            return Err(R::Error::from(settlement_conflict(
                "PMS_REFUND_FUNDING_CHANGED",
                "Room advance changed. Review the payment difference again",
            )));
        }
    }
    Ok(())
}

/// Retained engine `stay.replace` (`pms-engine.ts:1257-1268`) for the
/// accepted proposal room, policy and nightly prices.
fn settle_apply_stay_replace(
    records: &mut [PmsRecord],
    business_date: &str,
    stay_id: &str,
    room: &Value,
    policy: &Value,
    night_prices: &[Value],
    now: i64,
) -> Result<(), BusinessError> {
    if settle_data_str(&settle_record_ref(records, "stay", stay_id)?.data, "state") != "reserved" {
        return Err(settlement_conflict(
            "PMS_ALREADY_CHECKED_IN",
            "Only future stays can be changed online",
        ));
    }
    let type_id = room
        .get("typeId")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?;
    let arrival = room
        .get("arrival")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?;
    let departure = room
        .get("departure")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?;
    let expected = settle_dates(arrival, departure)?;
    let mut actual: Vec<&str> = Vec::with_capacity(night_prices.len());
    for night in night_prices {
        if settle_money(night, "net")?
            + settle_money(night, "service")?
            + settle_money(night, "tax")?
            != settle_money(night, "total")?
        {
            return Err(settlement_conflict(
                "PMS_PRICE_SNAPSHOT_REQUIRED",
                "Retain the accepted nightly quote",
            ));
        }
        actual.push(
            night
                .get("date")
                .and_then(Value::as_str)
                .ok_or_else(record_invalid)?,
        );
    }
    if actual != expected.iter().map(String::as_str).collect::<Vec<_>>() {
        return Err(settlement_conflict(
            "PMS_PRICE_SNAPSHOT_REQUIRED",
            "Retain the accepted nightly quote",
        ));
    }
    settle_check_capacity(
        records,
        type_id,
        arrival,
        departure,
        stay_id,
        business_date,
        now,
    )?;
    let stay = settle_record_mut(records, "stay", stay_id)?;
    if let Some(room_object) = room.as_object() {
        for (field, value) in room_object {
            stay.data[field] = value.clone();
        }
    }
    stay.data["prices"] = Value::Array(night_prices.to_vec());
    stay.data["roomId"] = serde_json::json!("");
    stay.data["segments"] = serde_json::json!([]);
    if let Some(data) = stay.data.as_object_mut() {
        data.remove("roomTypePeriods");
    }
    stay.data["bookingPolicy"] = policy.clone();
    settle_touch(stay, now);
    settle_reconcile_capacity(records, business_date, now)
}

/// Retained engine `stay.cancel` zero-fee leg (`pms-engine.ts:1019-1056`)
/// for a cancel-kind proposal item.
fn settle_apply_stay_cancel(
    records: &mut [PmsRecord],
    stay_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let reservation_id = {
        let stay = settle_record_ref(records, "stay", stay_id)?;
        if settle_data_str(&stay.data, "state") != "reserved" {
            return Err(settlement_conflict(
                "PMS_ALREADY_CHECKED_IN",
                "Only rooms that have not checked in can be cancelled",
            ));
        }
        stay.data
            .get("reservationId")
            .and_then(Value::as_str)
            .ok_or_else(record_invalid)?
            .to_owned()
    };
    {
        let stay = settle_record_mut(records, "stay", stay_id)?;
        stay.data["state"] = serde_json::json!("cancelled");
        settle_touch(stay, now);
    }
    let other_states: Vec<String> = records
        .iter()
        .filter(|record| {
            record.kind == "stay"
                && record.data.get("reservationId").and_then(Value::as_str)
                    == Some(reservation_id.as_str())
        })
        .map(|record| settle_data_str(&record.data, "state").to_owned())
        .collect();
    if other_states
        .iter()
        .all(|state| state != "reserved" && state != "in_house")
    {
        let state = if other_states.iter().any(|state| state == "checked_out") {
            "completed"
        } else {
            "cancelled"
        };
        let reservation = settle_record_mut(records, "reservation", &reservation_id)?;
        reservation.data["state"] = serde_json::json!(state);
        settle_touch(reservation, now);
    }
    Ok(())
}

/// Retained `amounts(price, {taxInclusive: true, serviceBps: 0, taxBps})`
/// split (`pms-model.ts:461-471`), round half up: `(net, service, tax)`.
fn settle_amounts_inclusive(price: i64, tax_bps: i64) -> (i64, i64, i64) {
    let round = |numerator: i128, denominator: i128| -> i64 {
        ((numerator + denominator / 2) / denominator) as i64
    };
    let net = round(
        price as i128 * 100_000_000,
        10_000 * (10_000 + tax_bps as i128),
    );
    (net, 0, price - net)
}

fn settle_no_pending_refund(
    records: &[PmsRecord],
    guest_account_id: &str,
) -> Result<(), BusinessError> {
    let account = settle_record_ref(records, "guest_account", guest_account_id)?;
    let pending = records.iter().any(|record| {
        record.kind == "refund"
            && record.data.get("guestAccountId").and_then(Value::as_str) == Some(guest_account_id)
            && matches!(
                record.data.get("state").and_then(Value::as_str),
                Some("requested" | "approved")
            )
    });
    if settle_money_or_zero(&account.data, "refundReserved") != 0
        || settle_money_or_zero(&account.data, "depositRefundReserved") != 0
        || pending
    {
        return Err(settlement_conflict(
            "PMS_REFUND_PENDING",
            "Complete pending refunds first",
        ));
    }
    Ok(())
}

fn settle_open_account(records: &[PmsRecord], guest_account_id: &str) -> Result<(), BusinessError> {
    let account = settle_record_ref(records, "guest_account", guest_account_id)?;
    if !matches!(
        account.data.get("state").and_then(Value::as_str),
        Some("open" | "credit")
    ) {
        return Err(settlement_conflict(
            "PMS_GUEST_ACCOUNT_CLOSED",
            "The bill is closed",
        ));
    }
    Ok(())
}

/// Retained engine `booking.cancellation_fee` charge leg
/// (`pms-engine.ts:1269-1274`, charge at `:251-293`): approved fee
/// accounting and a reserved stay, then the traced charge and advance
/// allocation. Postings stay with composition, as for every entry here.
#[allow(clippy::too_many_arguments)]
fn settle_apply_cancellation_fee(
    records: &mut Vec<PmsRecord>,
    config: &Value,
    business_date: &str,
    stay_id: &str,
    amount: i64,
    reference: &str,
    entry_id: &str,
    allocation_entry_id: &str,
    actor_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let (guest_account_id, tax_bps) = {
        let stay = settle_record_ref(records, "stay", stay_id)?;
        let reservation_id = stay
            .data
            .get("reservationId")
            .and_then(Value::as_str)
            .ok_or_else(record_invalid)?
            .to_owned();
        let reservation = settle_record_ref(records, "reservation", &reservation_id)?;
        let policy = stay
            .data
            .get("bookingPolicy")
            .filter(|value| !value.is_null())
            .or_else(|| reservation.data.get("bookingPolicy"))
            .filter(|value| !value.is_null());
        let approved = config
            .get("bookingFees")
            .and_then(|value| value.get("approvedBy"))
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty());
        if !approved || settle_data_str(&stay.data, "state") != "reserved" {
            return Err(settlement_conflict(
                "PMS_FEE_ACCOUNT_REQUIRED",
                "Finance must approve separate cancellation fee accounting",
            ));
        }
        let guest_account_id = stay
            .data
            .get("guestAccountId")
            .and_then(Value::as_str)
            .ok_or_else(record_invalid)?
            .to_owned();
        let tax_bps = policy
            .and_then(|value| value.get("feeTaxBps"))
            .and_then(Value::as_i64)
            .or_else(|| config.get("taxBps").and_then(Value::as_i64))
            .unwrap_or(0);
        (guest_account_id, tax_bps)
    };
    settle_open_account(records, &guest_account_id)?;
    settle_no_pending_refund(records, &guest_account_id)?;
    let source_key = format!("cancellation-fee:{stay_id}:{reference}");
    if records.iter().any(|record| {
        record.kind == "entry" && settle_data_str(&record.data, "sourceKey") == source_key
    }) {
        return Ok(());
    }
    {
        let account = settle_record_ref(records, "guest_account", &guest_account_id)?;
        let issued = account
            .data
            .get("invoiceId")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty());
        if issued {
            return Err(settlement_conflict(
                "PMS_INVOICE_ISSUED",
                "An invoice has been issued. Add new items to a new bill",
            ));
        }
    }
    if amount <= 0 {
        return Err(settlement_conflict(
            "PMS_ZERO_CHARGE",
            "The charge must be greater than zero",
        ));
    }
    let (net, service, tax) = settle_amounts_inclusive(amount, tax_bps);
    let mut entry = settlement_entry(
        entry_id,
        &guest_account_id,
        business_date,
        "charge",
        "Cancellation fee",
        amount,
        tax,
        "",
        "",
        now,
    );
    entry.data["net"] = serde_json::json!(net);
    entry.data["service"] = serde_json::json!(service);
    entry.data["actorId"] = serde_json::json!(actor_id);
    entry.data["sourceKey"] = serde_json::json!(source_key);
    entry.data["cancellationFee"] = serde_json::json!(true);
    records.push(entry);
    {
        let account = settle_record_mut(records, "guest_account", &guest_account_id)?;
        let due = settle_money(&account.data, "due")?;
        account.data["due"] = serde_json::json!(due + amount);
        settle_touch(account, now);
    }
    allocate_advance(
        records,
        &guest_account_id,
        business_date,
        allocation_entry_id,
        now,
    )?;
    let account = settle_record_mut(records, "guest_account", &guest_account_id)?;
    settle_touch(account, now);
    Ok(())
}

/// Retained engine `refund.request` advance-pocket leg
/// (`pms-engine.ts:1698-1721`) for a staff proposal's manual refund.
fn settle_apply_manual_refund(
    records: &mut Vec<PmsRecord>,
    guest_account_id: &str,
    amount: i64,
    reason: &str,
    requested_by: &str,
    refund_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    settle_open_account(records, guest_account_id)?;
    settle_no_pending_refund(records, guest_account_id)?;
    let advance = {
        let account = settle_record_ref(records, "guest_account", guest_account_id)?;
        settle_money(&account.data, "advance")?
    };
    if amount > advance {
        return Err(settlement_conflict(
            "PMS_REFUND_EXCEEDS_BALANCE",
            "Refund exceeds the remaining balance",
        ));
    }
    records.push(PmsRecord {
        id: refund_id.to_owned(),
        kind: "refund".to_owned(),
        version: 1,
        updated_at: now,
        data: serde_json::json!({
            "guestAccountId": guest_account_id,
            "amount": amount,
            "pocket": "advance",
            "reason": reason,
            "state": "requested",
            "requestedBy": requested_by,
            "approvedBy": "",
        }),
    });
    Ok(())
}

fn change_proposal_stay_id(item: &Value) -> Result<&str, BusinessError> {
    item.get("stayId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(record_invalid)
}

/// Retained `apply(tx, s, proposal, slug, env, now, acceptedAt)`
/// (`pms-booking-changes.ts:439-487`) record legs: eligibility and manual
/// funding revalidation, originals freed, fee/cancel/replace per item,
/// online then manual refunds, and the reservation history entry. The
/// change mail queues in the caller after the single persist, exactly as
/// the non-change settlement queues its confirmation mail. `id_seed`
/// derives the deterministic entry ids the retained engine mints as
/// random UUIDs: the settlement passes its payment id, the inline
/// confirm producer passes its idempotency key.
struct BookingChangeApply<'a> {
    records: &'a mut Vec<PmsRecord>,
    config: &'a Value,
    property: &'a PmsPropertyRow,
    proposal: &'a Value,
    id_seed: &'a str,
    now: i64,
    accepted_at: i64,
}

async fn settle_apply_booking_change<R>(
    repository: &mut R,
    apply: BookingChangeApply<'_>,
) -> Result<(), R::Error>
where
    R: PmsPublicBookingRepository,
{
    let BookingChangeApply {
        records,
        config,
        property,
        proposal,
        id_seed,
        now,
        accepted_at,
    } = apply;
    let invalid = || R::Error::from(record_invalid());
    let kind = proposal
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let change = kind == "change";
    if !matches!(kind, "change" | "cancel") {
        return Err(invalid());
    }
    let staff = proposal.get("staff").filter(|value| !value.is_null());
    let staff_override = staff
        .and_then(|value| value.get("override"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let staff_reason = staff
        .and_then(|value| value.get("reason"))
        .and_then(Value::as_str);
    let staff_user = staff
        .and_then(|value| value.get("userId"))
        .and_then(Value::as_str);
    let items = proposal
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    for item in items {
        let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
        settle_change_eligible(
            records,
            &property.state,
            stay_id,
            accepted_at,
            change,
            staff_override,
        )
        .map_err(R::Error::from)?;
    }
    settle_assert_manual_funding(repository, records, proposal).await?;
    if change {
        for item in items {
            let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
            let stay = settle_record_mut(records, "stay", stay_id).map_err(R::Error::from)?;
            stay.data["state"] = serde_json::json!("cancelled");
        }
    }
    for (index, item) in items.iter().enumerate() {
        let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
        if change {
            let stay = settle_record_mut(records, "stay", stay_id).map_err(R::Error::from)?;
            stay.data["state"] = serde_json::json!("reserved");
        }
        let fee = item.get("fee").and_then(Value::as_i64).unwrap_or(0);
        if fee != 0 {
            let reference = proposal
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(invalid)?
                .to_string();
            settle_apply_cancellation_fee(
                records,
                config,
                &property.business_date,
                stay_id,
                fee,
                &reference,
                &public_booking_id(id_seed, &format!("cancellation-fee-entry-{index}")),
                &public_booking_id(id_seed, &format!("cancellation-fee-allocate-entry-{index}")),
                "guest:self-service",
                now,
            )
            .map_err(R::Error::from)?;
        }
        if change {
            let room = item.get("room").ok_or_else(invalid)?;
            let line = item
                .get("quote")
                .and_then(|quote| quote.get("lines"))
                .and_then(Value::as_array)
                .and_then(|lines| lines.first())
                .ok_or_else(invalid)?;
            let policy = line.get("policy").ok_or_else(invalid)?;
            let nights = line
                .get("nights")
                .and_then(Value::as_array)
                .ok_or_else(invalid)?;
            settle_apply_stay_replace(
                records,
                &property.business_date,
                stay_id,
                room,
                policy,
                nights,
                now,
            )
            .map_err(R::Error::from)?;
        } else {
            settle_apply_stay_cancel(records, stay_id, now).map_err(R::Error::from)?;
        }
    }
    for item in items {
        let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
        let manual_refund = item
            .get("manualRefund")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let mut refund = item.get("refund").and_then(Value::as_i64).unwrap_or(0) - manual_refund;
        if refund != 0 {
            let guest_account_id = settle_record_ref(records, "stay", stay_id)
                .map_err(R::Error::from)?
                .data
                .get("guestAccountId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            let reason = staff_reason.unwrap_or("Guest booking revision");
            let requested_by = staff_user.unwrap_or("guest:self-service");
            for source in repository.read_online_refund_sources(stay_id).await? {
                let traced = available_advance_sources(records, &guest_account_id)
                    .into_iter()
                    .find(|(entry_id, _)| entry_id == &source.entry_id)
                    .map(|(_, amount)| amount)
                    .unwrap_or(0);
                let amount = crate::application::booking_changes::booking_change_refund_leg_amount(
                    refund,
                    (source.amount_minor - source.refunded).min(traced),
                );
                if amount > 0 {
                    repository
                        .request_booking_refund(
                            &source.payment_id,
                            stay_id,
                            amount,
                            reason,
                            requested_by,
                            now,
                            records,
                        )
                        .await?;
                    refund -= amount;
                }
            }
            if refund != 0 {
                return Err(R::Error::from(settlement_conflict(
                    "PMS_REFUND_FUNDING_CHANGED",
                    "Original refund sources changed",
                )));
            }
        }
    }
    for (index, item) in items.iter().enumerate() {
        let manual_refund = item
            .get("manualRefund")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if manual_refund != 0 {
            let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
            let guest_account_id = settle_record_ref(records, "stay", stay_id)
                .map_err(R::Error::from)?
                .data
                .get("guestAccountId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            let staff = staff.ok_or_else(invalid)?;
            let reason = staff
                .get("reason")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            let user_id = staff
                .get("userId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            settle_apply_manual_refund(
                records,
                &guest_account_id,
                manual_refund,
                reason,
                user_id,
                &public_booking_id(id_seed, &format!("manual-refund-{index}")),
                now,
            )
            .map_err(R::Error::from)?;
        }
    }
    let reservation_id = proposal
        .get("reservationId")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?
        .to_owned();
    let mut action = String::new();
    if let Some(reason) = staff_reason {
        action.push_str(&format!("{reason}; "));
    }
    if staff_override {
        action.push_str("Policy override; ");
    }
    action.push_str(&format!(
        "{} {} room(s); additional payment {}; refund requested {}",
        if change { "Changed" } else { "Cancelled" },
        items.len(),
        proposal.get("dueNow").and_then(Value::as_i64).unwrap_or(0),
        proposal.get("refund").and_then(Value::as_i64).unwrap_or(0),
    ));
    {
        let reservation =
            settle_record_mut(records, "reservation", &reservation_id).map_err(R::Error::from)?;
        let mut history = reservation
            .data
            .get("history")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        history.push(serde_json::json!({
            "at": now,
            "actor": staff_user.unwrap_or("guest:self-service"),
            "action": action,
        }));
        reservation.data["history"] = Value::Array(history);
        settle_touch(reservation, now);
    }
    Ok(())
}

/// Settle one `purpose == 'change'` attempt (retained
/// `settleBookingChange`, `pms-booking-changes.ts:589-651`): release the
/// pending-change holds, trial-validate the proposal against the
/// reservation version and availability, then either bank the Stripe
/// receipt legs and apply the proposal, or — paid but invalid — bank the
/// receipt as unallocated with a refund review, or expire unpaid. The
/// allocation sum is verified before the first write here, exactly as the
/// non-change settlement does; the retained `pms_w006` refund-request
/// reason and `pms_w008` payment mark stay with the precedent ports
/// (`insert_payment_refund_request`/`mark_payment_settled_out`) until the
/// adapter binds the change-specific writes.
#[allow(clippy::too_many_arguments)]
async fn settle_booking_change<R, C>(
    repository: &mut R,
    snapshot: &PmsPublicBookingSnapshot,
    current: &PmsPublicBookingPaymentRow,
    paid: bool,
    provider_succeeded_at: Option<i64>,
    payment_intent_id: Option<&str>,
    cipher: &C,
    mail_config: &PmsBookingMailConfig,
    now: i64,
) -> Result<PmsBookingSettlementOutcome, R::Error>
where
    R: PmsPublicBookingRepository,
    C: PmsBookingMailCipher + ?Sized,
{
    let invalid = || R::Error::from(record_invalid());
    let change_row = repository
        .read_booking_change(&current.id)
        .await?
        .ok_or_else(|| R::Error::from(change_missing()))?;
    let property = snapshot.property.clone();
    let config_value: Value = serde_json::from_str(&property.config_json).map_err(|_| invalid())?;
    let initial = snapshot.records.clone();
    let mut records = snapshot.records.clone();
    settle_release_holds(&mut records, &change_row.id, now);
    let proposal: Value = serde_json::from_str(&change_row.proposal_json).map_err(|_| invalid())?;
    let succeeded_at = provider_succeeded_at.unwrap_or(now);
    let reservation_version = settle_record_ref(&records, "reservation", &current.reservation_id)
        .map_err(R::Error::from)?
        .version;
    let mut valid = paid
        && succeeded_at < current.expires_at
        && reservation_version == change_row.reservation_version;
    if valid {
        let items = proposal
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(invalid)?;
        let staff_override = proposal
            .get("staff")
            .and_then(|value| value.get("override"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut trial = records.clone();
        for item in items {
            let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
            let stay = settle_record_mut(&mut trial, "stay", stay_id).map_err(R::Error::from)?;
            stay.data["state"] = serde_json::json!("cancelled");
        }
        let trial_valid: Result<bool, R::Error> = async {
            settle_assert_manual_funding(repository, &records, &proposal).await?;
            for item in items {
                let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
                settle_change_eligible(
                    &records,
                    &property.state,
                    stay_id,
                    succeeded_at,
                    true,
                    staff_override,
                )
                .map_err(R::Error::from)?;
                let room = item.get("room").ok_or_else(invalid)?;
                let nights = item
                    .get("quote")
                    .and_then(|quote| quote.get("lines"))
                    .and_then(Value::as_array)
                    .and_then(|lines| lines.first())
                    .and_then(|line| line.get("nights"))
                    .and_then(Value::as_array)
                    .ok_or_else(invalid)?;
                let trial_stay =
                    settle_record_mut(&mut trial, "stay", stay_id).map_err(R::Error::from)?;
                if let Some(room_object) = room.as_object() {
                    // Clone first: room borrows the proposal, trial is a
                    // separate snapshot, so the merge copies field values.
                    for (field, value) in room_object.clone() {
                        trial_stay.data[field] = value;
                    }
                }
                trial_stay.data["state"] = serde_json::json!("reserved");
                trial_stay.data["prices"] = Value::Array(nights.clone());
            }
            let mut available = true;
            'nights: for item in items {
                let room = item.get("room").ok_or_else(invalid)?;
                let type_id = room
                    .get("typeId")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?;
                let nights = item
                    .get("quote")
                    .and_then(|quote| quote.get("lines"))
                    .and_then(Value::as_array)
                    .and_then(|lines| lines.first())
                    .and_then(|line| line.get("nights"))
                    .and_then(Value::as_array)
                    .ok_or_else(invalid)?;
                for night in nights {
                    let date = night
                        .get("date")
                        .and_then(Value::as_str)
                        .ok_or_else(invalid)?;
                    if settle_available_on(&trial, type_id, date, &property.business_date, now) < 0
                    {
                        available = false;
                        break 'nights;
                    }
                }
            }
            Ok(available)
        }
        .await;
        valid = matches!(trial_valid, Ok(true));
    }
    let intent_reference = payment_intent_id.unwrap_or_default();
    if valid {
        let allocations: Vec<Value> =
            serde_json::from_str(&current.allocation_json).map_err(|_| invalid())?;
        let mut parsed: Vec<(String, String, i64)> = Vec::with_capacity(allocations.len());
        let mut allocated_total: i64 = 0;
        for allocation in &allocations {
            let stay_id = allocation
                .get("stayId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            let guest_account_id = allocation
                .get("guestAccountId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            let amount = allocation
                .get("amount")
                .and_then(Value::as_i64)
                .ok_or_else(invalid)?;
            allocated_total = allocated_total.checked_add(amount).ok_or_else(invalid)?;
            parsed.push((stay_id, guest_account_id, amount));
        }
        if allocated_total != current.amount_minor {
            return Err(R::Error::from(settlement_conflict(
                "PMS_PAYMENT_ALLOCATION_CHANGED",
                "Receipt allocations must equal the original payment",
            )));
        }
        let mut entry_ids: Vec<String> = Vec::with_capacity(parsed.len());
        let mut offset: i64 = 0;
        for (index, (_, guest_account_id, amount)) in parsed.iter().enumerate() {
            let receipt_entry_id =
                public_booking_id(&current.id, &format!("receipt-entry-{index}"));
            let allocation_entry_id =
                public_booking_id(&current.id, &format!("allocate-entry-{index}"));
            apply_stripe_receipt(
                &mut records,
                &config_value,
                &property.business_date,
                guest_account_id,
                *amount,
                intent_reference,
                &receipt_entry_id,
                &allocation_entry_id,
                now,
            )
            .map_err(R::Error::from)?;
            let entry = settle_record_mut(&mut records, "entry", &receipt_entry_id)
                .map_err(R::Error::from)?;
            entry.data["sourceKey"] = serde_json::json!(format!("online-payment:{}", current.id));
            entry.data["providerPaymentOffset"] = serde_json::json!(offset);
            offset += *amount;
            entry_ids.push(receipt_entry_id);
        }
        settle_apply_booking_change(
            repository,
            BookingChangeApply {
                records: &mut records,
                config: &config_value,
                property: &property,
                proposal: &proposal,
                id_seed: &current.id,
                now,
                accepted_at: succeeded_at,
            },
        )
        .await?;
        persist_settlement(
            repository,
            &property,
            &config_value,
            &initial,
            &records,
            now,
        )
        .await?;
        for (index, ((stay_id, guest_account_id, amount), entry_id)) in
            parsed.iter().zip(entry_ids.iter()).enumerate()
        {
            repository
                .insert_allocation(&PmsPublicBookingAllocationInsert {
                    id: public_booking_id(&current.id, &format!("allocation-{index}")),
                    payment_id: current.id.clone(),
                    stay_id: stay_id.clone(),
                    guest_account_id: guest_account_id.clone(),
                    entry_id: entry_id.clone(),
                    amount_minor: *amount,
                    created_at: now,
                })
                .await?;
        }
        repository
            .mark_booking_change(&change_row.id, "applied")
            .await?;
        repository.mark_payment_confirmed(&current.id, now).await?;
        queue_booking_mail(
            repository,
            cipher,
            mail_config,
            &property.id,
            &current.reservation_id,
            &current.holding_slug,
            PmsBookingMailKind::Change,
            &public_booking_id(&current.id, "change-token"),
            &public_booking_id(&current.id, "change-mail"),
            now,
        )
        .await?;
        return Ok(PmsBookingSettlementOutcome {
            status: "confirmed".to_owned(),
            paid: true,
        });
    }
    if paid {
        let items = proposal
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(invalid)?;
        let first_item = items.first().ok_or_else(invalid)?;
        let first_stay_id = change_proposal_stay_id(first_item).map_err(R::Error::from)?;
        let guest_account_id = settle_record_ref(&records, "stay", first_stay_id)
            .map_err(R::Error::from)?
            .data
            .get("guestAccountId")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?
            .to_owned();
        apply_unallocated_receipt(
            &mut records,
            &config_value,
            &property.business_date,
            &guest_account_id,
            current.amount_minor,
            intent_reference,
            &public_booking_id(&current.id, "unallocated-entry"),
            &current.id,
            now,
        )
        .map_err(R::Error::from)?;
    }
    persist_settlement(
        repository,
        &property,
        &config_value,
        &initial,
        &records,
        now,
    )
    .await?;
    if paid {
        repository
            .insert_payment_refund_request(
                &public_booking_id(&current.id, "refund-request"),
                &current.id,
                current.amount_minor,
                now,
            )
            .await?;
    }
    repository
        .mark_booking_change(&change_row.id, "expired")
        .await?;
    let (status, refund_state, refund_requested_at) = if paid {
        ("refund_review", Some("requested"), Some(now))
    } else {
        ("expired", None, None)
    };
    repository
        .mark_payment_settled_out(&current.id, status, refund_state, refund_requested_at, now)
        .await?;
    Ok(PmsBookingSettlementOutcome {
        status: status.to_owned(),
        paid,
    })
}

/// Reconcile one booking payment attempt against Stripe and settle it
/// locally (retained `reconcileBookingPayment`, `pms-booking.ts:670-772`).
/// Attempts that are neither `payment_pending` nor `expired` are untouched;
/// an unpaid attempt before its expiry is untouched; a paid attempt whose
/// provider facts do not bind to this exact attempt is refused with
/// `PMS_PAYMENT_MISMATCH` before any settlement write beyond the retained
/// intent observation.
pub async fn reconcile_booking_payment<R, S, C>(
    repository: &mut R,
    stripe: &S,
    cipher: &C,
    config: &PmsBookingMailConfig,
    payment_id: &str,
    now: i64,
) -> Result<PmsBookingSettlementOutcome, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
{
    let row = repository
        .read_payment(payment_id)
        .await?
        .ok_or_else(|| R::Error::from(payment_not_found()))?;
    if !matches!(row.status.as_str(), "payment_pending" | "expired") {
        return Ok(PmsBookingSettlementOutcome {
            status: row.status.clone(),
            paid: false,
        });
    }
    // Retained settle-existing purchase authority stays with the caller's
    // unit wrapper, like the create producer's new-work wrapper.
    let mut paid = false;
    let mut provider_succeeded_at: Option<i64> = None;
    let mut payment_intent_id: Option<String> = None;
    if let Some(checkout_id) = &row.checkout_id {
        let mut session = stripe
            .checkout_session(row.livemode, &row.account_id, checkout_id)
            .await
            .map_err(R::Error::from)?;
        if session.payment_status != "paid" && now >= row.expires_at && session.status == "open" {
            stripe
                .expire_checkout_session(row.livemode, &row.account_id, checkout_id, &row.id)
                .await
                .map_err(R::Error::from)?;
            session = stripe
                .checkout_session(row.livemode, &row.account_id, checkout_id)
                .await
                .map_err(R::Error::from)?;
        }
        if session.payment_status == "paid" {
            let intent_ref = session
                .payment_intent_id
                .clone()
                .ok_or_else(|| R::Error::from(payment_mismatch()))?;
            let intent = stripe
                .payment_intent(row.livemode, &row.account_id, &intent_ref)
                .await
                .map_err(R::Error::from)?;
            if intent.status != "succeeded"
                || intent.amount_received != row.amount_minor
                || intent.currency != "thb"
                || intent.payment_id.as_deref() != Some(row.id.as_str())
            {
                return Err(R::Error::from(payment_mismatch()));
            }
            payment_intent_id = Some(intent.id.clone());
            repository
                .record_payment_intent(&row.id, &intent.id, now)
                .await?;
            provider_succeeded_at = Some(
                stripe
                    .verified_payment_time(
                        row.livemode,
                        &row.account_id,
                        &intent.id,
                        row.provider_succeeded_at,
                        row.created_at,
                        now,
                    )
                    .await
                    .map_err(R::Error::from)?,
            );
            paid = true;
        }
    }
    if !paid && now < row.expires_at {
        return Ok(PmsBookingSettlementOutcome {
            status: row.status.clone(),
            paid: false,
        });
    }
    if paid {
        repository
            .mark_payment_paid_observed(
                &row.id,
                payment_intent_id.as_deref(),
                provider_succeeded_at,
                provider_succeeded_at.unwrap_or(now),
            )
            .await?;
    }

    let snapshot = repository.load_locked_snapshot(&row.property_id).await?;
    let current = repository
        .lock_payment(&row.id)
        .await?
        .ok_or_else(|| R::Error::from(payment_not_found()))?;
    if !matches!(current.status.as_str(), "payment_pending" | "expired") {
        return Ok(PmsBookingSettlementOutcome {
            status: current.status.clone(),
            paid,
        });
    }
    if paid {
        repository
            .mark_payment_paid_locked(
                &row.id,
                payment_intent_id.as_deref(),
                provider_succeeded_at,
                provider_succeeded_at.unwrap_or(now),
            )
            .await?;
    }
    if current.purpose == "change" {
        // Retained change settlement (`settleBookingChange`); the
        // settle-existing purchase authority stays with the caller's unit,
        // exactly as above for the non-change path.
        return settle_booking_change(
            repository,
            &snapshot,
            &current,
            paid,
            provider_succeeded_at,
            payment_intent_id.as_deref(),
            cipher,
            config,
            now,
        )
        .await;
    }

    let property = snapshot.property.clone();
    let config_value: Value = serde_json::from_str(&property.config_json)
        .map_err(|_| R::Error::from(record_invalid()))?;
    let initial = snapshot.records.clone();
    let mut records = snapshot.records.clone();
    let reservation_state = {
        let reservation = settle_record_ref(&records, "reservation", &current.reservation_id)
            .map_err(R::Error::from)?;
        reservation
            .data
            .get("state")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| R::Error::from(record_invalid()))?
    };
    let succeeded_at = provider_succeeded_at.unwrap_or(now);
    let eligible = paid && succeeded_at < current.expires_at;
    let mut can_allocate = eligible;
    if can_allocate && reservation_state == "cancelled" && current.status == "expired" {
        // Retained revival trial: the cancelled attempt's stays may only
        // confirm again when every night still fits without them.
        let mut trial = records.clone();
        for record in trial.iter_mut() {
            if record.kind == "stay"
                && record.data.get("reservationId").and_then(Value::as_str)
                    == Some(current.reservation_id.as_str())
            {
                record.data["state"] = serde_json::json!("reserved");
            }
        }
        can_allocate = reservation_stays_available(
            &trial,
            &current.reservation_id,
            &property.business_date,
            now,
        )
        .map_err(R::Error::from)?;
        if can_allocate {
            for record in records.iter_mut() {
                if record.kind == "stay"
                    && record.data.get("reservationId").and_then(Value::as_str)
                        == Some(current.reservation_id.as_str())
                {
                    record.data["state"] = serde_json::json!("reserved");
                    settle_touch(record, now);
                }
            }
        }
    } else {
        can_allocate = can_allocate && reservation_state == "payment_pending";
    }
    if can_allocate {
        can_allocate = reservation_stays_available(
            &records,
            &current.reservation_id,
            &property.business_date,
            now,
        )
        .map_err(R::Error::from)?;
    }

    let intent_reference = payment_intent_id.clone().unwrap_or_default();
    if can_allocate {
        // Allocation sum is verified before the first write here; retained
        // TS checks after persisting each leg inside the same transaction,
        // so the caller-visible outcome is identical.
        let allocations: Vec<Value> = serde_json::from_str(&current.allocation_json)
            .map_err(|_| R::Error::from(record_invalid()))?;
        let mut parsed: Vec<(String, String, i64)> = Vec::with_capacity(allocations.len());
        let mut allocated_total: i64 = 0;
        for allocation in &allocations {
            let stay_id = allocation
                .get("stayId")
                .and_then(Value::as_str)
                .ok_or_else(|| R::Error::from(record_invalid()))?
                .to_owned();
            let guest_account_id = allocation
                .get("guestAccountId")
                .and_then(Value::as_str)
                .ok_or_else(|| R::Error::from(record_invalid()))?
                .to_owned();
            let amount = allocation
                .get("amount")
                .and_then(Value::as_i64)
                .ok_or_else(|| R::Error::from(record_invalid()))?;
            allocated_total = allocated_total
                .checked_add(amount)
                .ok_or_else(|| R::Error::from(record_invalid()))?;
            parsed.push((stay_id, guest_account_id, amount));
        }
        if allocated_total != current.amount_minor {
            return Err(R::Error::from(settlement_conflict(
                "PMS_PAYMENT_ALLOCATION_CHANGED",
                "Receipt allocations must equal the original payment",
            )));
        }
        {
            let reservation =
                settle_record_mut(&mut records, "reservation", &current.reservation_id)
                    .map_err(R::Error::from)?;
            let mut history = reservation
                .data
                .get("history")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            history.push(serde_json::json!({
                "at": now,
                "actor": "system:stripe",
                "action": "Online payment confirmed",
            }));
            reservation.data["state"] = serde_json::json!("confirmed");
            reservation.data["history"] = Value::Array(history);
            settle_touch(reservation, now);
        }
        let mut entry_ids: Vec<String> = Vec::with_capacity(parsed.len());
        let mut offset: i64 = 0;
        for (index, (_, guest_account_id, amount)) in parsed.iter().enumerate() {
            let receipt_entry_id =
                public_booking_id(&current.id, &format!("receipt-entry-{index}"));
            let allocation_entry_id =
                public_booking_id(&current.id, &format!("allocate-entry-{index}"));
            apply_stripe_receipt(
                &mut records,
                &config_value,
                &property.business_date,
                guest_account_id,
                *amount,
                &intent_reference,
                &receipt_entry_id,
                &allocation_entry_id,
                now,
            )
            .map_err(R::Error::from)?;
            let entry = settle_record_mut(&mut records, "entry", &receipt_entry_id)
                .map_err(R::Error::from)?;
            entry.data["sourceKey"] = serde_json::json!(format!("online-payment:{}", current.id));
            entry.data["providerPaymentOffset"] = serde_json::json!(offset);
            offset += *amount;
            entry_ids.push(receipt_entry_id);
        }
        persist_settlement(
            repository,
            &property,
            &config_value,
            &initial,
            &records,
            now,
        )
        .await?;
        for (index, ((stay_id, guest_account_id, amount), entry_id)) in
            parsed.iter().zip(entry_ids.iter()).enumerate()
        {
            repository
                .insert_allocation(&PmsPublicBookingAllocationInsert {
                    id: public_booking_id(&current.id, &format!("allocation-{index}")),
                    payment_id: current.id.clone(),
                    stay_id: stay_id.clone(),
                    guest_account_id: guest_account_id.clone(),
                    entry_id: entry_id.clone(),
                    amount_minor: *amount,
                    created_at: now,
                })
                .await?;
        }
        repository.mark_payment_confirmed(&current.id, now).await?;
        queue_booking_mail(
            repository,
            cipher,
            config,
            &property.id,
            &current.reservation_id,
            &current.holding_slug,
            PmsBookingMailKind::Confirmation,
            &public_booking_id(&current.id, "confirmation-token"),
            &public_booking_id(&current.id, "confirmation-mail"),
            now,
        )
        .await?;
        return Ok(PmsBookingSettlementOutcome {
            status: "confirmed".to_owned(),
            paid: true,
        });
    }

    if reservation_state == "payment_pending" {
        let reason = if paid {
            "Online payment could not be assigned"
        } else {
            "Online payment period expired"
        };
        apply_reservation_cancel(&mut records, &current.reservation_id, reason, now)
            .map_err(R::Error::from)?;
    }
    if paid {
        let first_account = records
            .iter()
            .find(|record| {
                record.kind == "stay"
                    && record.data.get("reservationId").and_then(Value::as_str)
                        == Some(current.reservation_id.as_str())
            })
            .and_then(|stay| {
                stay.data
                    .get("guestAccountId")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .ok_or_else(|| R::Error::from(record_invalid()))?;
        apply_unallocated_receipt(
            &mut records,
            &config_value,
            &property.business_date,
            &first_account,
            current.amount_minor,
            &intent_reference,
            &public_booking_id(&current.id, "unallocated-entry"),
            &current.id,
            now,
        )
        .map_err(R::Error::from)?;
    }
    persist_settlement(
        repository,
        &property,
        &config_value,
        &initial,
        &records,
        now,
    )
    .await?;
    if paid {
        repository
            .insert_payment_refund_request(
                &public_booking_id(&current.id, "refund-request"),
                &current.id,
                current.amount_minor,
                now,
            )
            .await?;
    }
    let (status, refund_state, refund_requested_at) = if paid {
        ("refund_review", Some("requested"), Some(now))
    } else {
        ("expired", None, None)
    };
    repository
        .mark_payment_settled_out(&current.id, status, refund_state, refund_requested_at, now)
        .await?;
    Ok(PmsBookingSettlementOutcome {
        status: status.to_owned(),
        paid,
    })
}

/// `bookingPaymentStatus` (`pms-booking.ts:656-668`): verify the attempt
/// token, reconcile, then read the summary plus the creation receipt's
/// management token. The history purchase guard stays a caller port.
#[derive(Clone, Debug, PartialEq)]
pub struct PublicBookingPaymentStatus {
    pub summary: PmsBookingSummary,
    pub status: String,
    pub refund_state: Option<String>,
    pub checkout_url: Option<String>,
    pub attempt_token: String,
    pub expires_at: i64,
    pub management_token: Option<String>,
}

pub async fn booking_payment_status<R, S, C, G>(
    repository: &mut R,
    stripe: &S,
    cipher: &C,
    guard: &G,
    config: &PmsBookingMailConfig,
    token: &str,
    now: i64,
) -> Result<PublicBookingPaymentStatus, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    let Some((id, signature)) = token.split_once('.') else {
        return Err(R::Error::from(payment_token_invalid()));
    };
    if id.is_empty() || signature.is_empty() || signature.contains('.') {
        return Err(R::Error::from(payment_token_invalid()));
    }
    let expected = sign_booking_value(&config.secret, &format!("payment:{id}"));
    if signature != expected.as_str() {
        return Err(R::Error::from(payment_token_invalid()));
    }
    let row = repository
        .read_payment(id)
        .await?
        .ok_or_else(|| R::Error::from(payment_not_found()))?;
    guard
        .require_history(&row.property_id)
        .await
        .map_err(R::Error::from)?;
    reconcile_booking_payment(repository, stripe, cipher, config, &row.id, now).await?;
    let row = repository
        .read_payment(&row.id)
        .await?
        .ok_or_else(|| R::Error::from(payment_not_found()))?;
    let summary =
        booking_management_summary(repository, &row.property_id, &row.reservation_id, now).await?;
    let management_token = match repository
        .read_attempt_receipt_response(&row.reservation_id, &row.id)
        .await?
    {
        Some(response_json) => {
            let response: Value = serde_json::from_str(&response_json)
                .map_err(|_| R::Error::from(record_invalid()))?;
            response
                .get("managementToken")
                .and_then(Value::as_str)
                .map(str::to_owned)
        }
        None => None,
    };
    Ok(PublicBookingPaymentStatus {
        checkout_url: if row.status == "payment_pending" {
            row.checkout_url.clone()
        } else {
            None
        },
        summary,
        status: row.status.clone(),
        refund_state: row.refund_state.clone(),
        attempt_token: token.to_owned(),
        expires_at: row.expires_at,
        management_token,
    })
}

const BOOKING_PAYMENT_DRAIN_EXPIRED_RETRY_MS: i64 = 300_000;
const BOOKING_PAYMENT_DRAIN_WINDOW_MS: i64 = 30 * 86_400_000;

/// Drain one bounded booking-payment turn (retained
/// `drainBookingPayments`, `pms-booking.ts:642-667`): reconcile every due
/// attempt in list order, then process every due refund in list order.
/// The selection is the adapter's retained list (`LIMIT 20` each):
/// `payment_pending` attempts, plus `expired` attempts with a checkout
/// whose `updated_at` is at least five minutes old and whose expiry is
/// inside the trailing thirty days. One attempt's failure never stops
/// the turn: its code (truncated to 100 chars) is recorded on the
/// attempt and its open refund requests, exactly as retained, and the
/// next attempt runs. Only the selection reads and the failure marks
/// themselves abort the turn. Idempotency stays with
/// `reconcile_booking_payment` (terminal attempts are untouched) and
/// the drained marks, whose `updated_at` touch rotates the window.
pub async fn drain_pending_booking_payments<R, S, C, F>(
    repository: &mut R,
    stripe: &S,
    cipher: &C,
    config: &PmsBookingMailConfig,
    refunds: &F,
    now: i64,
) -> Result<PmsBookingPaymentDrainReport, R::Error>
where
    R: PmsPublicBookingRepository,
    R::Error: PmsBookingFailureCode,
    S: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    F: PmsBookingRefundProcessor + ?Sized,
{
    let due = repository
        .read_due_booking_payment_ids(
            now.saturating_sub(BOOKING_PAYMENT_DRAIN_EXPIRED_RETRY_MS),
            now.saturating_sub(BOOKING_PAYMENT_DRAIN_WINDOW_MS),
        )
        .await?;
    let mut report = PmsBookingPaymentDrainReport::default();
    for payment_id in &due {
        let outcome =
            match reconcile_booking_payment(repository, stripe, cipher, config, payment_id, now)
                .await
            {
                Ok(_) => repository.mark_payment_drained(payment_id, now).await,
                Err(error) => Err(error),
            };
        match outcome {
            Ok(()) => report.reconciled += 1,
            Err(error) => {
                let code = drain_failure_text(&error.failure_code("PMS_PAYMENT_REVIEW"));
                repository
                    .mark_payment_drain_failed(payment_id, &code, now)
                    .await?;
                repository
                    .mark_refund_drain_failed(payment_id, &code, now)
                    .await?;
                report.reconcile_failed += 1;
            }
        }
    }
    let due_refunds = repository.read_due_booking_refund_ids().await?;
    for payment_id in &due_refunds {
        let outcome = match refunds.process_booking_refund(payment_id, now).await {
            Ok(()) => repository.mark_payment_drained(payment_id, now).await,
            Err(error) => Err(R::Error::from(error)),
        };
        match outcome {
            Ok(()) => report.refunds_processed += 1,
            Err(error) => {
                let code = drain_failure_text(&error.failure_code("PMS_REFUND_REVIEW"));
                repository
                    .mark_payment_drain_failed(payment_id, &code, now)
                    .await?;
                repository
                    .mark_refund_drain_failed(payment_id, &code, now)
                    .await?;
                report.refunds_failed += 1;
            }
        }
    }
    Ok(report)
}

// ---------------------------------------------------------------------------
// Public booking changes (retained `publicChangeQuote` /
// `confirmBookingChange` / `cancelPublicReservation`,
// `pms-booking-changes.ts:377-433,488-588`, `pms-booking.ts:824-831`).
//
// Guest authority is the retained management-link hash lookup
// (`authorizedBooking`): the presented token is bounded by
// `validate_presented_token`, hashed, and resolved through
// `read_access_token`; the history purchase guard stays a caller port
// exactly as at the payment-status call site, and the snapshot loads
// through the same locked read every sibling producer uses (the
// retained quote read is unlocked — the locked read is the sibling
// pattern, strictly stronger). The staff lane branches the same bodies
// inside `change_quote_with_authority` /
// `confirm_booking_change_with_authority` behind a proven
// `PmsStaffBookingAuthority` and the `staff_booking_change` dispatch;
// the guest lane still refuses any proposal carrying a staff stamp.
// Quoting reuses the settled trial helpers: the
// planner trial renders each item's `bookingQuote` on a trial snapshot
// whose originals are cancelled and whose earlier proposed rooms are
// assigned, exactly as retained. The caller owns the unit (including
// the retained revision purchase wrapper, caller-side like every
// sibling above); money capture binds through the capture-bound
// repository composition supplies, and the change mail queues through
// the same booking-mail port as settlement.
// ---------------------------------------------------------------------------

fn change_input() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PMS_CHANGE_INPUT",
        "Choose one available room with current dates and authorized rates",
    )
}

fn proposal_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PMS_PROPOSAL_INVALID",
        "Review a new proposal",
    )
}

/// Retained `signed(proposal, env)` (`adapters/pms-booking-changes.ts:19`).
fn sign_change_proposal(secret: &str, proposal_json: &str) -> String {
    let payload = b64url_encode(proposal_json.as_bytes());
    format!("{payload}.{}", sign_booking_change_value(secret, &payload))
}

/// Retained `read(token, env)`: exact two-piece split, constant-time
/// signature comparison under the `pms-change:` domain, then JSON parse.
fn read_change_proposal(token: &str, secret: &str) -> Result<Value, BusinessError> {
    let mut pieces = token.split('.');
    let (payload, signature) = match (pieces.next(), pieces.next()) {
        (Some(payload), Some(signature))
            if pieces.next().is_none() && !payload.is_empty() && !signature.is_empty() =>
        {
            (payload, signature)
        }
        _ => return Err(proposal_invalid()),
    };
    if !constant_time_eq(
        signature.as_bytes(),
        sign_booking_change_value(secret, payload).as_bytes(),
    ) {
        return Err(proposal_invalid());
    }
    let decoded = b64url_decode(payload)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(proposal_invalid)?;
    serde_json::from_str(&decoded).map_err(|_| proposal_invalid())
}

struct ChangeItemInput {
    stay_id: String,
    room: Option<Value>,
}

fn change_id_field(value: &Value) -> Result<String, BusinessError> {
    let text = value.as_str().ok_or_else(change_input)?;
    if text.is_empty() || text.chars().count() > 128 {
        return Err(change_input());
    }
    Ok(text.to_owned())
}

/// Retained `roomSelectionSchema` parse, rendered back in schema key
/// order (the order the signed proposal carries the room in), plus the
/// planner line it feeds.
fn parse_change_room(room: &Value) -> Result<(ReservationLineInput, Value), BusinessError> {
    let object = room.as_object().ok_or_else(change_input)?;
    let field = |key: &str| object.get(key).ok_or_else(change_input);
    let type_id = change_id_field(field("typeId")?)?;
    let rate_id = change_id_field(field("rateId")?)?;
    let arrival = field("arrival")
        .ok()
        .and_then(Value::as_str)
        .filter(|value| valid_date(value))
        .ok_or_else(change_input)?
        .to_owned();
    let departure = field("departure")
        .ok()
        .and_then(Value::as_str)
        .filter(|value| valid_date(value))
        .ok_or_else(change_input)?
        .to_owned();
    let adults = field("adults")
        .ok()
        .and_then(Value::as_i64)
        .filter(|value| (1..=50).contains(value))
        .ok_or_else(change_input)?;
    let child_ages: Vec<i64> = match object.get("childAges") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(values)) if values.len() <= 20 => values
            .iter()
            .map(|value| {
                value
                    .as_i64()
                    .filter(|age| (0..=17).contains(age))
                    .ok_or_else(change_input)
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(change_input()),
    };
    let quantity = match object.get("quantity") {
        None | Some(Value::Null) => 1,
        Some(value) => value
            .as_i64()
            .filter(|value| (1..=200).contains(value))
            .ok_or_else(change_input)?,
    };
    let line = ReservationLineInput {
        type_id: type_id.clone(),
        rate_id: rate_id.clone(),
        arrival: arrival.clone(),
        departure: departure.clone(),
        adults,
        child_ages: child_ages.clone(),
        quantity,
    };
    let mut rendered = serde_json::Map::new();
    rendered.insert("typeId".into(), Value::String(type_id));
    rendered.insert("rateId".into(), Value::String(rate_id));
    rendered.insert("arrival".into(), Value::String(arrival));
    rendered.insert("departure".into(), Value::String(departure));
    rendered.insert("adults".into(), Value::from(adults));
    rendered.insert(
        "childAges".into(),
        Value::Array(child_ages.iter().map(|age| Value::from(*age)).collect()),
    );
    rendered.insert("quantity".into(), Value::from(quantity));
    Ok((line, Value::Object(rendered)))
}

/// Retained `publicChangeQuote` input parse: 1..=20 `{stayId, room?}`
/// items with distinct stays.
fn parse_change_items(raw: &Value) -> Result<Vec<ChangeItemInput>, BusinessError> {
    let items = raw
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(change_input)?;
    if items.is_empty() || items.len() > 20 {
        return Err(change_input());
    }
    let mut parsed = Vec::with_capacity(items.len());
    for item in items {
        let object = item.as_object().ok_or_else(change_input)?;
        let stay_id = change_id_field(object.get("stayId").ok_or_else(change_input)?)?;
        let room = match object.get("room") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.clone()),
        };
        parsed.push(ChangeItemInput { stay_id, room });
    }
    if parsed
        .iter()
        .map(|item| item.stay_id.as_str())
        .collect::<std::collections::HashSet<_>>()
        .len()
        != parsed.len()
    {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "PMS_DUPLICATE_ROOM",
            "Choose each room once",
        ));
    }
    Ok(parsed)
}

/// Retained earliest proposed arrival: today in the property timezone
/// (`Intl.DateTimeFormat('en-CA', {timeZone})` at quote time).
fn change_today(config: &Value, now: i64) -> Result<String, BusinessError> {
    let timezone = config
        .get("timezone")
        .and_then(Value::as_str)
        .ok_or_else(record_invalid)?;
    let zone = jiff::tz::TimeZone::get(timezone).map_err(|_| record_invalid())?;
    let stamp = jiff::Timestamp::from_millisecond(now).map_err(|_| record_invalid())?;
    Ok(stamp.to_zoned(zone).date().to_string())
}

/// Proven staff authority for one booking change (retained
/// `StaffAuthority`, `application/pms-booking-changes.ts:303-308`).
/// Composition has already required `pms.reservations` (and
/// `pms.approve` when `override_flag`) on its authorizer unit; this
/// struct carries only transport facts plus that proof's scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsStaffBookingAuthority {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
    pub reservation_id: String,
    pub reason: String,
    pub override_flag: bool,
}

/// Result of the staff booking-change dispatch: a signed quote or an
/// applied/pending confirm, mirroring the guest response shapes.
#[derive(Clone, Debug, PartialEq)]
pub enum StaffBookingChangeOutcome {
    Quote(PublicChangeQuoteResponse),
    Confirm(Box<PublicBookingResponse>),
}

/// Retained `authorizedBooking` for the guest lane: bounded presented
/// token, hash lookup, history guard, then the locked snapshot.
async fn authorize_change_booking<R, G>(
    repository: &mut R,
    guard: &G,
    token: &str,
    now: i64,
) -> Result<(PmsPublicBookingSnapshot, String), R::Error>
where
    R: PmsPublicBookingRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    validate_presented_token(token).map_err(R::Error::from)?;
    let hash = booking_token_hash(token);
    let reference = repository
        .read_access_token(&hash, now)
        .await?
        .ok_or_else(|| R::Error::from(link_expired()))?;
    guard.require_history(&reference.property_id).await?;
    let snapshot = repository
        .load_locked_snapshot(&reference.property_id)
        .await?;
    if snapshot.property.id != reference.property_id {
        return Err(not_found().into());
    }
    Ok((snapshot, reference.reservation_id))
}

/// Retained `bookingAuthority` staff lane (`pms-booking-changes.ts:349-365`
/// minus the composition-bound permission and module gates): beta /
/// department / short-reason refusals fire before any read; the property
/// resolves from the reservation record, then company/branch scope reads
/// as not-found (never a scope oracle).
async fn authorize_staff_change<R, G>(
    repository: &mut R,
    guard: &G,
    authority: &PmsStaffBookingAuthority,
) -> Result<PmsPublicBookingSnapshot, R::Error>
where
    R: PmsPublicBookingRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    if authority.beta
        || authority
            .department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        || ecma_trim(&authority.reason).chars().count() < 3
    {
        return Err(R::Error::from(BusinessError::new(
            FailureKind::InvalidInput,
            "PMS_REVISION_REASON",
            "Use an authorized hotel workspace and enter a change reason",
        )));
    }
    let property_id = repository
        .property_id_for_reservation(&authority.reservation_id)
        .await?;
    guard.require_history(&property_id).await?;
    let snapshot = repository.load_locked_snapshot(&property_id).await?;
    let branch_blocked = authority
        .branch_id
        .as_deref()
        .is_some_and(|branch| !branch.is_empty() && branch != snapshot.property.branch_id);
    if snapshot.property.id != property_id
        || snapshot.property.company_id != authority.company_id
        || branch_blocked
        || !snapshot
            .records
            .iter()
            .any(|record| record.kind == "reservation" && record.id == authority.reservation_id)
    {
        return Err(R::Error::from(not_found()));
    }
    Ok(snapshot)
}

/// Assign one proposed room onto a trial stay, exactly as retained:
/// merge the selection, mark reserved, drop `roomTypePeriods`, stamp
/// the quoted nightly prices.
fn assign_trial_room(records: &mut [PmsRecord], stay_id: &str, room: &Value, nights: &[Value]) {
    if let Ok(stay) = settle_record_mut(records, "stay", stay_id) {
        if let Some(room_object) = room.as_object() {
            for (field, value) in room_object {
                stay.data[field] = value.clone();
            }
        }
        stay.data["state"] = serde_json::json!("reserved");
        if let Some(data) = stay.data.as_object_mut() {
            data.remove("roomTypePeriods");
        }
        stay.data["prices"] = Value::Array(nights.to_vec());
    }
}

/// Issue one signed guest change/cancel proposal (`publicChangeQuote`
/// guest lane, retained `pms-booking-changes.ts:377-433`). `kind` is
/// `"change"` or `"cancel"` (the route's change-quote / cancel-quote
/// actions); `raw` is the retained `{items:[{stayId, room?}]}` body.
/// Nothing is persisted: the caller owns the (read-only in TS) unit.
pub async fn public_change_quote<R, G>(
    repository: &mut R,
    guard: &G,
    config: &PmsBookingMailConfig,
    token: &str,
    kind: &str,
    raw: &Value,
    now: i64,
) -> Result<PublicChangeQuoteResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    change_quote_with_authority(repository, guard, config, None, Some(token), kind, raw, now).await
}

/// Issue one signed staff change/cancel proposal (retained staff lane,
/// `pms-booking-changes.ts:377-433` with `staff`): authority-scoped
/// snapshot, override eligibility, business-date earliest arrival with
/// no public-rate gate, manual advance funding captured per item, and
/// the staff stamp signed into the proposal.
pub async fn staff_change_quote<R, G>(
    repository: &mut R,
    guard: &G,
    config: &PmsBookingMailConfig,
    authority: &PmsStaffBookingAuthority,
    kind: &str,
    raw: &Value,
    now: i64,
) -> Result<PublicChangeQuoteResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    change_quote_with_authority(
        repository,
        guard,
        config,
        Some(authority),
        None,
        kind,
        raw,
        now,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn change_quote_with_authority<R, G>(
    repository: &mut R,
    guard: &G,
    config: &PmsBookingMailConfig,
    authority: Option<&PmsStaffBookingAuthority>,
    token: Option<&str>,
    kind: &str,
    raw: &Value,
    now: i64,
) -> Result<PublicChangeQuoteResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    let invalid = || R::Error::from(record_invalid());
    let change = match kind {
        "change" => true,
        "cancel" => false,
        _ => return Err(invalid()),
    };
    let items_in = parse_change_items(raw).map_err(R::Error::from)?;
    let (snapshot, reservation_id) = match authority {
        Some(staff) => (
            authorize_staff_change(repository, guard, staff).await?,
            staff.reservation_id.clone(),
        ),
        None => authorize_change_booking(repository, guard, token.unwrap_or_default(), now).await?,
    };
    let property = snapshot.property.clone();
    let config_value: Value = serde_json::from_str(&property.config_json).map_err(|_| invalid())?;
    let mut trial = snapshot.records.clone();
    for item in &items_in {
        settle_change_eligible(
            &snapshot.records,
            &property.state,
            &item.stay_id,
            now,
            change,
            authority.map(|staff| staff.override_flag).unwrap_or(false),
        )
        .map_err(R::Error::from)?;
        let stay =
            settle_record_ref(&snapshot.records, "stay", &item.stay_id).map_err(R::Error::from)?;
        if stay.data.get("reservationId").and_then(Value::as_str) != Some(reservation_id.as_str()) {
            return Err(R::Error::from(BusinessError::new(
                FailureKind::NotFound,
                "PMS_STAY_NOT_FOUND",
                "Room does not belong to this booking",
            )));
        }
        let trial_stay =
            settle_record_mut(&mut trial, "stay", &item.stay_id).map_err(R::Error::from)?;
        trial_stay.data["state"] = serde_json::json!("cancelled");
    }
    let reservation = settle_record_ref(&snapshot.records, "reservation", &reservation_id)
        .map_err(R::Error::from)?
        .clone();
    let mut cutover: Option<CutoverFacts> = None;
    let mut proposal_items: Vec<Value> = Vec::with_capacity(items_in.len());
    let mut total_due_now: i64 = 0;
    let mut total_refund: i64 = 0;
    let mut total_fee: i64 = 0;
    for item in &items_in {
        let stay =
            settle_record_ref(&snapshot.records, "stay", &item.stay_id).map_err(R::Error::from)?;
        let mut old_total: i64 = 0;
        for price in stay
            .data
            .get("prices")
            .and_then(Value::as_array)
            .ok_or_else(invalid)?
        {
            old_total = old_total
                .checked_add(
                    price
                        .get("total")
                        .and_then(Value::as_i64)
                        .ok_or_else(invalid)?,
                )
                .ok_or_else(invalid)?;
        }
        let sources = repository.read_online_refund_sources(&item.stay_id).await?;
        let mut retained: i64 = 0;
        for source in &sources {
            retained = retained
                .checked_add(source.amount_minor - source.refunded)
                .ok_or_else(invalid)?;
        }
        let mut quote: Option<Value> = None;
        let mut room_value: Option<Value> = None;
        if change {
            let room_raw = item
                .room
                .as_ref()
                .ok_or_else(|| R::Error::from(change_input()))?;
            let (line, rendered_room) = parse_change_room(room_raw).map_err(R::Error::from)?;
            // Staff lane: earliest is the business date and the
            // published-public-rate gate is skipped (TS `:398-401`).
            let authorized = authority.is_some() || {
                let rate = settle_record_ref(&snapshot.records, "rate", &line.rate_id)
                    .map_err(R::Error::from)?;
                config_value
                    .get("booking")
                    .and_then(|booking| booking.get("rateIds"))
                    .and_then(Value::as_array)
                    .is_some_and(|ids| {
                        ids.iter()
                            .any(|id| id.as_str() == Some(line.rate_id.as_str()))
                    })
                    && rate.data.get("market").and_then(Value::as_str) == Some("public")
            };
            let earliest = match authority {
                Some(_) => property.business_date.clone(),
                None => change_today(&config_value, now).map_err(R::Error::from)?,
            };
            if line.quantity != 1 || line.arrival < earliest || !authorized {
                return Err(R::Error::from(change_input()));
            }
            if cutover.is_none() {
                cutover = Some(
                    project_cutover_facts(&property, &property.company_id)
                        .map_err(R::Error::from)?
                        .ok_or_else(|| R::Error::from(not_found()))?,
                );
            }
            let rendered_quote = trial_quote(
                &property,
                cutover.as_ref().ok_or_else(invalid)?,
                &trial,
                &[line],
                now,
                &format!("public-change-quote:{}", item.stay_id),
            )
            .map_err(R::Error::from)?;
            let nights = rendered_quote
                .get("lines")
                .and_then(Value::as_array)
                .and_then(|lines| lines.first())
                .and_then(|first| first.get("nights"))
                .and_then(Value::as_array)
                .ok_or_else(invalid)?
                .clone();
            assign_trial_room(&mut trial, &item.stay_id, &rendered_room, &nights);
            room_value = Some(rendered_room);
            quote = Some(rendered_quote);
        }
        let accepted_policy = stay
            .data
            .get("bookingPolicy")
            .filter(|value| !value.is_null())
            .or_else(|| reservation.data.get("bookingPolicy"))
            .filter(|value| !value.is_null());
        let fee: i64 = if change {
            0
        } else {
            let percent = accepted_policy
                .and_then(|policy| policy.get("collection"))
                .and_then(|collection| collection.get("cancellationFeePercent"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if percent < 0 {
                return Err(invalid());
            }
            i64::try_from((i128::from(old_total) * i128::from(percent) + 99) / 100)
                .map_err(|_| invalid())?
        };
        if fee != 0
            && !config_value
                .get("bookingFees")
                .and_then(|fees| fees.get("approvedBy"))
                .and_then(Value::as_str)
                .is_some_and(|value| !value.is_empty())
        {
            return Err(R::Error::from(BusinessError::new(
                FailureKind::Conflict,
                "PMS_FEE_ACCOUNT_REQUIRED",
                "Contact the hotel to complete cancellation accounting setup",
            )));
        }
        let quote_total = quote
            .as_ref()
            .and_then(|value| value.get("total"))
            .and_then(Value::as_i64);
        let quote_due_now = quote
            .as_ref()
            .and_then(|value| value.get("dueNow"))
            .and_then(Value::as_i64);
        let target = quote_due_now.unwrap_or(fee);
        let new_total = quote_total.unwrap_or(fee);
        // Staff lane only (TS `:411-423`): capture the manual advance
        // sources left after the online receipt sources, refuse shared
        // guest-account routing and mixed manual/online refunds, then
        // split the target between manual and online legs.
        let mut manual_funding: Option<Value> = None;
        let mut manual_total: i64 = 0;
        let mut manual_refund: i64 = 0;
        if authority.is_some() {
            let guest_account_id = stay
                .data
                .get("guestAccountId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            let online_ids: Vec<String> = sources
                .iter()
                .map(|source| source.entry_id.clone())
                .collect();
            let funding: Vec<(String, i64)> =
                available_advance_sources(&snapshot.records, guest_account_id)
                    .into_iter()
                    .filter(|(entry_id, _)| !online_ids.contains(entry_id))
                    .collect();
            for (_, amount) in &funding {
                manual_total = manual_total.checked_add(*amount).ok_or_else(invalid)?;
            }
            if manual_total > 0
                && snapshot
                    .records
                    .iter()
                    .filter(|record| {
                        record.kind == "stay"
                            && settle_data_str(&record.data, "guestAccountId") == guest_account_id
                            && matches!(
                                settle_data_str(&record.data, "state"),
                                "reserved" | "in_house"
                            )
                    })
                    .count()
                    > 1
            {
                return Err(R::Error::from(BusinessError::new(
                    FailureKind::Conflict,
                    "PMS_GUEST_ACCOUNT_ROUTING_REQUIRED",
                    "Review the manual advance on the shared Guest Account before changing this room",
                )));
            }
            manual_refund = (manual_total - new_total).max(0);
            if manual_refund > 0 && retained > 0 {
                return Err(R::Error::from(BusinessError::new(
                    FailureKind::Conflict,
                    "PMS_REFUND_FUNDING_CHANGED",
                    "Review mixed manual and online refund sources in the Guest Account first",
                )));
            }
            manual_funding = Some(Value::Array(
                funding
                    .iter()
                    .map(|(entry_id, amount)| {
                        serde_json::json!({"entryId": entry_id, "amount": amount})
                    })
                    .collect(),
            ));
        }
        let online_target = if authority.is_some() {
            (target - manual_total.min(new_total)).max(0)
        } else {
            target.max(0)
        };
        let due_at_hotel = if authority.is_some() {
            if change {
                (new_total - manual_total.min(new_total) - online_target).max(0)
            } else {
                (fee - retained - manual_total).max(0)
            }
        } else if change {
            (new_total - online_target.min(new_total)).max(0)
        } else {
            (fee - retained).max(0)
        };
        let due_now = if change {
            (online_target - retained).max(0)
        } else {
            0
        };
        let refund = (retained - online_target).max(0) + manual_refund;
        total_due_now = total_due_now.checked_add(due_now).ok_or_else(invalid)?;
        total_refund = total_refund.checked_add(refund).ok_or_else(invalid)?;
        total_fee = total_fee.checked_add(fee).ok_or_else(invalid)?;
        let mut object = serde_json::Map::new();
        object.insert("stayId".into(), Value::String(item.stay_id.clone()));
        if let Some(room) = room_value {
            object.insert("room".into(), room);
        }
        if let Some(value) = quote {
            object.insert("quote".into(), value);
        }
        object.insert("oldTotal".into(), Value::from(old_total));
        object.insert("newTotal".into(), Value::from(new_total));
        object.insert("fee".into(), Value::from(fee));
        object.insert("dueAtHotel".into(), Value::from(due_at_hotel));
        object.insert("dueNow".into(), Value::from(due_now));
        object.insert("refund".into(), Value::from(refund));
        if let Some(funding) = manual_funding {
            object.insert("manualFunding".into(), funding);
            object.insert("manualRefund".into(), Value::from(manual_refund));
        }
        proposal_items.push(Value::Object(object));
    }
    let mut proposal = serde_json::Map::new();
    proposal.insert("reservationId".into(), Value::String(reservation_id));
    proposal.insert("version".into(), Value::from(reservation.version));
    proposal.insert("kind".into(), Value::String(kind.to_owned()));
    proposal.insert("items".into(), Value::Array(proposal_items));
    proposal.insert(
        "expiresAt".into(),
        Value::from(now.saturating_add(PUBLIC_BOOKING_QUOTE_TTL_MS)),
    );
    proposal.insert("dueNow".into(), Value::from(total_due_now));
    proposal.insert("refund".into(), Value::from(total_refund));
    proposal.insert("fee".into(), Value::from(total_fee));
    if let Some(staff) = authority {
        proposal.insert(
            "staff".into(),
            serde_json::json!({
                "userId": staff.user_id,
                "reason": ecma_trim(&staff.reason),
                "override": staff.override_flag,
            }),
        );
    }
    let proposal = Value::Object(proposal);
    let token = sign_change_proposal(&config.secret, &proposal.to_string());
    Ok(PublicChangeQuoteResponse { proposal, token })
}

/// Retained `stayGroupBlock` (`pms-inventory-domain.ts:24-30`): the
/// active group block that picked this stay for one night, as already
/// ported beside its allowance caller in settlement.
fn change_group_block_id(
    records: &[PmsRecord],
    stay_id: &str,
    type_id: &str,
    date: &str,
    business_date: &str,
    as_of: i64,
) -> Option<String> {
    records
        .iter()
        .find(|record| {
            record.kind == "block"
                && settle_data_str(&record.data, "kind") == "group"
                && settle_data_str(&record.data, "state") == "active"
                && record
                    .data
                    .get("pickedStayIds")
                    .and_then(Value::as_array)
                    .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(stay_id)))
                && settle_data_str(&record.data, "typeId") == type_id
                && settle_data_str(&record.data, "from") <= date
                && date < settle_data_str(&record.data, "to")
                && settle_data_str(&record.data, "releaseDate") > business_date
                && settle_expiry(&record.data, "expiresAt").is_none_or(|expiry| expiry > as_of)
        })
        .map(|record| record.id.clone())
}

/// Confirm one signed guest proposal (`confirmBookingChange` guest
/// lane, retained `pms-booking-changes.ts:488-588`). A zero due-now
/// applies inline (records, capture, change mail); a positive due-now
/// inserts the `pms_w003` row plus hold blocks and the `pms_w004`
/// attempt, then returns the retained checkout shape. Replays under
/// the same idempotency key return the prior checkout or summary.
#[allow(clippy::too_many_arguments)]
pub async fn confirm_booking_change<R, S, T, C, G>(
    repository: &mut R,
    stripe: &S,
    reader: &T,
    cipher: &C,
    guard: &G,
    config: &PmsBookingMailConfig,
    slug: &str,
    token: &str,
    proposal_token: &str,
    key: &str,
    expected_kind: Option<&str>,
    now: i64,
) -> Result<PublicBookingResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripe + ?Sized,
    T: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    confirm_booking_change_with_authority(
        repository,
        stripe,
        reader,
        cipher,
        guard,
        config,
        slug,
        Some(token),
        None,
        proposal_token,
        key,
        expected_kind,
        now,
    )
    .await
}

/// Confirm one signed staff proposal (retained staff lane,
/// `pms-booking-changes.ts:488-588` with `staff`): the proposal must
/// carry the same staff user, trimmed reason and override flag as the
/// proven authority, then the guest body applies unchanged (inline
/// `settle_apply_booking_change` refund reserve at zero due-now).
#[allow(clippy::too_many_arguments)]
pub async fn staff_change_confirm<R, S, T, C, G>(
    repository: &mut R,
    stripe: &S,
    reader: &T,
    cipher: &C,
    guard: &G,
    config: &PmsBookingMailConfig,
    authority: &PmsStaffBookingAuthority,
    slug: &str,
    proposal_token: &str,
    key: &str,
    expected_kind: Option<&str>,
    now: i64,
) -> Result<PublicBookingResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripe + ?Sized,
    T: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    confirm_booking_change_with_authority(
        repository,
        stripe,
        reader,
        cipher,
        guard,
        config,
        slug,
        None,
        Some(authority),
        proposal_token,
        key,
        expected_kind,
        now,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn confirm_booking_change_with_authority<R, S, T, C, G>(
    repository: &mut R,
    stripe: &S,
    reader: &T,
    cipher: &C,
    guard: &G,
    config: &PmsBookingMailConfig,
    slug: &str,
    token: Option<&str>,
    staff: Option<&PmsStaffBookingAuthority>,
    proposal_token: &str,
    key: &str,
    expected_kind: Option<&str>,
    now: i64,
) -> Result<PublicBookingResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripe + ?Sized,
    T: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    let invalid = || R::Error::from(record_invalid());
    if !valid_uuid(key) {
        return Err(public_invalid().into());
    }
    let proposal = read_change_proposal(proposal_token, &config.secret).map_err(R::Error::from)?;
    let digest = booking_token_hash(proposal_token);
    let kind = proposal
        .get("kind")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "change" | "cancel"))
        .ok_or_else(proposal_invalid)
        .map_err(R::Error::from)?;
    let change = kind == "change";
    if expected_kind.is_some_and(|expected| expected != kind) {
        return Err(R::Error::from(BusinessError::new(
            FailureKind::InvalidInput,
            "PMS_PROPOSAL_KIND",
            "Review the selected booking action",
        )));
    }
    // Guest lane keeps its verbatim refusal; the staff lane instead
    // requires the signed stamp to match the proven authority exactly
    // (TS `:493`), before any repository read.
    let authority_refused = match staff {
        None => proposal.get("staff").is_some_and(|value| !value.is_null()),
        Some(authority) => !proposal
            .get("staff")
            .filter(|value| !value.is_null())
            .is_some_and(|stamp| {
                stamp.get("userId").and_then(Value::as_str) == Some(authority.user_id.as_str())
                    && stamp.get("reason").and_then(Value::as_str)
                        == Some(ecma_trim(&authority.reason))
                    && stamp.get("override").and_then(Value::as_bool)
                        == Some(authority.override_flag)
            }),
    };
    if authority_refused {
        return Err(R::Error::from(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_PROPOSAL_AUTHORITY",
            "Review the proposal using the same authorized person",
        )));
    }
    let (snapshot, reservation_id) = match staff {
        Some(authority) => (
            authorize_staff_change(repository, guard, authority).await?,
            authority.reservation_id.clone(),
        ),
        None => authorize_change_booking(repository, guard, token.unwrap_or_default(), now).await?,
    };
    repository.write_context().await?;
    let proposal_reservation = proposal
        .get("reservationId")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    if reservation_id != proposal_reservation {
        return Err(R::Error::from(BusinessError::new(
            FailureKind::NotFound,
            "PMS_PROPOSAL_INVALID",
            "Proposal belongs to another booking",
        )));
    }
    if let Some(prior) = repository
        .read_booking_change_by_key(key, &reservation_id)
        .await?
    {
        if prior.request_hash != digest {
            return Err(R::Error::from(BusinessError::new(
                FailureKind::Conflict,
                "PMS_KEY_REUSED",
                "Use a new request key",
            )));
        }
        let attempt_id = if prior.state == "payment_pending" {
            repository.read_change_payment_id(key).await?
        } else {
            None
        };
        if let Some(attempt_id) = attempt_id {
            return booking_checkout(BookingCheckout {
                repository,
                stripe,
                reader,
                cipher,
                guard,
                config,
                attempt_id: &attempt_id,
                management_token: None,
                now,
            })
            .await;
        }
        let summary =
            booking_management_summary(repository, &snapshot.property.id, &reservation_id, now)
                .await?;
        return Ok(PublicBookingResponse {
            summary,
            management_token: None,
            attempt_token: None,
            checkout_url: None,
            expires_at: None,
        });
    }
    let expires_at = proposal
        .get("expiresAt")
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    let proposal_version = proposal
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    let reservation_version = settle_record_ref(&snapshot.records, "reservation", &reservation_id)
        .map_err(R::Error::from)?
        .version;
    if expires_at <= now || reservation_version != proposal_version {
        return Err(R::Error::from(BusinessError::new(
            FailureKind::Conflict,
            "PMS_PROPOSAL_STALE",
            "Booking or quote changed. Review a new proposal",
        )));
    }
    if repository
        .read_pending_booking_change(&reservation_id, now)
        .await?
        .is_some()
    {
        return Err(R::Error::from(BusinessError::new(
            FailureKind::Conflict,
            "PMS_CHANGE_PENDING",
            "Complete the pending change first",
        )));
    }
    repository
        .expire_pending_booking_changes(&reservation_id, now)
        .await?;
    let property = snapshot.property.clone();
    let config_value: Value = serde_json::from_str(&property.config_json).map_err(|_| invalid())?;
    let items = proposal
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?
        .clone();
    for item in &items {
        let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
        settle_change_eligible(
            &snapshot.records,
            &property.state,
            stay_id,
            now,
            change,
            staff
                .map(|authority| authority.override_flag)
                .unwrap_or(false),
        )
        .map_err(R::Error::from)?;
    }
    settle_assert_manual_funding(repository, &snapshot.records, &proposal).await?;
    if change {
        let cutover = project_cutover_facts(&property, &property.company_id)
            .map_err(R::Error::from)?
            .ok_or_else(|| R::Error::from(not_found()))?;
        let mut trial = snapshot.records.clone();
        for item in &items {
            let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
            let trial_stay =
                settle_record_mut(&mut trial, "stay", stay_id).map_err(R::Error::from)?;
            trial_stay.data["state"] = serde_json::json!("cancelled");
        }
        for item in &items {
            let Some(room) = item.get("room").filter(|value| !value.is_null()) else {
                continue;
            };
            let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
            let (line, rendered_room) = parse_change_room(room).map_err(R::Error::from)?;
            let fresh = trial_quote(
                &property,
                &cutover,
                &trial,
                &[line],
                now,
                &format!("public-change-confirm:{stay_id}"),
            )
            .map_err(R::Error::from)?;
            let quoted = item.get("quote").ok_or_else(invalid)?;
            if fresh != *quoted {
                return Err(R::Error::from(BusinessError::new(
                    FailureKind::Conflict,
                    "PMS_QUOTE_CHANGED",
                    "Price or terms changed. Review again",
                )));
            }
            let nights = fresh
                .get("lines")
                .and_then(Value::as_array)
                .and_then(|lines| lines.first())
                .and_then(|first| first.get("nights"))
                .and_then(Value::as_array)
                .ok_or_else(invalid)?
                .clone();
            assign_trial_room(&mut trial, stay_id, &rendered_room, &nights);
        }
    }
    let initial = snapshot.records.clone();
    let mut records = snapshot.records.clone();
    let attempt_expires_at = now.saturating_add(PUBLIC_BOOKING_ATTEMPT_TTL_MS);
    let due_now = proposal
        .get("dueNow")
        .and_then(Value::as_i64)
        .ok_or_else(invalid)?;
    repository
        .insert_booking_change(&PmsPublicBookingChangeInsert {
            id: key.to_owned(),
            property_id: property.id.clone(),
            reservation_id: reservation_id.clone(),
            request_hash: digest,
            reservation_version: proposal_version,
            proposal_json: proposal.to_string(),
            state: if due_now != 0 {
                "payment_pending"
            } else {
                "applied"
            }
            .to_owned(),
            expires_at: attempt_expires_at,
            created_at: now,
        })
        .await?;
    if due_now == 0 {
        settle_apply_booking_change(
            repository,
            BookingChangeApply {
                records: &mut records,
                config: &config_value,
                property: &property,
                proposal: &proposal,
                id_seed: key,
                now,
                accepted_at: now,
            },
        )
        .await?;
        persist_settlement(
            repository,
            &property,
            &config_value,
            &initial,
            &records,
            now,
        )
        .await?;
        queue_booking_mail(
            repository,
            cipher,
            config,
            &property.id,
            &reservation_id,
            slug,
            if change {
                PmsBookingMailKind::Change
            } else {
                PmsBookingMailKind::Cancellation
            },
            &public_booking_id(key, "token"),
            &public_booking_id(key, "mail"),
            now,
        )
        .await?;
        let summary =
            booking_management_summary(repository, &property.id, &reservation_id, now).await?;
        return Ok(PublicBookingResponse {
            summary,
            management_token: None,
            attempt_token: None,
            checkout_url: None,
            expires_at: None,
        });
    }
    let connection = repository.read_pos_connection(&property.company_id).await?;
    let usable = connection.as_ref().is_some_and(|c| {
        (c.card_enabled || c.promptpay_enabled) && !(c.livemode && !stripe.live_enabled())
    });
    let approved = config_value
        .get("onlineAccounting")
        .and_then(|value| value.get("approvedBy"))
        .and_then(Value::as_str)
        .is_some_and(|value| !value.is_empty());
    if !usable || !approved {
        return Err(R::Error::from(BusinessError::new(
            FailureKind::Conflict,
            "PMS_PAYMENT_UNAVAILABLE",
            "Online payment is unavailable",
        )));
    }
    let connection = connection.ok_or_else(invalid)?;
    let mut delta: BTreeMap<String, i64> = BTreeMap::new();
    let mut claims: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for item in &items {
        let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
        let old = settle_record_ref(&snapshot.records, "stay", stay_id).map_err(R::Error::from)?;
        let old_type = settle_data_str(&old.data, "typeId").to_owned();
        for date in settle_dates(
            settle_data_str(&old.data, "arrival"),
            settle_data_str(&old.data, "departure"),
        )
        .map_err(R::Error::from)?
        {
            *delta.entry(format!("{old_type}|{date}")).or_insert(0) -= 1;
        }
        if let Some(room) = item.get("room").filter(|value| !value.is_null()) {
            let room_type = room
                .get("typeId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            for date in settle_dates(
                settle_data_str(room, "arrival"),
                settle_data_str(room, "departure"),
            )
            .map_err(R::Error::from)?
            {
                *delta.entry(format!("{room_type}|{date}")).or_insert(0) += 1;
                if let Some(block_id) = change_group_block_id(
                    &snapshot.records,
                    stay_id,
                    &room_type,
                    &date,
                    &property.business_date,
                    now,
                ) {
                    claims
                        .entry(format!("{room_type}|{date}"))
                        .or_default()
                        .push(serde_json::json!({"blockId": block_id, "stayId": stay_id}));
                }
            }
        }
    }
    for name in delta.keys().cloned().collect::<Vec<_>>() {
        let quantity = delta.get(&name).copied().unwrap_or(0).max(0);
        let night_claims = claims.get(&name).cloned().unwrap_or_default();
        if quantity == 0 && night_claims.is_empty() {
            continue;
        }
        let (type_id, date) = name.split_once('|').ok_or_else(invalid)?;
        let to = date_from_ordinal(date_ordinal(date).ok_or_else(record_invalid)? + 1);
        records.push(PmsRecord {
            id: public_booking_id(key, &format!("hold-{type_id}-{date}")),
            kind: "block".to_owned(),
            version: 1,
            updated_at: now,
            data: serde_json::json!({
                "name": "Pending guest change",
                "typeId": type_id,
                "roomId": "",
                "from": date,
                "to": to,
                "quantity": if quantity == 0 { 1 } else { quantity },
                "quotaOnly": quantity == 0,
                "groupPickupClaims": night_claims,
                "releaseDate": date_from_ordinal(
                    date_ordinal(&property.business_date).ok_or_else(record_invalid)? + 366
                ),
                "kind": "group",
                "state": "active",
                "pickedStayIds": [],
                "bookingChangeId": key,
                "expiresAt": attempt_expires_at,
            }),
        });
        if settle_available_on(&records, type_id, date, &property.business_date, now) < 0 {
            return Err(R::Error::from(BusinessError::new(
                FailureKind::Conflict,
                "PMS_SOLD_OUT",
                "The additional room capacity is unavailable",
            )));
        }
    }
    let attempt_id = public_booking_id(key, "attempt");
    let mut allocations: Vec<Value> = Vec::new();
    for item in &items {
        let amount = item.get("dueNow").and_then(Value::as_i64).unwrap_or(0);
        if amount > 0 {
            let stay_id = change_proposal_stay_id(item).map_err(R::Error::from)?;
            let guest_account_id = settle_record_ref(&snapshot.records, "stay", stay_id)
                .map_err(R::Error::from)?
                .data
                .get("guestAccountId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            allocations.push(serde_json::json!({
                "stayId": stay_id,
                "guestAccountId": guest_account_id,
                "amount": amount,
            }));
        }
    }
    let settings = repository.read_pos_settings(&property.company_id).await?;
    let clearing = settings
        .as_ref()
        .and_then(|value| value.get("stripe"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            config_value
                .get("accounts")
                .and_then(|accounts| accounts.get("edc"))
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        });
    let mut methods: Vec<String> = Vec::new();
    if connection.card_enabled {
        methods.push("card".to_owned());
    }
    if connection.promptpay_enabled {
        methods.push("promptpay".to_owned());
    }
    repository
        .persist_snapshot(&property, &initial, &records, now)
        .await?;
    repository
        .insert_change_payment(&PmsPublicBookingChangePaymentInsert {
            attempt_id: attempt_id.clone(),
            property_id: property.id.clone(),
            reservation_id: reservation_id.clone(),
            company_id: property.company_id.clone(),
            holding_slug: slug.to_owned(),
            account_id: connection.account_id.clone(),
            livemode: connection.livemode,
            amount_minor: due_now,
            expires_at: attempt_expires_at,
            created_at: now,
            updated_at: now,
            allocation_json: serde_json::to_string(&allocations).map_err(|_| invalid())?,
            methods_json: serde_json::to_string(&methods).map_err(|_| invalid())?,
            clearing_account: clearing,
            proposal_id: key.to_owned(),
        })
        .await?;
    let currency_scale = project_cutover_facts(&property, &property.company_id)
        .map_err(R::Error::from)?
        .map(|facts| facts.currency_scale);
    repository
        .capture_money_quotes(
            &property.company_id,
            &[PmsMoneyQuote {
                source_type: "pms_booking_payment".to_owned(),
                source_id: attempt_id.clone(),
                amount_kind: "requested".to_owned(),
                transaction_date: property.business_date.clone(),
                currency: "THB".to_owned(),
                currency_scale,
                amount_units: due_now,
            }],
        )
        .await?;
    booking_checkout(BookingCheckout {
        repository,
        stripe,
        reader,
        cipher,
        guard,
        config,
        attempt_id: &attempt_id,
        management_token: None,
        now,
    })
    .await
}

/// Staff booking-change dispatch behind the composition mount
/// (`POST /api/v1/holdings/{holding_slug}/pms/booking-changes`): the
/// quote actions issue a signed staff proposal from the forwarded
/// `items` array, the confirm actions apply one signed proposal under
/// the proven authority. Any other action is unreachable through the
/// router allow-list and refuses as an invalid record here.
#[allow(clippy::too_many_arguments)]
pub async fn staff_booking_change<R, S, T, C, G>(
    repository: &mut R,
    stripe: &S,
    reader: &T,
    cipher: &C,
    guard: &G,
    config: &PmsBookingMailConfig,
    authority: &PmsStaffBookingAuthority,
    slug: &str,
    action: &str,
    items: Option<&Value>,
    proposal_token: Option<&str>,
    key: &str,
    now: i64,
) -> Result<StaffBookingChangeOutcome, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripe + ?Sized,
    T: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    let invalid = || R::Error::from(record_invalid());
    let (kind, confirm) = match action {
        "change-quote" => ("change", false),
        "cancel-quote" => ("cancel", false),
        "change-confirm" => ("change", true),
        "cancel-confirm" => ("cancel", true),
        _ => return Err(invalid()),
    };
    if confirm {
        let token = proposal_token
            .filter(|value| !value.is_empty())
            .ok_or_else(invalid)?;
        let confirmed = staff_change_confirm(
            repository,
            stripe,
            reader,
            cipher,
            guard,
            config,
            authority,
            slug,
            token,
            key,
            Some(kind),
            now,
        )
        .await?;
        Ok(StaffBookingChangeOutcome::Confirm(Box::new(confirmed)))
    } else {
        let items = items.ok_or_else(invalid)?;
        let raw = serde_json::json!({"items": items});
        let quoted =
            staff_change_quote(repository, guard, config, authority, kind, &raw, now).await?;
        Ok(StaffBookingChangeOutcome::Quote(quoted))
    }
}

/// Cancel every still-reserved room of the presented booking
/// (`cancelPublicReservation`, retained `pms-booking.ts:824-831`):
/// already-cancelled bookings return their summary untouched; otherwise
/// the cancel quote and inline confirm run over the same producers and
/// the fresh management summary returns. The confirm idempotency key
/// derives deterministically from the signed proposal token (the
/// retained engine mints a random UUID there; a retry after an applied
/// cancel short-circuits on the cancelled summary above).
#[allow(clippy::too_many_arguments)]
pub async fn cancel_public_reservation<R, S, T, C, G>(
    repository: &mut R,
    stripe: &S,
    reader: &T,
    cipher: &C,
    guard: &G,
    config: &PmsBookingMailConfig,
    slug: &str,
    token: &str,
    now: i64,
) -> Result<PublicBookingResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    S: PmsPublicBookingStripe + ?Sized,
    T: PmsPublicBookingStripeReader + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    let (snapshot, reservation_id) =
        authorize_change_booking(repository, guard, token, now).await?;
    let property_id = snapshot.property.id.clone();
    let summary =
        booking_management_summary(repository, &property_id, &reservation_id, now).await?;
    if summary.state == "cancelled" {
        return Ok(PublicBookingResponse {
            summary,
            management_token: None,
            attempt_token: None,
            checkout_url: None,
            expires_at: None,
        });
    }
    let items: Vec<Value> = summary
        .rooms
        .iter()
        .filter(|room| room.state == "reserved")
        .map(|room| serde_json::json!({"stayId": room.id}))
        .collect();
    let quoted = public_change_quote(
        repository,
        guard,
        config,
        token,
        "cancel",
        &serde_json::json!({"items": items}),
        now,
    )
    .await?;
    let key = public_booking_id(&booking_token_hash(&quoted.token), "cancel-confirm");
    confirm_booking_change(
        repository,
        stripe,
        reader,
        cipher,
        guard,
        config,
        slug,
        token,
        &quoted.token,
        &key,
        Some("cancel"),
        now,
    )
    .await?;
    let summary =
        booking_management_summary(repository, &property_id, &reservation_id, now).await?;
    Ok(PublicBookingResponse {
        summary,
        management_token: None,
        attempt_token: None,
        checkout_url: None,
        expires_at: None,
    })
}

/// Retained `bookingCatalog` (`pms-booking.ts:408-424`): every published
/// hotel rendered with only approved attachment publications.
pub async fn public_catalog<R>(repository: &mut R) -> Result<Vec<Value>, R::Error>
where
    R: PmsPublicBookingRepository,
{
    let catalog = repository.load_public_catalog().await?;
    let approved: std::collections::HashSet<&str> = catalog
        .approved_publications
        .iter()
        .map(String::as_str)
        .collect();
    let mut out = Vec::with_capacity(catalog.hotels.len());
    for row in &catalog.hotels {
        out.push(booking_catalog_hotel(row, &approved).map_err(R::Error::from)?);
    }
    Ok(out)
}

/// Retained `manageBooking` result: the summary plus purchase flags,
/// editable rates, refund briefs, documents, amount due at hotel and any
/// pending change attempt.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PmsManageBookingResponse {
    #[serde(flatten)]
    pub summary: PmsBookingSummary,
    pub purchases: PmsBookingPurchaseFlags,
    pub editable_rates: Vec<PmsManageRate>,
    pub refund_state: Option<String>,
    pub refunds: Vec<PmsManageRefundRow>,
    pub documents: Vec<PmsManageDocumentRow>,
    pub due_at_hotel: i64,
    pub pending_change: Option<PmsPendingChange>,
}

impl serde::Serialize for PmsBookingPurchaseFlags {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = ser.serialize_map(Some(3))?;
        map.serialize_entry("newWork", &self.new_work)?;
        map.serialize_entry("settleExisting", &self.settle_existing)?;
        map.serialize_entry("history", &self.history)?;
        map.end()
    }
}

impl serde::Serialize for PmsManageRefundRow {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = ser.serialize_map(Some(4))?;
        map.serialize_entry("id", &self.id)?;
        map.serialize_entry("amount_minor", &self.amount_minor)?;
        map.serialize_entry("state", &self.state)?;
        map.serialize_entry("reason", &self.reason)?;
        map.end()
    }
}

impl serde::Serialize for PmsManageDocumentRow {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = ser.serialize_map(Some(3))?;
        map.serialize_entry("id", &self.id)?;
        map.serialize_entry("kind", &self.kind)?;
        map.serialize_entry("created_at", &self.created_at)?;
        map.end()
    }
}

/// One editable public rate in the manage view.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PmsManageRate {
    pub id: String,
    pub type_id: String,
    pub name: String,
    pub room_name: String,
}

/// Pending change attempt exposed to the manage view.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PmsPendingChange {
    pub attempt_token: String,
    pub expires_at: i64,
}

/// Retained `manageBooking` (`pms-booking.ts:724-736`): authorize the
/// management link, then project summary, flags, editable rates, refund
/// briefs, documents, due amount and pending change over one unit.
pub async fn manage_booking<R, G>(
    repository: &mut R,
    guard: &G,
    config: &PmsBookingMailConfig,
    token: &str,
    now: i64,
) -> Result<PmsManageBookingResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    let reference = authorize_booking_link(repository, guard, token, now).await?;
    let facts = repository
        .load_mail_facts(&reference.property_id, &reference.reservation_id)
        .await?;
    let summary = booking_summary(&facts, now).map_err(R::Error::from)?;
    let refunds = repository
        .read_manage_refunds(&reference.reservation_id)
        .await?;
    let documents = repository
        .read_manage_documents(&reference.property_id, &reference.reservation_id)
        .await?;
    let pending = repository
        .read_pending_change_payment(&reference.reservation_id)
        .await?;
    let flags = repository.purchase_flags(&reference.property_id).await?;
    let editable_rates = if flags.new_work || flags.settle_existing {
        let config_value: Value =
            serde_json::from_str(&facts.property.config_json).map_err(|_| record_invalid())?;
        let published: Vec<String> = config_value
            .get("booking")
            .and_then(|b| b.get("rateIds"))
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let old_rates: std::collections::HashSet<&str> =
            summary.rooms.iter().map(|r| r.rate_id.as_str()).collect();
        let mut out = Vec::new();
        for rate in repository.read_manage_rates(&reference.property_id).await? {
            if rate.data.get("active").and_then(Value::as_bool) != Some(true)
                || rate.data.get("market").and_then(Value::as_str) != Some("public")
                || !published.contains(&rate.id)
                || !(flags.new_work || old_rates.contains(rate.id.as_str()))
            {
                continue;
            }
            let type_id = rate
                .data
                .get("typeId")
                .and_then(Value::as_str)
                .ok_or_else(record_invalid)
                .map_err(R::Error::from)?;
            let room = facts
                .room_types
                .iter()
                .find(|r| r.id == type_id)
                .ok_or_else(not_found)
                .map_err(R::Error::from)?;
            out.push(PmsManageRate {
                id: rate.id.clone(),
                type_id: type_id.to_owned(),
                name: rate
                    .data
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(record_invalid)
                    .map_err(R::Error::from)?
                    .to_owned(),
                room_name: room
                    .data
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(record_invalid)
                    .map_err(R::Error::from)?
                    .to_owned(),
            });
        }
        out
    } else {
        Vec::new()
    };
    let due_at_hotel = (summary.total - summary.posted_room_total + summary.guest_account_due
        - summary.advance)
        .max(0);
    Ok(PmsManageBookingResponse {
        refund_state: refunds.first().map(|r| r.state.clone()),
        summary,
        purchases: flags,
        editable_rates,
        refunds,
        documents,
        due_at_hotel,
        pending_change: pending.map(|p| PmsPendingChange {
            attempt_token: booking_link_token(&config.secret, PmsBookingLinkKind::Payment, &p.id),
            expires_at: p.expires_at,
        }),
    })
}

/// Retained `recoverBooking` result message (anti-enumeration: identical
/// whether or not the details matched).
pub const BOOKING_RECOVERY_MESSAGE: &str =
    "If these details match a booking, an access link will be emailed to you";

/// Retained `recoverBooking` (`pms-booking.ts:738-755`): on a number/email
/// match whose property still passes the history guard, queue one access
/// mail; every other outcome is silent. `token_id`/`email_id` are supplied
/// by composition (retained `randomUUID`).
#[allow(clippy::too_many_arguments)]
pub async fn recover_booking_access<R, G, C>(
    repository: &mut R,
    guard: &G,
    cipher: &C,
    config: &PmsBookingMailConfig,
    holding_slug: &str,
    number: &str,
    email: &str,
    token_id: &str,
    email_id: &str,
    now: i64,
) -> Result<String, R::Error>
where
    R: PmsPublicBookingRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
    C: PmsBookingMailCipher + ?Sized,
{
    let number = ecma_trim(number);
    if number.is_empty() || number.chars().count() > 100 {
        return Err(record_invalid().into());
    }
    let email = normalize_recovery_email(email).map_err(R::Error::from)?;
    if let Some(found) = repository
        .find_reservation_by_number_and_email(number, &email)
        .await?
        && guard.require_history(&found.property_id).await.is_ok() {
            queue_booking_mail(
                repository,
                cipher,
                config,
                &found.property_id,
                &found.reservation_id,
                holding_slug,
                PmsBookingMailKind::Access,
                token_id,
                email_id,
                now,
            )
            .await?;
        }
    Ok(BOOKING_RECOVERY_MESSAGE.to_owned())
}

/// One guest-document entry line.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PmsGuestDocumentEntry {
    pub date: String,
    pub description: String,
    pub net: i64,
    pub service: i64,
    pub tax: i64,
    pub total: i64,
}

/// Retained guest document download (`guest-document.ts`): the issued
/// snapshot projected to the download shape.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PmsGuestDocumentResponse {
    pub number: String,
    pub kind: String,
    pub issued_at: i64,
    pub date: String,
    pub hotel: String,
    pub currency: String,
    pub guest: String,
    pub guest_account: String,
    pub amount: i64,
    pub due_at_issue: i64,
    pub entries: Vec<PmsGuestDocumentEntry>,
}

fn guest_document_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_DOCUMENT_NOT_FOUND",
        "Document not found for this booking",
    )
}

/// Retained `guestBookingDocument`: authorize the management link, read
/// the issued document for this booking and project its snapshot.
pub async fn guest_booking_document<R, G>(
    repository: &mut R,
    guard: &G,
    token: &str,
    document_id: &str,
    now: i64,
) -> Result<PmsGuestDocumentResponse, R::Error>
where
    R: PmsPublicBookingRepository,
    G: PmsBookingPurchaseGuard + ?Sized,
{
    if document_id.is_empty() || document_id.chars().count() > 128 {
        return Err(record_invalid().into());
    }
    let reference = authorize_booking_link(repository, guard, token, now).await?;
    let row = repository
        .read_guest_document(
            document_id,
            &reference.property_id,
            &reference.reservation_id,
        )
        .await?
        .ok_or_else(|| R::Error::from(guest_document_not_found()))?;
    let snapshot: Value = serde_json::from_str(&row.snapshot_json).map_err(|_| record_invalid())?;
    let text = |path: &[&str]| -> Result<String, BusinessError> {
        let mut cur = &snapshot;
        for key in path {
            cur = cur.get(*key).ok_or_else(record_invalid)?;
        }
        cur.as_str().map(str::to_owned).ok_or_else(record_invalid)
    };
    let money = |path: &[&str]| -> Result<i64, BusinessError> {
        let mut cur = &snapshot;
        for key in path {
            cur = cur.get(*key).ok_or_else(record_invalid)?;
        }
        cur.as_i64().ok_or_else(record_invalid)
    };
    let mut entries = Vec::new();
    for entry in snapshot
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(record_invalid)
        .map_err(R::Error::from)?
    {
        let data = entry
            .get("data")
            .ok_or_else(record_invalid)
            .map_err(R::Error::from)?;
        let field = |key: &str| -> Result<String, BusinessError> {
            data.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(record_invalid)
        };
        let amount = |key: &str| -> Result<i64, BusinessError> {
            data.get(key)
                .and_then(Value::as_i64)
                .ok_or_else(record_invalid)
        };
        entries.push(PmsGuestDocumentEntry {
            date: field("date").map_err(R::Error::from)?,
            description: field("description").map_err(R::Error::from)?,
            net: amount("net").map_err(R::Error::from)?,
            service: amount("service").map_err(R::Error::from)?,
            tax: amount("tax").map_err(R::Error::from)?,
            total: amount("total").map_err(R::Error::from)?,
        });
    }
    let tail_start = document_id.len().saturating_sub(12);
    Ok(PmsGuestDocumentResponse {
        number: format!("PMS-{}", &document_id[tail_start..]),
        kind: row.kind.clone(),
        issued_at: row.created_at,
        date: text(&["businessDate"]).map_err(R::Error::from)?,
        hotel: text(&["property", "name"]).map_err(R::Error::from)?,
        currency: text(&["property", "currency"]).map_err(R::Error::from)?,
        guest: text(&["guest", "name"]).map_err(R::Error::from)?,
        guest_account: text(&["guestAccount", "name"]).map_err(R::Error::from)?,
        amount: money(&["amount"]).map_err(R::Error::from)?,
        due_at_issue: money(&["guestAccount", "due"]).map_err(R::Error::from)?,
        entries,
    })
}

/// Retained provider idempotency key for one queued mail.
pub fn booking_mail_idempotency_key(mail_id: &str) -> String {
    format!("pms-booking-{mail_id}")
}

/// Retained payload serialization helper used by the provider adapter contract.
pub fn booking_mail_body(payload: &PmsBookingMailPayload) -> Result<String, BusinessError> {
    serde_json::to_string(payload).map_err(|_| record_invalid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::booking::{PmsBookingDeliveryOutcome, delivery_retry_outcome};
    use crate::domain::booking::{PmsBookingEmailClaim, PmsBookingSummary};
    use crate::domain::room_board::{PmsPropertyRow, PmsRecord};
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::{Value, json};
    use std::collections::VecDeque;

    #[derive(Default)]
    struct FakeRepository {
        facts: Option<PmsBookingMailFacts>,
        tokens: Vec<PmsBookingTokenRow>,
        emails: Vec<PmsBookingEmailRow>,
        claims: VecDeque<PmsBookingEmailClaim>,
        sent: Vec<String>,
        retries: Vec<(String, String, i64)>,
        blocked: Vec<(String, String, i64)>,
        renewed: Vec<(String, i64)>,
        pruned: Vec<i64>,
        bumps: Vec<(String, i64)>,
        buckets: BTreeMap<i64, i64>,
        access: Option<PmsBookingTokenRef>,
        access_hash: Option<String>,
        snapshot: Option<PmsPublicBookingSnapshot>,
        catalog: PmsBookingCatalog,
        receipts: BTreeMap<String, PmsPublicBookingReceipt>,
        connection: Option<PmsPosConnection>,
        settings: Option<Value>,
        payments: BTreeMap<String, PmsPublicBookingPaymentRow>,
        inserted_payments: Vec<PmsPublicBookingPaymentInsert>,
        persisted: usize,
        captured_quotes: Vec<PmsMoneyQuote>,
        checkout_writes: Vec<(String, String, String)>,
        intent_writes: Vec<(String, String, i64)>,
        paid_writes: Vec<(String, Option<String>, Option<i64>, i64)>,
        allocations: Vec<PmsPublicBookingAllocationInsert>,
        refund_requests: Vec<(String, String, i64, i64)>,
        settled_out: Vec<(String, String, Option<String>, Option<i64>, i64)>,
        changes: BTreeMap<String, PmsPublicBookingChangeRow>,
        change_marks: Vec<(String, String)>,
        refund_sources: BTreeMap<String, Vec<PmsPublicBookingRefundSourceRow>>,
        booking_refund_calls: Vec<(String, String, i64)>,
        booking_refund_detail: Vec<(i64, String, String)>,
        reservation_property: BTreeMap<String, String>,
        property_lookups: Vec<String>,
        write_contexts: usize,
        changes_by_key: BTreeMap<String, (String, PmsPublicBookingChangeLookup)>,
        change_payment_ids: BTreeMap<String, String>,
        pending_for_reservation: Option<String>,
        expired_changes: Vec<(String, i64)>,
        inserted_changes: Vec<PmsPublicBookingChangeInsert>,
        inserted_change_payments: Vec<PmsPublicBookingChangePaymentInsert>,
        due_payments: Vec<String>,
        due_refunds: Vec<String>,
        due_read_error: Option<BusinessError>,
        drain_reads: Vec<(i64, i64)>,
        refund_reads: usize,
        drained_ok: Vec<(String, i64)>,
        payment_drain_failed: Vec<(String, String, i64)>,
        refund_drain_failed: Vec<(String, String, i64)>,
        manage_refunds: Vec<PmsManageRefundRow>,
        manage_documents: Vec<PmsManageDocumentRow>,
        pending_payment: Option<PmsPendingChangePayment>,
        manage_rates: Vec<PmsRecord>,
        flags: Option<PmsBookingPurchaseFlags>,
        guest_document: Option<PmsGuestDocumentRow>,
        recovery: Option<PmsRecoveryMatch>,
    }

    impl PmsBookingMailRepository for FakeRepository {
        type Error = BusinessError;

        fn load_mail_facts<'a>(
            &'a mut self,
            _property_id: &'a str,
            reservation_id: &'a str,
        ) -> PmsBoardFuture<'a, PmsBookingMailFacts, Self::Error> {
            let built = self.snapshot.as_ref().and_then(|snap| {
                let reservation = snap
                    .records
                    .iter()
                    .find(|r| r.id == reservation_id && r.kind == "reservation")?
                    .clone();
                let guest_id = reservation.data.get("guestId")?.as_str()?.to_owned();
                let guest = snap
                    .records
                    .iter()
                    .find(|r| r.id == guest_id && r.kind == "guest")?
                    .clone();
                let pick = |kind: &str| {
                    snap.records
                        .iter()
                        .filter(|r| r.kind == kind)
                        .cloned()
                        .collect::<Vec<_>>()
                };
                let owned = |kind: &str| {
                    snap.records
                        .iter()
                        .filter(|r| {
                            r.kind == kind
                                && r.data.get("reservationId").and_then(Value::as_str)
                                    == Some(reservation_id)
                        })
                        .cloned()
                        .collect::<Vec<_>>()
                };
                Some(PmsBookingMailFacts {
                    property: snap.property.clone(),
                    reservation,
                    guest,
                    room_types: pick("room_type"),
                    stays: owned("stay"),
                    accounts: owned("guest_account"),
                    entries: pick("entry"),
                    refunds: pick("refund"),
                })
            });
            Box::pin(async move {
                built
                    .or_else(|| self.facts.clone())
                    .ok_or_else(record_invalid)
            })
        }

        fn insert_token<'a>(
            &'a mut self,
            row: &'a PmsBookingTokenRow,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.tokens.push(row.clone());
            Box::pin(async { Ok(()) })
        }

        fn insert_email<'a>(
            &'a mut self,
            row: &'a PmsBookingEmailRow,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.emails.push(row.clone());
            Box::pin(async { Ok(()) })
        }

        fn claim_next_email<'a>(
            &'a mut self,
            _lease_until: i64,
            _now: i64,
        ) -> PmsBoardFuture<'a, Option<PmsBookingEmailClaim>, Self::Error> {
            let claim = self.claims.pop_front();
            Box::pin(async move { Ok(claim) })
        }

        fn renew_token<'a>(
            &'a mut self,
            token_id: &'a str,
            expires_at: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.renewed.push((token_id.to_owned(), expires_at));
            Box::pin(async { Ok(()) })
        }

        fn mark_sent<'a>(
            &'a mut self,
            id: &'a str,
            _now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.sent.push(id.to_owned());
            Box::pin(async { Ok(()) })
        }

        fn mark_retry<'a>(
            &'a mut self,
            id: &'a str,
            state: &'a str,
            next_attempt_at: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.retries
                .push((id.to_owned(), state.to_owned(), next_attempt_at));
            Box::pin(async { Ok(()) })
        }

        fn mark_blocked<'a>(
            &'a mut self,
            id: &'a str,
            code: &'a str,
            next_attempt_at: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.blocked
                .push((id.to_owned(), code.to_owned(), next_attempt_at));
            Box::pin(async { Ok(()) })
        }

        fn prune_rate_limits<'a>(
            &'a mut self,
            oldest_bucket: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.pruned.push(oldest_bucket);
            Box::pin(async { Ok(()) })
        }

        fn bump_rate_limit<'a>(
            &'a mut self,
            key_hash: &'a str,
            bucket: i64,
        ) -> PmsBoardFuture<'a, i64, Self::Error> {
            self.bumps.push((key_hash.to_owned(), bucket));
            let count = self.buckets.entry(bucket).or_insert(0);
            *count += 1;
            let count = *count;
            Box::pin(async move { Ok(count) })
        }

        fn read_access_token<'a>(
            &'a mut self,
            token_hash: &'a str,
            _now: i64,
        ) -> PmsBoardFuture<'a, Option<PmsBookingTokenRef>, Self::Error> {
            let access = self
                .access
                .clone()
                .filter(|_| self.access_hash.as_deref() == Some(token_hash));
            Box::pin(async move { Ok(access) })
        }
    }

    impl PmsPublicBookingRepository for FakeRepository {
        fn load_locked_snapshot<'a>(
            &'a mut self,
            _property_id: &'a str,
        ) -> PmsBoardFuture<'a, PmsPublicBookingSnapshot, Self::Error> {
            Box::pin(async move { self.snapshot.clone().ok_or_else(not_found) })
        }

        fn property_id_for_reservation<'a>(
            &'a mut self,
            reservation_id: &'a str,
        ) -> PmsBoardFuture<'a, String, Self::Error> {
            self.property_lookups.push(reservation_id.to_owned());
            let property_id = self.reservation_property.get(reservation_id).cloned();
            Box::pin(async move { property_id.ok_or_else(not_found) })
        }

        fn load_public_catalog<'a>(
            &'a mut self,
        ) -> PmsBoardFuture<'a, PmsBookingCatalog, Self::Error> {
            Box::pin(async move { Ok(self.catalog.clone()) })
        }

        fn read_receipt<'a>(
            &'a mut self,
            key: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsPublicBookingReceipt>, Self::Error> {
            let receipt = self.receipts.get(key).cloned();
            Box::pin(async move { Ok(receipt) })
        }

        fn read_pos_connection<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsPosConnection>, Self::Error> {
            Box::pin(async move { Ok(self.connection.clone()) })
        }

        fn read_pos_settings<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<Value>, Self::Error> {
            Box::pin(async move { Ok(self.settings.clone()) })
        }

        fn persist_snapshot<'a>(
            &'a mut self,
            _property: &'a PmsPropertyRow,
            _initial: &'a [PmsRecord],
            records: &'a [PmsRecord],
            _now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.persisted += 1;
            if let Some(snapshot) = &mut self.snapshot {
                snapshot.records = records.to_vec();
            }
            Box::pin(async { Ok(()) })
        }

        fn capture_money_quotes<'a>(
            &'a mut self,
            _company_id: &'a str,
            quotes: &'a [PmsMoneyQuote],
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.captured_quotes.extend(quotes.iter().cloned());
            Box::pin(async { Ok(()) })
        }

        fn insert_receipt<'a>(
            &'a mut self,
            key: &'a str,
            _property_id: &'a str,
            body_hash: &'a str,
            reservation_id: &'a str,
            response_json: &'a str,
            _now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.receipts.insert(
                key.to_owned(),
                PmsPublicBookingReceipt {
                    body_hash: body_hash.to_owned(),
                    reservation_id: reservation_id.to_owned(),
                    response_json: Some(response_json.to_owned()),
                },
            );
            Box::pin(async { Ok(()) })
        }

        fn insert_payment<'a>(
            &'a mut self,
            row: &'a PmsPublicBookingPaymentInsert,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.inserted_payments.push(row.clone());
            self.payments.insert(
                row.attempt_id.clone(),
                PmsPublicBookingPaymentRow {
                    id: row.attempt_id.clone(),
                    property_id: row.property_id.clone(),
                    reservation_id: row.reservation_id.clone(),
                    company_id: row.company_id.clone(),
                    holding_slug: row.holding_slug.clone(),
                    account_id: row.account_id.clone(),
                    livemode: row.livemode,
                    amount_minor: row.amount_minor,
                    checkout_id: None,
                    checkout_url: None,
                    status: "payment_pending".to_owned(),
                    expires_at: row.expires_at,
                    refund_state: None,
                    allocation_json: row.allocation_json.clone(),
                    methods_json: row.methods_json.clone(),
                    clearing_account: row.clearing_account.clone(),
                    created_at: row.created_at,
                    payment_intent_id: None,
                    provider_succeeded_at: None,
                    purpose: "reservation".to_owned(),
                },
            );
            Box::pin(async { Ok(()) })
        }

        fn read_payment<'a>(
            &'a mut self,
            attempt_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsPublicBookingPaymentRow>, Self::Error> {
            let row = self.payments.get(attempt_id).cloned();
            Box::pin(async move { Ok(row) })
        }

        fn write_checkout_session<'a>(
            &'a mut self,
            attempt_id: &'a str,
            session_id: &'a str,
            checkout_url: &'a str,
            _now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.checkout_writes.push((
                attempt_id.to_owned(),
                session_id.to_owned(),
                checkout_url.to_owned(),
            ));
            if let Some(row) = self.payments.get_mut(attempt_id) {
                row.checkout_id = Some(session_id.to_owned());
                row.checkout_url = Some(checkout_url.to_owned());
            }
            Box::pin(async { Ok(()) })
        }

        fn lock_payment<'a>(
            &'a mut self,
            attempt_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsPublicBookingPaymentRow>, Self::Error> {
            let row = self.payments.get(attempt_id).cloned();
            Box::pin(async move { Ok(row) })
        }

        fn record_payment_intent<'a>(
            &'a mut self,
            attempt_id: &'a str,
            payment_intent_id: &'a str,
            now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.intent_writes
                .push((attempt_id.to_owned(), payment_intent_id.to_owned(), now));
            if let Some(row) = self.payments.get_mut(attempt_id) {
                row.payment_intent_id = Some(payment_intent_id.to_owned());
            }
            Box::pin(async { Ok(()) })
        }

        fn mark_payment_paid_observed<'a>(
            &'a mut self,
            attempt_id: &'a str,
            payment_intent_id: Option<&'a str>,
            provider_succeeded_at: Option<i64>,
            paid_at: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.paid_writes.push((
                attempt_id.to_owned(),
                payment_intent_id.map(str::to_owned),
                provider_succeeded_at,
                paid_at,
            ));
            if let Some(row) = self.payments.get_mut(attempt_id) {
                if provider_succeeded_at.is_some() {
                    row.provider_succeeded_at = provider_succeeded_at;
                }
                if let Some(intent) = payment_intent_id {
                    row.payment_intent_id = Some(intent.to_owned());
                }
            }
            Box::pin(async { Ok(()) })
        }

        fn mark_payment_paid_locked<'a>(
            &'a mut self,
            attempt_id: &'a str,
            payment_intent_id: Option<&'a str>,
            provider_succeeded_at: Option<i64>,
            paid_at: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.mark_payment_paid_observed(
                attempt_id,
                payment_intent_id,
                provider_succeeded_at,
                paid_at,
            )
        }

        fn insert_allocation<'a>(
            &'a mut self,
            row: &'a PmsPublicBookingAllocationInsert,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.allocations.push(row.clone());
            Box::pin(async { Ok(()) })
        }

        fn mark_payment_confirmed<'a>(
            &'a mut self,
            attempt_id: &'a str,
            _now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            if let Some(row) = self.payments.get_mut(attempt_id) {
                row.status = "confirmed".to_owned();
            }
            Box::pin(async { Ok(()) })
        }

        fn insert_payment_refund_request<'a>(
            &'a mut self,
            id: &'a str,
            attempt_id: &'a str,
            amount_minor: i64,
            now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.refund_requests
                .push((id.to_owned(), attempt_id.to_owned(), amount_minor, now));
            Box::pin(async { Ok(()) })
        }

        fn mark_payment_settled_out<'a>(
            &'a mut self,
            attempt_id: &'a str,
            status: &'a str,
            refund_state: Option<&'a str>,
            refund_requested_at: Option<i64>,
            now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.settled_out.push((
                attempt_id.to_owned(),
                status.to_owned(),
                refund_state.map(str::to_owned),
                refund_requested_at,
                now,
            ));
            if let Some(row) = self.payments.get_mut(attempt_id) {
                row.status = status.to_owned();
                row.refund_state = refund_state.map(str::to_owned);
            }
            Box::pin(async { Ok(()) })
        }

        fn read_booking_change<'a>(
            &'a mut self,
            payment_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsPublicBookingChangeRow>, Self::Error> {
            let row = self.changes.get(payment_id).cloned();
            Box::pin(async move { Ok(row) })
        }

        fn mark_booking_change<'a>(
            &'a mut self,
            change_id: &'a str,
            state: &'a str,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.change_marks
                .push((change_id.to_owned(), state.to_owned()));
            Box::pin(async { Ok(()) })
        }

        fn read_online_refund_sources<'a>(
            &'a mut self,
            stay_id: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsPublicBookingRefundSourceRow>, Self::Error> {
            let rows = self
                .refund_sources
                .get(stay_id)
                .cloned()
                .unwrap_or_default();
            Box::pin(async move { Ok(rows) })
        }

        #[allow(clippy::too_many_arguments)]
        fn request_booking_refund<'a>(
            &'a mut self,
            payment_id: &'a str,
            stay_id: &'a str,
            amount_minor: i64,
            reason: &'a str,
            requested_by: &'a str,
            _now: i64,
            _records: &'a mut [PmsRecord],
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.booking_refund_calls.push((
                payment_id.to_owned(),
                stay_id.to_owned(),
                amount_minor,
            ));
            self.booking_refund_detail.push((
                amount_minor,
                reason.to_owned(),
                requested_by.to_owned(),
            ));
            Box::pin(async { Ok(()) })
        }

        fn read_due_booking_payment_ids<'a>(
            &'a mut self,
            pending_updated_before: i64,
            expired_expires_after: i64,
        ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
            self.drain_reads
                .push((pending_updated_before, expired_expires_after));
            if let Some(error) = &self.due_read_error {
                let error = error.clone();
                return Box::pin(async move { Err(error) });
            }
            let due = self.due_payments.clone();
            Box::pin(async move { Ok(due) })
        }

        fn read_due_booking_refund_ids<'a>(
            &'a mut self,
        ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
            self.refund_reads += 1;
            if let Some(error) = &self.due_read_error {
                let error = error.clone();
                return Box::pin(async move { Err(error) });
            }
            let due = self.due_refunds.clone();
            Box::pin(async move { Ok(due) })
        }

        fn mark_payment_drained<'a>(
            &'a mut self,
            attempt_id: &'a str,
            now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.drained_ok.push((attempt_id.to_owned(), now));
            Box::pin(async { Ok(()) })
        }

        fn mark_payment_drain_failed<'a>(
            &'a mut self,
            attempt_id: &'a str,
            code: &'a str,
            now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.payment_drain_failed
                .push((attempt_id.to_owned(), code.to_owned(), now));
            Box::pin(async { Ok(()) })
        }

        fn mark_refund_drain_failed<'a>(
            &'a mut self,
            attempt_id: &'a str,
            code: &'a str,
            now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.refund_drain_failed
                .push((attempt_id.to_owned(), code.to_owned(), now));
            Box::pin(async { Ok(()) })
        }

        fn read_attempt_receipt_response<'a>(
            &'a mut self,
            reservation_id: &'a str,
            attempt_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
            let response = self
                .receipts
                .values()
                .find(|receipt| {
                    receipt.reservation_id == reservation_id
                        && receipt.response_json.as_deref().is_some_and(|body| {
                            serde_json::from_str::<Value>(body).is_ok_and(|value| {
                                value.get("attemptId").and_then(Value::as_str) == Some(attempt_id)
                            })
                        })
                })
                .and_then(|receipt| receipt.response_json.clone());
            Box::pin(async move { Ok(response) })
        }

        fn read_manage_refunds<'a>(
            &'a mut self,
            _reservation_id: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsManageRefundRow>, Self::Error> {
            let rows = self.manage_refunds.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn read_manage_documents<'a>(
            &'a mut self,
            _property_id: &'a str,
            _reservation_id: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsManageDocumentRow>, Self::Error> {
            let rows = self.manage_documents.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn read_pending_change_payment<'a>(
            &'a mut self,
            _reservation_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsPendingChangePayment>, Self::Error> {
            let row = self.pending_payment.clone();
            Box::pin(async move { Ok(row) })
        }

        fn read_manage_rates<'a>(
            &'a mut self,
            _property_id: &'a str,
        ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
            let rows = self.manage_rates.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn purchase_flags<'a>(
            &'a mut self,
            _property_id: &'a str,
        ) -> PmsBoardFuture<'a, PmsBookingPurchaseFlags, Self::Error> {
            let flags = self.flags;
            Box::pin(async move {
                flags.ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Unavailable,
                        "PMS_BOOKING_MANAGE_UNAVAILABLE",
                        "Booking management reads are unavailable.",
                    )
                })
            })
        }

        fn read_guest_document<'a>(
            &'a mut self,
            _document_id: &'a str,
            _property_id: &'a str,
            _reservation_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsGuestDocumentRow>, Self::Error> {
            let row = self.guest_document.clone();
            Box::pin(async move { Ok(row) })
        }

        fn find_reservation_by_number_and_email<'a>(
            &'a mut self,
            _number: &'a str,
            _email: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsRecoveryMatch>, Self::Error> {
            let row = self.recovery.clone();
            Box::pin(async move { Ok(row) })
        }

        fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error> {
            self.write_contexts += 1;
            Box::pin(async { Ok(()) })
        }

        fn read_booking_change_by_key<'a>(
            &'a mut self,
            key: &'a str,
            reservation_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<PmsPublicBookingChangeLookup>, Self::Error> {
            let row = self
                .changes_by_key
                .get(key)
                .filter(|(owner, _)| owner == reservation_id)
                .map(|(_, lookup)| lookup.clone());
            Box::pin(async move { Ok(row) })
        }

        fn read_change_payment_id<'a>(
            &'a mut self,
            proposal_id: &'a str,
        ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
            let row = self.change_payment_ids.get(proposal_id).cloned();
            Box::pin(async move { Ok(row) })
        }

        fn read_pending_booking_change<'a>(
            &'a mut self,
            reservation_id: &'a str,
            _now: i64,
        ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
            let row = self
                .pending_for_reservation
                .clone()
                .filter(|owner| owner == reservation_id);
            Box::pin(async move { Ok(row) })
        }

        fn expire_pending_booking_changes<'a>(
            &'a mut self,
            reservation_id: &'a str,
            now: i64,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.expired_changes.push((reservation_id.to_owned(), now));
            if self.pending_for_reservation.as_deref() == Some(reservation_id) {
                self.pending_for_reservation = None;
            }
            Box::pin(async { Ok(()) })
        }

        fn insert_booking_change<'a>(
            &'a mut self,
            row: &'a PmsPublicBookingChangeInsert,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.inserted_changes.push(row.clone());
            self.changes_by_key.insert(
                row.id.clone(),
                (
                    row.reservation_id.clone(),
                    PmsPublicBookingChangeLookup {
                        request_hash: row.request_hash.clone(),
                        state: row.state.clone(),
                    },
                ),
            );
            Box::pin(async { Ok(()) })
        }

        fn insert_change_payment<'a>(
            &'a mut self,
            row: &'a PmsPublicBookingChangePaymentInsert,
        ) -> PmsBoardFuture<'a, (), Self::Error> {
            self.inserted_change_payments.push(row.clone());
            self.change_payment_ids
                .insert(row.proposal_id.clone(), row.attempt_id.clone());
            self.payments.insert(
                row.attempt_id.clone(),
                PmsPublicBookingPaymentRow {
                    id: row.attempt_id.clone(),
                    property_id: row.property_id.clone(),
                    reservation_id: row.reservation_id.clone(),
                    company_id: row.company_id.clone(),
                    holding_slug: row.holding_slug.clone(),
                    account_id: row.account_id.clone(),
                    livemode: row.livemode,
                    amount_minor: row.amount_minor,
                    checkout_id: None,
                    checkout_url: None,
                    status: "payment_pending".to_owned(),
                    expires_at: row.expires_at,
                    refund_state: None,
                    allocation_json: row.allocation_json.clone(),
                    methods_json: row.methods_json.clone(),
                    clearing_account: row.clearing_account.clone(),
                    created_at: row.created_at,
                    payment_intent_id: None,
                    provider_succeeded_at: None,
                    purpose: "change".to_owned(),
                },
            );
            Box::pin(async { Ok(()) })
        }
    }

    struct FakeStripe {
        live: bool,
        calls: std::sync::Mutex<Vec<PmsPublicBookingCheckoutRequest>>,
    }

    impl PmsPublicBookingStripe for FakeStripe {
        fn live_enabled(&self) -> bool {
            self.live
        }

        fn create_checkout_session<'a>(
            &'a self,
            request: &'a PmsPublicBookingCheckoutRequest,
        ) -> PmsBoardFuture<'a, PmsPublicBookingCheckoutSession, BusinessError> {
            self.calls.lock().unwrap().push(request.clone());
            Box::pin(async {
                Ok(PmsPublicBookingCheckoutSession {
                    id: "cs_test_1".to_owned(),
                    url: "https://checkout.stripe.com/c/pay/cs_test_1".to_owned(),
                })
            })
        }
    }

    struct FakeStripeReader {
        session: PmsPublicBookingCheckoutFacts,
        intent: PmsPublicBookingPaymentIntentFacts,
        verified_at: i64,
        expired: std::sync::Mutex<Vec<String>>,
    }

    impl PmsPublicBookingStripeReader for FakeStripeReader {
        fn checkout_session<'a>(
            &'a self,
            _livemode: bool,
            _account_id: &'a str,
            _checkout_id: &'a str,
        ) -> PmsBoardFuture<'a, PmsPublicBookingCheckoutFacts, BusinessError> {
            let session = self.session.clone();
            Box::pin(async move { Ok(session) })
        }

        fn expire_checkout_session<'a>(
            &'a self,
            _livemode: bool,
            _account_id: &'a str,
            checkout_id: &'a str,
            _payment_id: &'a str,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            self.expired.lock().unwrap().push(checkout_id.to_owned());
            Box::pin(async { Ok(()) })
        }

        fn payment_intent<'a>(
            &'a self,
            _livemode: bool,
            _account_id: &'a str,
            _intent_id: &'a str,
        ) -> PmsBoardFuture<'a, PmsPublicBookingPaymentIntentFacts, BusinessError> {
            let intent = self.intent.clone();
            Box::pin(async move { Ok(intent) })
        }

        fn verified_payment_time<'a>(
            &'a self,
            _livemode: bool,
            _account_id: &'a str,
            _intent_id: &'a str,
            _known: Option<i64>,
            _created_at: i64,
            _now: i64,
        ) -> PmsBoardFuture<'a, i64, BusinessError> {
            let verified_at = self.verified_at;
            Box::pin(async move { Ok(verified_at) })
        }
    }

    struct ReverseCipher;
    impl PmsBookingMailCipher for ReverseCipher {
        fn protect(&self, _mail_id: &str, plaintext: &str) -> Result<String, BusinessError> {
            Ok(format!(
                "sealed:{}",
                plaintext.chars().rev().collect::<String>()
            ))
        }
        fn unprotect(&self, _mail_id: &str, sealed: &str) -> Result<String, BusinessError> {
            sealed
                .strip_prefix("sealed:")
                .map(|plain| plain.chars().rev().collect())
                .ok_or_else(record_invalid)
        }
    }

    struct FakeProvider {
        failure: Option<&'static str>,
        sent: std::sync::Mutex<Vec<(String, String)>>,
    }
    impl PmsBookingMailProvider for FakeProvider {
        fn send<'a>(
            &'a self,
            idempotency_key: &'a str,
            body: &'a str,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            self.sent
                .lock()
                .unwrap()
                .push((idempotency_key.to_owned(), body.to_owned()));
            let failure = self.failure;
            Box::pin(async move {
                match failure {
                    Some(code) => Err(BusinessError::new(FailureKind::Unavailable, code, "boom")),
                    None => Ok(()),
                }
            })
        }
    }

    struct FakeGuard(Option<&'static str>);
    impl PmsBookingPurchaseGuard for FakeGuard {
        fn require_history<'a>(
            &'a self,
            _property_id: &'a str,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            let failure = self.0;
            Box::pin(async move {
                match failure {
                    Some(code) => Err(BusinessError::new(FailureKind::Forbidden, code, "blocked")),
                    None => Ok(()),
                }
            })
        }
    }

    fn property() -> PmsPropertyRow {
        PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            name: "Riverside".into(),
            business_date: "2026-11-04".into(),
            state: "open".into(),
            config_json: json!({
                "currency": "THB",
                "booking": {"address": "1 River", "contactEmail": "stay@example.com", "contactPhone": "+66"}
            })
            .to_string(),
            version: 1,
        }
    }

    fn record(id: &str, kind: &str, data: Value) -> PmsRecord {
        PmsRecord {
            id: id.into(),
            kind: kind.into(),
            version: 1,
            updated_at: 1,
            data,
        }
    }

    fn facts() -> PmsBookingMailFacts {
        PmsBookingMailFacts {
            property: property(),
            reservation: record(
                "reservation-1",
                "reservation",
                json!({"number": "BK-1", "state": "confirmed", "guestId": "guest-1", "bookingPolicy": {"deadline": 9_000, "text": "Free cancellation"}}),
            ),
            guest: record(
                "guest-1",
                "guest",
                json!({"name": "Ada", "email": "ada@example.com"}),
            ),
            room_types: vec![record("type-1", "room_type", json!({"name": "Deluxe"}))],
            stays: vec![record(
                "stay-1",
                "stay",
                json!({"reservationId": "reservation-1", "typeId": "type-1", "rateId": "rate-1", "guestAccountId": "account-1", "arrival": "2026-11-10", "departure": "2026-11-11", "adults": 2, "childAges": [], "state": "reserved", "prices": [{"total": 1_000}]}),
            )],
            accounts: vec![record(
                "account-1",
                "guest_account",
                json!({"reservationId": "reservation-1", "advance": 0, "due": 1_000}),
            )],
            entries: Vec::new(),
            refunds: Vec::new(),
        }
    }

    fn claim(id: &str) -> PmsBookingEmailClaim {
        PmsBookingEmailClaim {
            id: id.into(),
            property_id: "property".into(),
            reservation_id: "reservation-1".into(),
            token_id: "token-1".into(),
            holding_slug: "acme".into(),
            kind: "confirmation".into(),
            attempts: 1,
            payload_json: ReverseCipher.protect(id, "{\"from\":\"a\"}").unwrap(),
        }
    }

    fn config() -> PmsBookingMailConfig {
        PmsBookingMailConfig::new(
            "secret".into(),
            "stay@example.com".into(),
            "https://console-dev-erpx.jesadakorn.com".into(),
        )
        .with_holding_origins(BTreeMap::from([(
            "acme".to_owned(),
            "https://acme.jesadakorn.com".to_owned(),
        )]))
    }

    #[tokio::test]
    async fn queues_a_signed_private_link_and_mail() {
        let mut repository = FakeRepository {
            facts: Some(facts()),
            ..Default::default()
        };
        let queued = queue_booking_mail(
            &mut repository,
            &ReverseCipher,
            &config(),
            "property",
            "reservation-1",
            "acme",
            PmsBookingMailKind::Confirmation,
            "token-1",
            "mail-1",
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(queued.expires_at, 1_000 + TOKEN_TTL_MS);
        assert_eq!(repository.tokens.len(), 1);
        assert_eq!(repository.emails.len(), 1);
        assert_eq!(
            repository.tokens[0].token_hash,
            crate::domain::booking::booking_token_hash(&queued.token)
        );
        let sealed = repository.emails[0].payload_json.clone();
        let plain = ReverseCipher.unprotect("mail-1", &sealed).unwrap();
        let payload: Value = serde_json::from_str(&plain).unwrap();
        assert_eq!(payload["to"][0], "ada@example.com");
        assert!(
            payload["text"]
                .as_str()
                .unwrap()
                .contains("https://acme.jesadakorn.com/book/manage#token=")
        );
        assert!(payload["text"].as_str().unwrap().contains(&queued.token));
    }

    #[tokio::test]
    async fn delivery_settles_sent_retry_and_blocked() {
        let mut repository = FakeRepository {
            claims: VecDeque::from([claim("mail-1")]),
            ..Default::default()
        };
        let provider = FakeProvider {
            failure: None,
            sent: std::sync::Mutex::new(Vec::new()),
        };
        let report = deliver_booking_emails(
            &mut repository,
            &provider,
            &FakeGuard(None),
            &ReverseCipher,
            true,
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(report.sent, 1);
        assert_eq!(repository.sent, vec!["mail-1"]);
        assert_eq!(
            repository.renewed,
            vec![("token-1".to_owned(), 1_000 + TOKEN_TTL_MS)]
        );
        assert_eq!(repository.pruned, vec![-60]);

        let mut repository = FakeRepository {
            claims: VecDeque::from([claim("mail-2")]),
            ..Default::default()
        };
        let provider = FakeProvider {
            failure: Some("EMAIL_DELIVERY_FAILED"),
            sent: std::sync::Mutex::new(Vec::new()),
        };
        let report = deliver_booking_emails(
            &mut repository,
            &provider,
            &FakeGuard(None),
            &ReverseCipher,
            true,
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(report.retried, 1);
        assert_eq!(
            repository.retries,
            vec![("mail-2".to_owned(), "pending".to_owned(), 3_000)]
        );

        let mut repository = FakeRepository {
            claims: VecDeque::from([claim("mail-3")]),
            ..Default::default()
        };
        let report = deliver_booking_emails(
            &mut repository,
            &FakeProvider {
                failure: None,
                sent: std::sync::Mutex::new(Vec::new()),
            },
            &FakeGuard(Some("PACKAGE_REQUIRED")),
            &ReverseCipher,
            true,
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(report.blocked, 1);
        assert_eq!(
            repository.blocked,
            vec![("mail-3".to_owned(), "PACKAGE_REQUIRED".to_owned(), 61_000)]
        );
        assert!(repository.sent.is_empty());
        assert!(repository.renewed.is_empty());

        assert_eq!(
            delivery_retry_outcome(8, 1_000),
            PmsBookingDeliveryOutcome::Retry {
                state: "failed",
                next_attempt_at: 1_000 + 256_000
            }
        );

        // An unconfigured provider leaves the queue untouched.
        let mut repository = FakeRepository {
            claims: VecDeque::from([claim("mail-4")]),
            ..Default::default()
        };
        let report = deliver_booking_emails(
            &mut repository,
            &FakeProvider {
                failure: None,
                sent: std::sync::Mutex::new(Vec::new()),
            },
            &FakeGuard(None),
            &ReverseCipher,
            false,
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(report, PmsBookingDeliveryReport::default());
        assert!(repository.pruned.is_empty());
        assert_eq!(repository.claims.len(), 1);
    }

    #[tokio::test]
    async fn delivery_stops_at_the_retained_batch_bound() {
        let mut repository = FakeRepository {
            claims: (0..25)
                .map(|index| claim(&format!("mail-{index}")))
                .collect(),
            ..Default::default()
        };
        let report = deliver_booking_emails(
            &mut repository,
            &FakeProvider {
                failure: None,
                sent: std::sync::Mutex::new(Vec::new()),
            },
            &FakeGuard(None),
            &ReverseCipher,
            true,
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(report.sent, DELIVERY_BATCH);
        assert_eq!(repository.claims.len(), 15);
    }

    #[tokio::test]
    async fn authorization_requires_the_access_audience_and_a_token() {
        let token = booking_link_token("secret", PmsBookingLinkKind::Access, "token-1");
        let mut repository = FakeRepository {
            access: Some(PmsBookingTokenRef {
                property_id: "property".into(),
                reservation_id: "reservation-1".into(),
            }),
            access_hash: Some(crate::domain::booking::booking_token_hash(&token)),
            ..Default::default()
        };
        let reference = authorize_booking_link(&mut repository, &FakeGuard(None), &token, 1_000)
            .await
            .unwrap();
        assert_eq!(reference.reservation_id, "reservation-1");

        let payment = booking_link_token("secret", PmsBookingLinkKind::Payment, "token-1");
        assert_eq!(
            authorize_booking_link(&mut repository, &FakeGuard(None), &payment, 1_000)
                .await
                .unwrap_err()
                .code,
            "PMS_LINK_EXPIRED"
        );
        let mut empty = FakeRepository::default();
        assert_eq!(
            authorize_booking_link(&mut empty, &FakeGuard(None), &token, 1_000)
                .await
                .unwrap_err()
                .code,
            "PMS_LINK_EXPIRED"
        );
        assert_eq!(
            authorize_booking_link(&mut repository, &FakeGuard(None), &"x".repeat(201), 1_000)
                .await
                .unwrap_err()
                .code,
            "PMS_LINK_EXPIRED"
        );
    }

    #[tokio::test]
    async fn rate_limit_fails_only_above_the_limit() {
        let mut repository = FakeRepository::default();
        for _ in 0..3 {
            booking_rate_limit(&mut repository, "ip:1.2.3.4", Some(3), 1_000)
                .await
                .unwrap();
        }
        assert_eq!(
            booking_rate_limit(&mut repository, "ip:1.2.3.4", Some(3), 1_000)
                .await
                .unwrap_err()
                .code,
            "PMS_RATE_LIMIT"
        );
        assert_eq!(repository.bumps[0].1, 0);
        assert_eq!(
            repository.bumps[0].0,
            crate::domain::booking::booking_token_hash("ip:1.2.3.4")
        );
        // A new window starts a fresh bucket.
        booking_rate_limit(&mut repository, "ip:1.2.3.4", Some(1), 60_000)
            .await
            .unwrap();
        assert_eq!(repository.bumps.last().unwrap().1, 1);
    }

    #[tokio::test]
    async fn summary_read_does_not_invent_authority() {
        let mut repository = FakeRepository {
            facts: Some(facts()),
            ..Default::default()
        };
        let summary: PmsBookingSummary =
            booking_management_summary(&mut repository, "property", "reservation-1", 1_000)
                .await
                .unwrap();
        assert_eq!(summary.number, "BK-1");
        assert_eq!(booking_mail_idempotency_key("mail-1"), "pms-booking-mail-1");
        assert!(
            booking_mail_body(&PmsBookingMailPayload {
                from: "a".into(),
                to: vec!["b".into()],
                subject: "c".into(),
                text: "d".into(),
            })
            .unwrap()
            .contains("\"subject\":\"c\"")
        );
    }

    const PUBLIC_KEY: &str = "11111111-2222-3333-4444-555555555555";

    fn b64url(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let first = chunk[0];
            let second = chunk.get(1).copied().unwrap_or(0);
            let third = chunk.get(2).copied().unwrap_or(0);
            out.push(ALPHABET[(first >> 2) as usize] as char);
            out.push(ALPHABET[(((first & 0b11) << 4) | (second >> 4)) as usize] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char);
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[(third & 0b11_1111) as usize] as char);
            }
        }
        out
    }

    fn public_now() -> i64 {
        "2026-11-04T00:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond()
    }

    fn public_snapshot(method: &str) -> PmsPublicBookingSnapshot {
        let property = PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            name: "Riverside".into(),
            business_date: "2026-11-04".into(),
            state: "open".into(),
            config_json: json!({
                "currency": "THB",
                "minorUnit": 2,
                "taxBps": 0,
                "serviceBps": 0,
                "taxInclusive": false,
                "timezone": "Asia/Bangkok",
                "checkIn": "14:00",
                "accounts": {"cash": "cash", "edc": "edc-clearing"},
                "onlineAccounting": {"approvedBy": "finance"},
                "booking": {
                    "published": true,
                    "address": "1 River",
                    "contactEmail": "stay@example.com",
                    "contactPhone": "+66",
                    "cancellationDays": 7,
                    "cancellationTime": "12:00",
                    "rateIds": ["rate-1"],
                    "description": "d",
                    "roomContent": []
                }
            })
            .to_string(),
            version: 1,
        };
        let records = vec![
            record(
                "type-1",
                "room_type",
                json!({"name": "Deluxe", "capacity": 2}),
            ),
            record(
                "room-1",
                "room",
                json!({"typeId": "type-1", "active": true, "name": "101"}),
            ),
            record(
                "rate-1",
                "rate",
                json!({
                    "name": "Flex",
                    "typeId": "type-1",
                    "market": "public",
                    "active": true,
                    "stopSell": false,
                    "closedArrival": false,
                    "closedDeparture": false,
                    "from": "2020-01-01",
                    "to": "2099-12-31",
                    "minNights": 1,
                    "maxNights": 365,
                    "includedGuests": 2,
                    "extraAdult": 0,
                    "price": 1_000,
                    "package": "Breakfast",
                    "calendar": [],
                    "childBands": [],
                    "collection": {"method": method, "depositPercent": 30, "changesAllowed": true}
                }),
            ),
        ];
        PmsPublicBookingSnapshot { property, records }
    }

    fn quoted_value(method: &str) -> Value {
        use crate::domain::import_simulate::LocalDeadlinePort;
        let deadline = JiffLocalDeadline
            .local_deadline("2026-11-03", "12:00", "Asia/Bangkok")
            .unwrap();
        let online = method != "pay_at_hotel";
        let collection = json!({"method": method, "depositPercent": 30, "changesAllowed": true});
        let policy = json!({
            "deadline": deadline,
            "timezone": "Asia/Bangkok",
            "payment": if online { "online" } else { "pay_at_hotel" },
            "collection": collection,
            "feeTaxBps": 0,
            "text": format!(
                "Free cancellation until 2026-11-03 12:00 (Asia/Bangkok). After this deadline, contact the hotel. {}",
                if online {
                    "Pay the amount due now online; the remaining balance is due at the hotel. Room advances are separate from damage deposits."
                } else {
                    "Pay at the hotel."
                }
            )
        });
        json!({
            "propertyId": "property",
            "currency": "THB",
            "lines": [{
                "typeId": "type-1",
                "rateId": "rate-1",
                "arrival": "2026-11-10",
                "departure": "2026-11-11",
                "adults": 2,
                "childAges": [],
                "quantity": 1,
                "roomName": "Deluxe",
                "rateName": "Flex",
                "inclusions": "Breakfast",
                "policy": policy,
                "nights": [{"date": "2026-11-10", "net": 1_000, "service": 0, "tax": 0, "total": 1_000}],
                "total": 1_000,
                "dueNow": if online { 1_000 } else { 0 },
                "dueAtHotel": if online { 0 } else { 1_000 },
                "collection": collection
            }],
            "total": 1_000,
            "dueNow": if online { 1_000 } else { 0 },
            "dueAtHotel": if online { 0 } else { 1_000 },
            "policy": policy
        })
    }

    fn quote_token(quote: Value, expires: i64) -> String {
        let payload = b64url(
            format!(
                "{{\"quote\":{},\"expires\":{expires}}}",
                serde_json::to_string(&quote).unwrap()
            )
            .as_bytes(),
        );
        format!("{payload}.{}", sign_booking_value("secret", &payload))
    }

    fn public_repo(method: &str) -> FakeRepository {
        let snapshot = public_snapshot(method);
        let catalog = PmsBookingCatalog {
            hotels: vec![PmsBookingCatalogRow {
                id: snapshot.property.id.clone(),
                name: snapshot.property.name.clone(),
                config_json: snapshot.property.config_json.clone(),
            }],
            approved_publications: Vec::new(),
        };
        FakeRepository {
            snapshot: Some(snapshot),
            catalog,
            connection: Some(PmsPosConnection {
                account_id: "acct_1".into(),
                livemode: false,
                card_enabled: true,
                promptpay_enabled: true,
            }),
            settings: Some(json!({"stripe": "stripe-clearing"})),
            ..Default::default()
        }
    }

    fn raw_request(token: &str) -> Value {
        json!({
            "propertyId": "property",
            "quoteToken": token,
            "guest": {"name": " Ada ", "email": "ada@example.com", "phone": "+66 123"},
            "notes": "Late arrival"
        })
    }

    fn fake_stripe() -> FakeStripe {
        FakeStripe {
            live: false,
            calls: std::sync::Mutex::new(Vec::new()),
        }
    }

    #[tokio::test]
    async fn public_pay_at_hotel_creates_summary_mail_and_replays() {
        let now = public_now();
        let token = quote_token(quoted_value("pay_at_hotel"), now + 900_000);
        let mut repository = public_repo("pay_at_hotel");
        let stripe = fake_stripe();
        let response = create_public_reservation(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            &raw_request(&token),
            PUBLIC_KEY,
            now,
        )
        .await
        .unwrap();
        assert_eq!(response.summary.state, "confirmed");
        assert_eq!(response.summary.guest.email, "ada@example.com");
        assert!(response.management_token.is_some());
        assert!(response.attempt_token.is_none());
        assert_eq!(repository.emails.len(), 1);
        assert_eq!(repository.tokens.len(), 1);
        assert!(repository.inserted_payments.is_empty());
        assert!(stripe.calls.lock().unwrap().is_empty());
        assert_eq!(repository.persisted, 1);
        assert!(
            repository
                .captured_quotes
                .iter()
                .any(|q| q.source_type == "pms_stay_price")
        );

        let replay = create_public_reservation(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            &raw_request(&token),
            PUBLIC_KEY,
            now,
        )
        .await
        .unwrap();
        assert_eq!(replay.management_token, response.management_token);
        assert_eq!(repository.persisted, 1);
        assert_eq!(repository.emails.len(), 1);

        let mut other = raw_request(&token);
        other["notes"] = json!("changed");
        assert_eq!(
            create_public_reservation(
                &mut repository,
                &stripe,
                &UnavailablePmsBookingStripeReader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                "acme",
                &other,
                PUBLIC_KEY,
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_KEY_REUSED"
        );
    }

    #[tokio::test]
    async fn public_stripe_checkout_creates_attempt_and_session() {
        let now = public_now();
        let token = quote_token(quoted_value("full"), now + 900_000);
        let mut repository = public_repo("full");
        let stripe = fake_stripe();
        let response = create_public_reservation(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            &raw_request(&token),
            PUBLIC_KEY,
            now,
        )
        .await
        .unwrap();
        assert_eq!(response.summary.state, "payment_pending");
        assert_eq!(
            response.checkout_url.as_deref(),
            Some("https://checkout.stripe.com/c/pay/cs_test_1")
        );
        assert_eq!(response.expires_at, Some(now + 1_800_000));
        assert!(response.management_token.is_some());
        let attempt_token = response.attempt_token.clone().unwrap();
        assert!(attempt_token.contains('.'));
        assert!(repository.emails.is_empty());
        assert_eq!(repository.tokens.len(), 1);

        assert_eq!(repository.inserted_payments.len(), 1);
        let payment = &repository.inserted_payments[0];
        assert_eq!(payment.amount_minor, 1_000);
        assert_eq!(payment.clearing_account.as_deref(), Some("stripe-clearing"));
        assert!(payment.methods_json.contains("card"));
        assert!(payment.methods_json.contains("promptpay"));
        assert!(payment.allocation_json.contains("\"amount\":1000"));
        assert_eq!(repository.checkout_writes.len(), 1);

        let calls = stripe.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].amount_minor, 1_000);
        assert_eq!(calls[0].methods, vec!["card", "promptpay"]);
        assert_eq!(calls[0].guest_email, "ada@example.com");
        assert!(
            calls[0]
                .success_url
                .contains("https://acme.jesadakorn.com/book/property?attempt=")
        );
        assert!(
            repository
                .captured_quotes
                .iter()
                .any(|q| { q.source_type == "pms_booking_payment" && q.amount_units == 1_000 })
        );

        let replay = create_public_reservation(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            &raw_request(&token),
            PUBLIC_KEY,
            now,
        )
        .await
        .unwrap();
        assert_eq!(
            replay.attempt_token.as_deref(),
            Some(attempt_token.as_str())
        );
        assert_eq!(replay.management_token, response.management_token);
        assert_eq!(stripe.calls.lock().unwrap().len(), 1);
        assert_eq!(repository.inserted_payments.len(), 1);
    }

    #[tokio::test]
    async fn public_quote_changed_and_expired_are_refused_without_writes() {
        let now = public_now();
        let mut tampered = quoted_value("pay_at_hotel");
        tampered["total"] = json!(999);
        let token = quote_token(tampered, now + 900_000);
        let mut repository = public_repo("pay_at_hotel");
        let stripe = fake_stripe();
        assert_eq!(
            create_public_reservation(
                &mut repository,
                &stripe,
                &UnavailablePmsBookingStripeReader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                "acme",
                &raw_request(&token),
                PUBLIC_KEY,
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_QUOTE_CHANGED"
        );
        assert_eq!(repository.persisted, 0);
        assert!(repository.emails.is_empty());

        let expired = quote_token(quoted_value("pay_at_hotel"), now);
        let mut repository = public_repo("pay_at_hotel");
        assert_eq!(
            create_public_reservation(
                &mut repository,
                &stripe,
                &UnavailablePmsBookingStripeReader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                "acme",
                &raw_request(&expired),
                PUBLIC_KEY,
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_QUOTE_EXPIRED"
        );
        assert_eq!(repository.persisted, 0);
    }

    fn quote_line() -> Value {
        json!([{
            "typeId": "type-1", "rateId": "rate-1",
            "arrival": "2026-11-10", "departure": "2026-11-11",
            "adults": 2, "childAges": [], "quantity": 1
        }])
    }

    #[tokio::test]
    async fn public_quote_token_is_accepted_by_create_public_reservation() {
        let now = public_now();
        let mut repository = public_repo("pay_at_hotel");
        let issued = public_quote(&mut repository, &config(), "property", &quote_line(), now)
            .await
            .unwrap();
        assert_eq!(issued.quote["total"], 1_000);
        assert_eq!(issued.quote["dueNow"], 0);
        assert_eq!(issued.quote["dueAtHotel"], 1_000);
        assert_eq!(issued.quote["currency"], "THB");
        let response = create_public_reservation(
            &mut repository,
            &fake_stripe(),
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            &raw_request(&issued.token),
            PUBLIC_KEY,
            now,
        )
        .await
        .unwrap();
        assert_eq!(response.summary.state, "confirmed");
        assert_eq!(repository.persisted, 1);
    }

    #[tokio::test]
    async fn public_quote_full_collection_and_input_refusals() {
        let now = public_now();
        let mut repository = public_repo("full");
        let issued = public_quote(&mut repository, &config(), "property", &quote_line(), now)
            .await
            .unwrap();
        assert_eq!(issued.quote["dueNow"], 1_000);
        assert_eq!(issued.quote["lines"][0]["dueNow"], 1_000);

        assert_eq!(
            public_quote(&mut repository, &config(), "property", &json!([]), now)
                .await
                .unwrap_err()
                .code,
            "PMS_PUBLIC_BOOKING_INVALID"
        );
        assert_eq!(
            public_quote(&mut repository, &config(), "missing", &quote_line(), now)
                .await
                .unwrap_err()
                .code,
            "PMS_NOT_FOUND"
        );
    }

    fn offer_search() -> Value {
        json!({"arrival": "2026-11-10", "departure": "2026-11-11", "adults": 2})
    }

    #[tokio::test]
    async fn public_offers_returns_catalog_hotel_and_public_quote() {
        let now = public_now();
        let mut repository = public_repo("pay_at_hotel");
        let result = public_offers(&mut repository, &offer_search(), None, now)
            .await
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].hotel["id"], "property");
        assert_eq!(result[0].hotel["name"], "Riverside");
        assert_eq!(result[0].hotel["description"], "d");
        assert_eq!(result[0].hotel["currency"], "THB");
        assert_eq!(result[0].hotel["roomContent"], json!([]));
        assert_eq!(result[0].offers.len(), 1);
        assert_eq!(result[0].offers[0]["total"], 1_000);
        assert_eq!(result[0].offers[0]["dueNow"], 0);
        assert_eq!(result[0].offers[0]["lines"][0]["rateId"], "rate-1");
        assert_eq!(repository.persisted, 0);

        assert!(
            public_offers(&mut repository, &offer_search(), Some("other"), now)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn public_offers_skips_unavailable_rates_and_refuses_bad_search() {
        let now = public_now();
        let mut repository = public_repo("pay_at_hotel");
        // Arrival precedes the business date (2026-11-04): the per-rate
        // quote fails and is skipped, the hotel stays with no offers.
        let past = json!({"arrival": "2026-11-01", "departure": "2026-11-02", "adults": 2});
        let result = public_offers(&mut repository, &past, None, now)
            .await
            .unwrap();
        assert_eq!(result.len(), 1);
        assert!(result[0].offers.is_empty());

        let bad = json!({"arrival": "2026-11-11", "departure": "2026-11-11", "adults": 2});
        assert_eq!(
            public_offers(&mut repository, &bad, None, now)
                .await
                .unwrap_err()
                .code,
            "PMS_PUBLIC_BOOKING_INVALID"
        );
    }

    fn settlement_payment(expires_at: i64) -> PmsPublicBookingPaymentRow {
        PmsPublicBookingPaymentRow {
            id: "attempt-1".into(),
            property_id: "property".into(),
            reservation_id: "reservation-1".into(),
            company_id: "company".into(),
            holding_slug: "acme".into(),
            account_id: "acct_1".into(),
            livemode: false,
            amount_minor: 1_000,
            checkout_id: Some("cs_1".into()),
            checkout_url: Some("https://checkout.stripe.com/c/pay/cs_1".into()),
            status: "payment_pending".to_owned(),
            expires_at,
            refund_state: None,
            allocation_json: json!([
                {"stayId": "stay-1", "guestAccountId": "account-1", "amount": 1_000}
            ])
            .to_string(),
            methods_json: json!(["card"]).to_string(),
            clearing_account: Some("stripe-clearing".into()),
            created_at: 1_000,
            payment_intent_id: None,
            provider_succeeded_at: None,
            purpose: "reservation".to_owned(),
        }
    }

    fn settlement_repo(expires_at: i64) -> FakeRepository {
        let mut repository = public_repo("full");
        {
            let snapshot = repository.snapshot.as_mut().unwrap();
            snapshot.records.push(record(
                "guest-1",
                "guest",
                json!({"name": "Ada", "email": "ada@example.com"}),
            ));
            snapshot.records.push(record(
                "reservation-1",
                "reservation",
                json!({"number": "BK-1", "state": "payment_pending", "guestId": "guest-1", "notes": "Note", "history": []}),
            ));
            snapshot.records.push(record(
                "stay-1",
                "stay",
                json!({"reservationId": "reservation-1", "typeId": "type-1", "rateId": "rate-1", "guestAccountId": "account-1", "arrival": "2026-11-10", "departure": "2026-11-11", "adults": 2, "childAges": [], "state": "reserved", "prices": [{"date": "2026-11-10", "total": 1_000}]}),
            ));
            snapshot.records.push(record(
                "account-1",
                "guest_account",
                json!({"reservationId": "reservation-1", "state": "open", "due": 1_000, "advance": 0, "advanceTax": 0, "deposit": 0}),
            ));
        }
        repository
            .payments
            .insert("attempt-1".into(), settlement_payment(expires_at));
        repository
    }

    fn settlement_reader(
        payment_status: &str,
        session_status: &str,
        verified_at: i64,
    ) -> FakeStripeReader {
        FakeStripeReader {
            session: PmsPublicBookingCheckoutFacts {
                payment_status: payment_status.to_owned(),
                status: session_status.to_owned(),
                payment_intent_id: Some("pi_1".into()),
            },
            intent: PmsPublicBookingPaymentIntentFacts {
                id: "pi_1".into(),
                status: "succeeded".into(),
                amount_received: 1_000,
                currency: "thb".into(),
                payment_id: Some("attempt-1".into()),
            },
            verified_at,
            expired: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn settled_record<'a>(repository: &'a FakeRepository, kind: &str, id: &str) -> &'a PmsRecord {
        repository
            .snapshot
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|record| record.kind == kind && record.id == id)
            .unwrap()
    }

    #[tokio::test]
    async fn settlement_confirms_paid_booking_and_allocates_receipt() {
        let now = public_now();
        let mut repository = settlement_repo(now + 3_600_000);
        let reader = settlement_reader("paid", "complete", now + 1_000);
        let outcome = reconcile_booking_payment(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            "attempt-1",
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, "confirmed");
        assert!(outcome.paid);

        let reservation = settled_record(&repository, "reservation", "reservation-1");
        assert_eq!(reservation.data["state"], "confirmed");
        assert_eq!(reservation.data["history"][0]["actor"], "system:stripe");

        let receipt = repository
            .snapshot
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|record| {
                record.kind == "entry" && record.data["description"] == "PromptPay room payment"
            })
            .unwrap();
        assert_eq!(receipt.data["total"], 1_000);
        assert_eq!(receipt.data["sourceKey"], "online-payment:attempt-1");
        assert_eq!(receipt.data["providerPaymentOffset"], 0);
        let allocation_entry = repository
            .snapshot
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|record| {
                record.kind == "entry" && record.data["description"] == "Allocate advance payment"
            })
            .unwrap();
        assert_eq!(allocation_entry.data["total"], 1_000);
        assert_eq!(
            allocation_entry.data["funding"][0]["entryId"],
            receipt.id.as_str()
        );
        assert_eq!(allocation_entry.data["funding"][0]["amount"], 1_000);

        let account = settled_record(&repository, "guest_account", "account-1");
        assert_eq!(account.data["due"], 0);
        assert_eq!(account.data["advance"], 0);

        assert_eq!(repository.allocations.len(), 1);
        assert_eq!(repository.allocations[0].entry_id, receipt.id);
        assert_eq!(repository.allocations[0].amount_minor, 1_000);
        assert_eq!(repository.intent_writes.len(), 1);
        assert_eq!(repository.payments["attempt-1"].status, "confirmed");
        assert_eq!(repository.emails.len(), 1);
    }

    #[tokio::test]
    async fn settlement_expires_unpaid_attempt_and_cancels() {
        let now = public_now();
        let mut repository = settlement_repo(now - 1_000);
        let reader = settlement_reader("unpaid", "expired", now);
        let outcome = reconcile_booking_payment(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            "attempt-1",
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, "expired");
        assert!(!outcome.paid);

        let reservation = settled_record(&repository, "reservation", "reservation-1");
        assert_eq!(reservation.data["state"], "cancelled");
        assert!(
            reservation.data["notes"]
                .as_str()
                .unwrap()
                .contains("Online payment period expired")
        );
        assert_eq!(
            settled_record(&repository, "stay", "stay-1").data["state"],
            "cancelled"
        );
        assert!(repository.refund_requests.is_empty());
        assert!(repository.allocations.is_empty());
        assert_eq!(repository.payments["attempt-1"].status, "expired");
    }

    #[tokio::test]
    async fn settlement_late_paid_attempt_goes_to_refund_review() {
        let now = public_now();
        let mut repository = settlement_repo(now + 60_000);
        // Provider success lands after the attempt expiry: retained
        // eligibility refuses allocation and banks a refund review.
        let reader = settlement_reader("paid", "complete", now + 120_000);
        let outcome = reconcile_booking_payment(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            "attempt-1",
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, "refund_review");
        assert!(outcome.paid);

        let reservation = settled_record(&repository, "reservation", "reservation-1");
        assert_eq!(reservation.data["state"], "cancelled");
        assert!(
            reservation.data["notes"]
                .as_str()
                .unwrap()
                .contains("Online payment could not be assigned")
        );
        let unallocated = repository
            .snapshot
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|record| {
                record.kind == "entry" && record.data["description"] == "payment.unallocated"
            })
            .unwrap();
        assert_eq!(unallocated.data["total"], 1_000);
        assert_eq!(unallocated.data["sourceKey"], "online-payment:attempt-1");

        assert_eq!(repository.refund_requests.len(), 1);
        assert_eq!(repository.refund_requests[0].2, 1_000);
        assert_eq!(repository.payments["attempt-1"].status, "refund_review");
        assert_eq!(
            repository.payments["attempt-1"].refund_state.as_deref(),
            Some("requested")
        );
    }

    #[tokio::test]
    async fn payment_status_verifies_token_and_reads_receipt() {
        let now = public_now();
        let mut repository = settlement_repo(now + 3_600_000);
        repository.payments.get_mut("attempt-1").unwrap().status = "confirmed".to_owned();
        repository.receipts.insert(
            "key-1".into(),
            PmsPublicBookingReceipt {
                body_hash: "hash".into(),
                reservation_id: "reservation-1".into(),
                response_json: Some(
                    json!({"attemptId": "attempt-1", "managementToken": "mgmt-1"}).to_string(),
                ),
            },
        );
        let reader = settlement_reader("paid", "complete", now);
        let token = booking_link_token(
            "secret",
            crate::domain::booking::PmsBookingLinkKind::Payment,
            "attempt-1",
        );
        let status = booking_payment_status(
            &mut repository,
            &reader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &token,
            now,
        )
        .await
        .unwrap();
        assert_eq!(status.status, "confirmed");
        assert_eq!(status.management_token.as_deref(), Some("mgmt-1"));
        assert!(status.checkout_url.is_none());

        let forged = format!(
            "attempt-1.{}",
            sign_booking_value("other", "payment:attempt-1")
        );
        assert_eq!(
            booking_payment_status(
                &mut repository,
                &reader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                &forged,
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_PAYMENT_TOKEN"
        );
    }

    struct FakeRefundProcessor {
        calls: std::sync::Mutex<Vec<String>>,
        fail_id: String,
        fail_code: &'static str,
    }

    impl PmsBookingRefundProcessor for FakeRefundProcessor {
        fn process_booking_refund<'a>(
            &'a self,
            payment_id: &'a str,
            _now: i64,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            self.calls.lock().unwrap().push(payment_id.to_owned());
            if payment_id == self.fail_id {
                let fail_code = self.fail_code;
                return Box::pin(async move {
                    Err(BusinessError::new(
                        FailureKind::Conflict,
                        fail_code,
                        "Refund needs Finance review",
                    ))
                });
            }
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn drain_selects_with_retained_bounds_on_empty_turn() {
        let now = public_now();
        let mut repository = settlement_repo(now + 3_600_000);
        let reader = settlement_reader("paid", "complete", now + 1_000);
        let refunds = FakeRefundProcessor {
            calls: std::sync::Mutex::new(Vec::new()),
            fail_id: String::new(),
            fail_code: "PMS_REFUND_EXAMPLE",
        };
        let report = drain_pending_booking_payments(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            &refunds,
            now,
        )
        .await
        .unwrap();
        assert_eq!(report, PmsBookingPaymentDrainReport::default());
        assert_eq!(
            repository.drain_reads,
            vec![(now - 300_000, now - 30 * 86_400_000)]
        );
        assert_eq!(repository.refund_reads, 1);
        assert!(repository.drained_ok.is_empty());
        assert!(refunds.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn drain_isolates_per_item_failure_and_confirms_the_rest() {
        let now = public_now();
        let mut repository = settlement_repo(now + 3_600_000);
        let mut second = settlement_payment(now + 3_600_000);
        second.id = "attempt-2".into();
        repository.payments.insert("attempt-2".into(), second);
        // The retained order is preserved: the mismatched attempt runs
        // first and fails, the matching attempt still settles.
        repository.due_payments = vec!["attempt-2".into(), "attempt-1".into()];
        let reader = settlement_reader("paid", "complete", now + 1_000);
        let refunds = FakeRefundProcessor {
            calls: std::sync::Mutex::new(Vec::new()),
            fail_id: String::new(),
            fail_code: "PMS_REFUND_EXAMPLE",
        };
        let report = drain_pending_booking_payments(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            &refunds,
            now,
        )
        .await
        .unwrap();
        assert_eq!(report.reconciled, 1);
        assert_eq!(report.reconcile_failed, 1);
        assert_eq!(report.refunds_processed, 0);
        assert_eq!(report.refunds_failed, 0);
        assert_eq!(repository.drained_ok, vec![("attempt-1".to_owned(), now)]);
        assert_eq!(
            repository.payment_drain_failed,
            vec![(
                "attempt-2".to_owned(),
                "PMS_PAYMENT_MISMATCH".to_owned(),
                now
            )]
        );
        assert_eq!(
            repository.refund_drain_failed,
            vec![(
                "attempt-2".to_owned(),
                "PMS_PAYMENT_MISMATCH".to_owned(),
                now
            )]
        );
        assert_eq!(repository.payments["attempt-1"].status, "confirmed");
        assert_eq!(repository.payments["attempt-2"].status, "payment_pending");
    }

    #[tokio::test]
    async fn drain_processes_due_refunds_and_isolates_their_failures() {
        let now = public_now();
        let mut repository = settlement_repo(now + 3_600_000);
        repository.due_refunds = vec!["attempt-1".into(), "attempt-2".into()];
        let reader = settlement_reader("paid", "complete", now + 1_000);
        let refunds = FakeRefundProcessor {
            calls: std::sync::Mutex::new(Vec::new()),
            fail_id: "attempt-2".into(),
            fail_code: "PMS_REFUND_EXAMPLE",
        };
        let report = drain_pending_booking_payments(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            &refunds,
            now,
        )
        .await
        .unwrap();
        assert_eq!(report.refunds_processed, 1);
        assert_eq!(report.refunds_failed, 1);
        assert_eq!(
            refunds.calls.lock().unwrap().clone(),
            vec!["attempt-1".to_owned(), "attempt-2".to_owned()]
        );
        assert_eq!(repository.drained_ok, vec![("attempt-1".to_owned(), now)]);
        assert_eq!(
            repository.payment_drain_failed,
            vec![("attempt-2".to_owned(), "PMS_REFUND_EXAMPLE".to_owned(), now)]
        );
        assert_eq!(
            repository.refund_drain_failed,
            vec![("attempt-2".to_owned(), "PMS_REFUND_EXAMPLE".to_owned(), now)]
        );
    }

    #[tokio::test]
    async fn drain_propagates_selection_failure_without_reconciling() {
        let now = public_now();
        let mut repository = settlement_repo(now + 3_600_000);
        repository.due_payments = vec!["attempt-1".into()];
        repository.due_read_error = Some(booking_drain_unavailable());
        let reader = settlement_reader("paid", "complete", now + 1_000);
        let refunds = FakeRefundProcessor {
            calls: std::sync::Mutex::new(Vec::new()),
            fail_id: String::new(),
            fail_code: "PMS_REFUND_EXAMPLE",
        };
        let error = drain_pending_booking_payments(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            &refunds,
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_BOOKING_DRAIN_UNAVAILABLE");
        assert_eq!(repository.payments["attempt-1"].status, "payment_pending");
        assert!(repository.drained_ok.is_empty());
        assert!(repository.payment_drain_failed.is_empty());
    }

    #[test]
    fn drain_failure_text_truncates_to_one_hundred_chars() {
        let long = "P".repeat(150);
        assert_eq!(drain_failure_text(&long).chars().count(), 100);
        assert_eq!(
            drain_failure_text("PMS_PAYMENT_MISMATCH"),
            "PMS_PAYMENT_MISMATCH"
        );
    }

    fn change_proposal() -> Value {
        json!({
            "reservationId": "reservation-1",
            "version": 7,
            "kind": "change",
            "expiresAt": 9_000_000_000_000i64,
            "dueNow": 1_000,
            "refund": 0,
            "fee": 0,
            "items": [{
                "stayId": "stay-1",
                "room": {"typeId": "type-1", "rateId": "rate-1", "arrival": "2026-11-12", "departure": "2026-11-13", "adults": 2, "childAges": [], "quantity": 1},
                "quote": {"lines": [{"policy": {"deadline": 9_000_000_000_000i64}, "nights": [{"date": "2026-11-12", "net": 1_000, "service": 0, "tax": 0, "total": 1_000}]}]},
                "oldTotal": 1_000, "newTotal": 1_000, "fee": 0, "dueNow": 1_000, "refund": 0, "dueAtHotel": 0
            }]
        })
    }

    fn change_repo(expires_at: i64, change_version: i64) -> FakeRepository {
        let mut repository = settlement_repo(expires_at);
        {
            let snapshot = repository.snapshot.as_mut().unwrap();
            let reservation = snapshot
                .records
                .iter_mut()
                .find(|record| record.id == "reservation-1")
                .unwrap();
            reservation.version = 7;
            reservation.data["state"] = json!("confirmed");
            reservation.data["bookingPolicy"] =
                json!({"deadline": 9_000_000_000_000i64, "collection": {"changesAllowed": true}});
            let account = snapshot
                .records
                .iter_mut()
                .find(|record| record.id == "account-1")
                .unwrap();
            account.data["due"] = json!(0);
            snapshot.records.push(record(
                "hold-1",
                "block",
                json!({"bookingChangeId": "change-1", "state": "active", "kind": "group", "typeId": "type-1", "roomId": "", "from": "2026-11-12", "to": "2026-11-13", "quantity": 1, "releaseDate": "2027-11-04", "pickedStayIds": [], "groupPickupClaims": []}),
            ));
        }
        repository.payments.get_mut("attempt-1").unwrap().purpose = "change".to_owned();
        repository.changes.insert(
            "attempt-1".into(),
            PmsPublicBookingChangeRow {
                id: "change-1".into(),
                state: "payment_pending".into(),
                proposal_json: change_proposal().to_string(),
                reservation_version: change_version,
            },
        );
        repository
    }

    #[tokio::test]
    async fn change_settlement_applies_paid_proposal() {
        let now = public_now();
        let mut repository = change_repo(now + 3_600_000, 7);
        let reader = settlement_reader("paid", "complete", now + 1_000);
        let outcome = reconcile_booking_payment(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            "attempt-1",
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, "confirmed");
        assert!(outcome.paid);

        let stay = settled_record(&repository, "stay", "stay-1");
        assert_eq!(stay.data["state"], "reserved");
        assert_eq!(stay.data["arrival"], "2026-11-12");
        assert_eq!(stay.data["departure"], "2026-11-13");
        assert_eq!(stay.data["roomId"], "");
        assert_eq!(stay.data["prices"][0]["date"], "2026-11-12");
        assert_eq!(stay.data["bookingPolicy"]["deadline"], 9_000_000_000_000i64);
        assert_eq!(
            settled_record(&repository, "block", "hold-1").data["state"],
            "released"
        );

        let reservation = settled_record(&repository, "reservation", "reservation-1");
        assert_eq!(reservation.data["state"], "confirmed");
        assert_eq!(
            reservation.data["history"][0]["action"],
            "Changed 1 room(s); additional payment 1000; refund requested 0"
        );
        assert_eq!(
            reservation.data["history"][0]["actor"],
            "guest:self-service"
        );
        assert_eq!(
            settled_record(&repository, "guest_account", "account-1").data["advance"],
            1_000
        );
        assert_eq!(repository.allocations.len(), 1);
        assert_eq!(repository.allocations[0].amount_minor, 1_000);
        assert_eq!(
            repository.change_marks,
            vec![("change-1".to_owned(), "applied".to_owned())]
        );
        assert!(repository.booking_refund_calls.is_empty());
        assert_eq!(repository.payments["attempt-1"].status, "confirmed");
        assert_eq!(repository.emails.len(), 1);
    }

    #[tokio::test]
    async fn change_settlement_expires_unpaid_attempt() {
        let now = public_now();
        let mut repository = change_repo(now - 1_000, 7);
        let reader = settlement_reader("unpaid", "expired", now);
        let outcome = reconcile_booking_payment(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            "attempt-1",
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, "expired");
        assert!(!outcome.paid);

        let stay = settled_record(&repository, "stay", "stay-1");
        assert_eq!(stay.data["state"], "reserved");
        assert_eq!(stay.data["arrival"], "2026-11-10");
        assert_eq!(
            settled_record(&repository, "block", "hold-1").data["state"],
            "released"
        );
        assert_eq!(
            repository.change_marks,
            vec![("change-1".to_owned(), "expired".to_owned())]
        );
        assert!(repository.allocations.is_empty());
        assert!(repository.refund_requests.is_empty());
        assert!(repository.emails.is_empty());
        assert_eq!(repository.payments["attempt-1"].status, "expired");
    }

    #[tokio::test]
    async fn change_settlement_stale_version_goes_to_refund_review() {
        let now = public_now();
        let mut repository = change_repo(now + 3_600_000, 99);
        let reader = settlement_reader("paid", "complete", now + 1_000);
        let outcome = reconcile_booking_payment(
            &mut repository,
            &reader,
            &ReverseCipher,
            &config(),
            "attempt-1",
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, "refund_review");
        assert!(outcome.paid);

        let stay = settled_record(&repository, "stay", "stay-1");
        assert_eq!(stay.data["arrival"], "2026-11-10");
        assert_eq!(
            settled_record(&repository, "reservation", "reservation-1").data["state"],
            "confirmed"
        );
        let unallocated = repository
            .snapshot
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|record| {
                record.kind == "entry" && record.data["description"] == "payment.unallocated"
            })
            .unwrap();
        assert_eq!(unallocated.data["total"], 1_000);
        assert_eq!(unallocated.data["sourceKey"], "online-payment:attempt-1");
        assert_eq!(repository.refund_requests.len(), 1);
        assert_eq!(repository.refund_requests[0].2, 1_000);
        assert_eq!(
            repository.change_marks,
            vec![("change-1".to_owned(), "expired".to_owned())]
        );
        assert_eq!(repository.payments["attempt-1"].status, "refund_review");
        assert_eq!(
            repository.payments["attempt-1"].refund_state.as_deref(),
            Some("requested")
        );
    }

    const CHANGE_TOKEN: &str = "access-token";

    fn change_guest_snapshot(method: &str) -> PmsPublicBookingSnapshot {
        let mut snapshot = public_snapshot(method);
        snapshot.records.push(record(
            "guest-1",
            "guest",
            json!({"name": "Ada", "email": "ada@example.com"}),
        ));
        let mut reservation = record(
            "reservation-1",
            "reservation",
            json!({
                "number": "BK-1",
                "state": "confirmed",
                "guestId": "guest-1",
                "bookingPolicy": {
                    "deadline": 9_000_000_000_000i64,
                    "text": "Free cancellation",
                    "collection": {"changesAllowed": true, "cancellationsAllowed": true}
                }
            }),
        );
        reservation.version = 7;
        snapshot.records.push(reservation);
        snapshot.records.push(record(
            "stay-1",
            "stay",
            json!({
                "reservationId": "reservation-1",
                "typeId": "type-1",
                "rateId": "rate-1",
                "guestAccountId": "account-1",
                "arrival": "2026-11-10",
                "departure": "2026-11-11",
                "adults": 2,
                "childAges": [],
                "state": "reserved",
                "prices": [{"date": "2026-11-10", "net": 1_000, "service": 0, "tax": 0, "total": 1_000}],
                "bookingPolicy": {
                    "deadline": 9_000_000_000_000i64,
                    "text": "Free cancellation",
                    "collection": {"changesAllowed": true, "cancellationsAllowed": true}
                }
            }),
        ));
        snapshot.records.push(record(
            "account-1",
            "guest_account",
            json!({"reservationId": "reservation-1", "advance": 0, "advanceTax": 0, "deposit": 0, "due": 1_000, "state": "open"}),
        ));
        snapshot
    }

    fn change_guest_repo(method: &str) -> FakeRepository {
        FakeRepository {
            snapshot: Some(change_guest_snapshot(method)),
            access: Some(PmsBookingTokenRef {
                property_id: "property".into(),
                reservation_id: "reservation-1".into(),
            }),
            access_hash: Some(booking_token_hash(CHANGE_TOKEN)),
            connection: Some(PmsPosConnection {
                account_id: "acct_1".into(),
                livemode: false,
                card_enabled: true,
                promptpay_enabled: true,
            }),
            settings: Some(json!({"stripe": "stripe-clearing"})),
            ..Default::default()
        }
    }

    fn change_room() -> Value {
        json!({
            "typeId": "type-1", "rateId": "rate-1",
            "arrival": "2026-11-12", "departure": "2026-11-13",
            "adults": 2, "childAges": [], "quantity": 1
        })
    }

    fn settled_stay(repository: &FakeRepository) -> PmsRecord {
        repository
            .snapshot
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|record| record.id == "stay-1")
            .unwrap()
            .clone()
    }

    #[tokio::test]
    async fn guest_change_quote_and_inline_confirm_apply_free_change() {
        let now = public_now();
        let mut repository = change_guest_repo("pay_at_hotel");
        let quoted = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "change",
            &json!({"items": [{"stayId": "stay-1", "room": change_room()}]}),
            now,
        )
        .await
        .unwrap();
        assert_eq!(quoted.proposal["kind"], "change");
        assert_eq!(quoted.proposal["dueNow"], 0);
        assert_eq!(quoted.proposal["refund"], 0);
        assert_eq!(quoted.proposal["items"][0]["oldTotal"], 1_000);
        assert_eq!(quoted.proposal["items"][0]["newTotal"], 1_000);

        let stripe = fake_stripe();
        let confirmed = confirm_booking_change(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            CHANGE_TOKEN,
            &quoted.token,
            PUBLIC_KEY,
            Some("change"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(confirmed.summary.state, "confirmed");
        assert!(confirmed.attempt_token.is_none());
        let stay = settled_stay(&repository);
        assert_eq!(stay.data["state"], "reserved");
        assert_eq!(stay.data["arrival"], "2026-11-12");
        assert_eq!(stay.data["departure"], "2026-11-13");
        assert_eq!(stay.data["prices"][0]["date"], "2026-11-12");
        assert_eq!(repository.inserted_changes.len(), 1);
        assert_eq!(repository.inserted_changes[0].state, "applied");
        assert_eq!(repository.inserted_changes[0].id, PUBLIC_KEY);
        assert!(repository.inserted_change_payments.is_empty());
        assert_eq!(repository.emails.len(), 1);
        assert!(matches!(
            repository.emails[0].kind,
            PmsBookingMailKind::Change
        ));
        assert_eq!(repository.write_contexts, 1);
        assert!(stripe.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn guest_cancel_quote_confirm_and_cancel_composite_apply() {
        let now = public_now();
        let mut repository = change_guest_repo("pay_at_hotel");
        let quoted = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap();
        assert_eq!(quoted.proposal["kind"], "cancel");
        assert_eq!(quoted.proposal["fee"], 0);
        assert_eq!(quoted.proposal["dueNow"], 0);

        let stripe = fake_stripe();
        confirm_booking_change(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            CHANGE_TOKEN,
            &quoted.token,
            PUBLIC_KEY,
            Some("cancel"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(settled_stay(&repository).data["state"], "cancelled");
        assert!(matches!(
            repository.emails[0].kind,
            PmsBookingMailKind::Cancellation
        ));

        let mut repository = change_guest_repo("pay_at_hotel");
        let cancelled = cancel_public_reservation(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            CHANGE_TOKEN,
            now,
        )
        .await
        .unwrap();
        assert_eq!(cancelled.summary.state, "cancelled");
        assert_eq!(settled_stay(&repository).data["state"], "cancelled");
        assert_eq!(repository.inserted_changes.len(), 1);
        assert_eq!(repository.inserted_changes[0].state, "applied");
        assert_eq!(repository.emails.len(), 1);
        assert!(matches!(
            repository.emails[0].kind,
            PmsBookingMailKind::Cancellation
        ));
        // Idempotent: a second cancel returns the cancelled summary and
        // writes no further change or mail.
        let emails = repository.emails.len();
        let repeated = cancel_public_reservation(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            CHANGE_TOKEN,
            now,
        )
        .await
        .unwrap();
        assert_eq!(repeated.summary.state, "cancelled");
        assert_eq!(repository.emails.len(), emails);
        assert_eq!(repository.inserted_changes.len(), 1);
    }

    #[tokio::test]
    async fn guest_change_confirm_with_due_now_inserts_attempt_holds_and_replays() {
        let now = public_now();
        let mut repository = change_guest_repo("full");
        let quoted = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "change",
            &json!({"items": [{"stayId": "stay-1", "room": change_room()}]}),
            now,
        )
        .await
        .unwrap();
        assert_eq!(quoted.proposal["dueNow"], 1_000);

        let stripe = fake_stripe();
        let confirmed = confirm_booking_change(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            CHANGE_TOKEN,
            &quoted.token,
            PUBLIC_KEY,
            Some("change"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(confirmed.summary.state, "payment_pending");
        assert_eq!(
            confirmed.checkout_url.as_deref(),
            Some("https://checkout.stripe.com/c/pay/cs_test_1")
        );
        assert_eq!(confirmed.expires_at, Some(now + 1_800_000));
        let attempt_token = confirmed.attempt_token.clone().unwrap();
        assert_eq!(repository.inserted_changes.len(), 1);
        assert_eq!(repository.inserted_changes[0].state, "payment_pending");
        assert_eq!(repository.inserted_change_payments.len(), 1);
        let payment = &repository.inserted_change_payments[0];
        assert_eq!(payment.amount_minor, 1_000);
        assert_eq!(payment.proposal_id, PUBLIC_KEY);
        assert_eq!(payment.clearing_account.as_deref(), Some("stripe-clearing"));
        assert!(payment.allocation_json.contains("\"amount\":1000"));
        assert_eq!(settled_stay(&repository).data["arrival"], "2026-11-10");
        assert!(
            repository
                .snapshot
                .as_ref()
                .unwrap()
                .records
                .iter()
                .any(|record| {
                    record.kind == "block"
                        && record.data["bookingChangeId"] == PUBLIC_KEY
                        && record.data["state"] == "active"
                })
        );
        assert!(
            repository
                .captured_quotes
                .iter()
                .any(|q| { q.source_type == "pms_booking_payment" && q.amount_units == 1_000 })
        );
        assert_eq!(stripe.calls.lock().unwrap().len(), 1);

        let replay = confirm_booking_change(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            CHANGE_TOKEN,
            &quoted.token,
            PUBLIC_KEY,
            Some("change"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(
            replay.attempt_token.as_deref(),
            Some(attempt_token.as_str())
        );
        assert_eq!(repository.inserted_changes.len(), 1);
        assert_eq!(repository.inserted_change_payments.len(), 1);
        assert_eq!(stripe.calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn guest_change_refusals_keep_the_retained_codes() {
        let now = public_now();
        // Duplicate stay in one quote.
        let mut repository = change_guest_repo("pay_at_hotel");
        assert_eq!(
            public_change_quote(
                &mut repository,
                &FakeGuard(None),
                &config(),
                CHANGE_TOKEN,
                "cancel",
                &json!({"items": [{"stayId": "stay-1"}, {"stayId": "stay-1"}]}),
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_DUPLICATE_ROOM"
        );
        // Unknown presented token.
        assert_eq!(
            public_change_quote(
                &mut repository,
                &FakeGuard(None),
                &config(),
                "bad-token",
                "cancel",
                &json!({"items": [{"stayId": "stay-1"}]}),
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_LINK_EXPIRED"
        );

        let quoted = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "change",
            &json!({"items": [{"stayId": "stay-1", "room": change_room()}]}),
            now,
        )
        .await
        .unwrap();
        let stripe = fake_stripe();
        // Wrong expected kind refuses before any write.
        assert_eq!(
            confirm_booking_change(
                &mut repository,
                &stripe,
                &UnavailablePmsBookingStripeReader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                "acme",
                CHANGE_TOKEN,
                &quoted.token,
                PUBLIC_KEY,
                Some("cancel"),
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_PROPOSAL_KIND"
        );
        // Tampered signature.
        let mut forged = quoted.token.clone();
        forged.pop();
        forged.push(if quoted.token.ends_with('A') {
            'B'
        } else {
            'A'
        });
        assert_eq!(
            confirm_booking_change(
                &mut repository,
                &stripe,
                &UnavailablePmsBookingStripeReader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                "acme",
                CHANGE_TOKEN,
                &forged,
                PUBLIC_KEY,
                Some("change"),
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_PROPOSAL_INVALID"
        );
        // Expired signed proposal.
        let mut expired = quoted.proposal.clone();
        expired["expiresAt"] = json!(now - 1);
        let expired_token = sign_change_proposal("secret", &expired.to_string());
        assert_eq!(
            confirm_booking_change(
                &mut repository,
                &stripe,
                &UnavailablePmsBookingStripeReader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                "acme",
                CHANGE_TOKEN,
                &expired_token,
                PUBLIC_KEY,
                Some("change"),
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_PROPOSAL_STALE"
        );
        // A still-pending change blocks a second confirm.
        let pending_key = "22222222-3333-4444-5555-666666666666";
        repository.pending_for_reservation = Some("reservation-1".into());
        assert_eq!(
            confirm_booking_change(
                &mut repository,
                &stripe,
                &UnavailablePmsBookingStripeReader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                "acme",
                CHANGE_TOKEN,
                &quoted.token,
                pending_key,
                Some("change"),
                now,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_CHANGE_PENDING"
        );
        assert!(repository.inserted_changes.is_empty());
    }

    #[tokio::test]
    async fn guest_cancel_refusals_at_deadline_and_with_financial_activity() {
        let now = public_now();
        // Deadline reached (boundary inclusive): the fixture policy
        // deadline is 9_000_000_000_000 on both stay and reservation.
        let mut repository = change_guest_repo("pay_at_hotel");
        let err = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            9_000_000_000_000i64,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_CONTACT_HOTEL");
        assert!(err.message.contains("deadline"));
        // Financial activity: a charge entry on the stay's guest account.
        let mut repository = change_guest_repo("pay_at_hotel");
        repository
            .snapshot
            .as_mut()
            .unwrap()
            .records
            .push(record(
                "entry-1",
                "entry",
                json!({"guestAccountId": "account-1", "kind": "charge", "description": "Room charge", "total": 1_000}),
            ));
        let err = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_CONTACT_HOTEL");
        assert!(err.message.contains("financial activity"));
        // No longer reserved: an in-house stay cannot be changed online.
        let mut repository = change_guest_repo("pay_at_hotel");
        for stay in &mut repository.snapshot.as_mut().unwrap().records {
            if stay.id == "stay-1" {
                stay.data["state"] = json!("in_house");
            }
        }
        let err = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_CONTACT_HOTEL");
        assert!(err.message.contains("can no longer be changed"));
    }

    struct RecordingGuard(std::sync::Mutex<Vec<String>>);
    impl PmsBookingPurchaseGuard for RecordingGuard {
        fn require_history<'a>(
            &'a self,
            property_id: &'a str,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            self.0.lock().unwrap().push(property_id.to_owned());
            Box::pin(async move { Ok(()) })
        }
    }

    fn staff_authority() -> PmsStaffBookingAuthority {
        PmsStaffBookingAuthority {
            user_id: "staff-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            beta: false,
            reservation_id: "reservation-1".into(),
            reason: "Guest requested".into(),
            override_flag: false,
        }
    }

    fn staff_repo(method: &str) -> FakeRepository {
        let mut repository = change_guest_repo(method);
        repository
            .reservation_property
            .insert("reservation-1".to_owned(), "property".to_owned());
        repository
    }

    #[tokio::test]
    async fn staff_authorize_refuses_beta_department_short_reason() {
        let now = public_now();
        for mutate in [
            (|authority: &mut PmsStaffBookingAuthority| authority.beta = true) as fn(&mut _),
            (|authority: &mut PmsStaffBookingAuthority| {
                authority.department_id = Some("dept".into());
            }) as fn(&mut _),
            (|authority: &mut PmsStaffBookingAuthority| {
                authority.reason = " ab ".into();
            }) as fn(&mut _),
        ] {
            let mut repository = staff_repo("pay_at_hotel");
            let guard = RecordingGuard(std::sync::Mutex::new(Vec::new()));
            let mut authority = staff_authority();
            mutate(&mut authority);
            let err = staff_change_quote(
                &mut repository,
                &guard,
                &config(),
                &authority,
                "cancel",
                &json!({"items": [{"stayId": "stay-1"}]}),
                now,
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "PMS_REVISION_REASON");
            assert!(repository.property_lookups.is_empty());
            assert!(guard.0.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn staff_authorize_scope_mismatch_is_not_found() {
        let now = public_now();
        // Company mismatch reads as not-found after the guard ran on the
        // resolved property.
        let mut repository = staff_repo("pay_at_hotel");
        let guard = RecordingGuard(std::sync::Mutex::new(Vec::new()));
        let mut authority = staff_authority();
        authority.company_id = "other-company".into();
        let err = staff_change_quote(
            &mut repository,
            &guard,
            &config(),
            &authority,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_NOT_FOUND");
        assert_eq!(guard.0.lock().unwrap().as_slice(), ["property".to_owned()]);
        // Branch mismatch reads as not-found too.
        let mut repository = staff_repo("pay_at_hotel");
        let mut authority = staff_authority();
        authority.branch_id = Some("other-branch".into());
        let err = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &authority,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_NOT_FOUND");
        // Unknown reservation never resolves a property.
        let mut repository = staff_repo("pay_at_hotel");
        let mut authority = staff_authority();
        authority.reservation_id = "reservation-9".into();
        let err = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &authority,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_NOT_FOUND");
        assert_eq!(repository.property_lookups, ["reservation-9".to_owned()]);
    }

    fn with_manual_entry(repository: &mut FakeRepository) {
        repository.snapshot.as_mut().unwrap().records.push(record(
            "entry-manual",
            "entry",
            json!({"guestAccountId": "account-1", "kind": "payment", "total": 1_500, "at": 1}),
        ));
    }

    fn online_source() -> PmsPublicBookingRefundSourceRow {
        PmsPublicBookingRefundSourceRow {
            entry_id: "entry-online".to_owned(),
            payment_id: "pay-1".to_owned(),
            amount_minor: 1_000,
            refunded: 0,
        }
    }

    #[tokio::test]
    async fn staff_quote_stamps_staff_and_manual_fields() {
        let now = public_now();
        // Happy lane: the manual advance is captured and refunded
        // manually; the signed proposal carries the staff stamp.
        let mut repository = staff_repo("pay_at_hotel");
        with_manual_entry(&mut repository);
        let quoted = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap();
        let item = &quoted.proposal["items"][0];
        assert_eq!(
            item["manualFunding"],
            json!([{"entryId": "entry-manual", "amount": 1_500}])
        );
        assert_eq!(item["manualRefund"], 1_500);
        assert_eq!(item["refund"], 1_500);
        assert_eq!(item["dueNow"], 0);
        assert_eq!(item["dueAtHotel"], 0);
        assert_eq!(quoted.proposal["refund"], 1_500);
        assert_eq!(
            quoted.proposal["staff"],
            json!({"userId": "staff-1", "reason": "Guest requested", "override": false})
        );
        // Mixed manual + online refund sources refuse at quote time.
        let mut repository = staff_repo("pay_at_hotel");
        with_manual_entry(&mut repository);
        repository
            .refund_sources
            .insert("stay-1".to_owned(), vec![online_source()]);
        let err = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_REFUND_FUNDING_CHANGED");
        // A second live stay on the same guest account refuses routing.
        let mut repository = staff_repo("pay_at_hotel");
        with_manual_entry(&mut repository);
        repository
            .snapshot
            .as_mut()
            .unwrap()
            .records
            .push(record(
                "stay-2",
                "stay",
                json!({"reservationId": "reservation-1", "guestAccountId": "account-1", "state": "reserved"}),
            ));
        let err = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_GUEST_ACCOUNT_ROUTING_REQUIRED");
    }

    #[tokio::test]
    async fn staff_quote_stamps_override_flag() {
        let now = public_now();
        let mut repository = staff_repo("pay_at_hotel");
        let mut authority = staff_authority();
        authority.override_flag = true;
        let quoted = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &authority,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap();
        assert_eq!(
            quoted.proposal["staff"],
            json!({"userId": "staff-1", "reason": "Guest requested", "override": true})
        );
    }

    #[tokio::test]
    async fn staff_quote_skips_public_rate_gate_uses_business_date() {
        // One day before the business date so the trial can price a
        // same-day arrival; the fixture business date stays 2026-11-04.
        let now = public_now() - 86_400_000;
        let mut repository = staff_repo("pay_at_hotel");
        let member_rate = repository
            .snapshot
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|record| record.id == "rate-1")
            .unwrap()
            .clone();
        repository
            .snapshot
            .as_mut()
            .unwrap()
            .records
            .push(PmsRecord {
                id: "rate-2".into(),
                data: {
                    let mut data = member_rate.data.clone();
                    data["market"] = json!("member");
                    data["name"] = json!("Member");
                    data
                },
                ..member_rate
            });
        let room = json!({
            "typeId": "type-1", "rateId": "rate-2",
            "arrival": "2026-11-04", "departure": "2026-11-05",
            "adults": 2, "childAges": [], "quantity": 1
        });
        // Staff: non-public rate at the business date quotes.
        let quoted = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "change",
            &json!({"items": [{"stayId": "stay-1", "room": room}]}),
            now,
        )
        .await
        .unwrap();
        assert_eq!(quoted.proposal["items"][0]["room"]["rateId"], "rate-2");
        assert_eq!(quoted.proposal["items"][0]["room"]["arrival"], "2026-11-04");
        // Guest: the same room refuses on the public-rate gate.
        let err = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "change",
            &json!({"items": [{"stayId": "stay-1", "room": room}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_CHANGE_INPUT");
        // Staff still refuses an arrival before the business date.
        let mut early = room.clone();
        early["arrival"] = json!("2026-11-03");
        early["departure"] = json!("2026-11-04");
        let err = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "change",
            &json!({"items": [{"stayId": "stay-1", "room": early}]}),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_CHANGE_INPUT");
    }

    fn staff_refund_repo() -> FakeRepository {
        let mut repository = staff_repo("pay_at_hotel");
        repository
            .refund_sources
            .insert("stay-1".to_owned(), vec![online_source()]);
        repository.snapshot.as_mut().unwrap().records.push(record(
            "entry-online",
            "entry",
            json!({"guestAccountId": "account-1", "kind": "payment", "total": 1_000, "at": 1}),
        ));
        repository
    }

    #[tokio::test]
    async fn staff_confirm_requires_same_staff() {
        let now = public_now();
        let stripe = fake_stripe();
        // Mismatched user, reason or override refuses before any write;
        // a guest proposal refuses in the staff lane too.
        for mutate in [
            (|authority: &mut PmsStaffBookingAuthority| {
                authority.user_id = "staff-2".into();
            }) as fn(&mut _),
            (|authority: &mut PmsStaffBookingAuthority| {
                authority.reason = "Other reason".into();
            }) as fn(&mut _),
            (|authority: &mut PmsStaffBookingAuthority| {
                authority.override_flag = true;
            }) as fn(&mut _),
        ] {
            let mut repository = staff_refund_repo();
            let quoted = staff_change_quote(
                &mut repository,
                &FakeGuard(None),
                &config(),
                &staff_authority(),
                "cancel",
                &json!({"items": [{"stayId": "stay-1"}]}),
                now,
            )
            .await
            .unwrap();
            assert_eq!(quoted.proposal["refund"], 1_000);
            assert_eq!(quoted.proposal["items"][0]["manualRefund"], 0);
            let mut authority = staff_authority();
            mutate(&mut authority);
            let err = staff_change_confirm(
                &mut repository,
                &stripe,
                &UnavailablePmsBookingStripeReader,
                &ReverseCipher,
                &FakeGuard(None),
                &config(),
                &authority,
                "acme",
                &quoted.token,
                PUBLIC_KEY,
                Some("cancel"),
                now,
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "PMS_PROPOSAL_AUTHORITY");
            assert!(repository.inserted_changes.is_empty());
            assert!(repository.booking_refund_calls.is_empty());
        }
        let mut repository = staff_refund_repo();
        let guest_quoted = public_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            CHANGE_TOKEN,
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap();
        let err = staff_change_confirm(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "acme",
            &guest_quoted.token,
            PUBLIC_KEY,
            Some("cancel"),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_PROPOSAL_AUTHORITY");

        // Matching staff confirm applies inline and reserves the online
        // refund once, with the staff reason and actor.
        let mut repository = staff_refund_repo();
        let quoted = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap();
        let confirmed = staff_change_confirm(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "acme",
            &quoted.token,
            PUBLIC_KEY,
            Some("cancel"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(confirmed.summary.state, "cancelled");
        assert_eq!(settled_stay(&repository).data["state"], "cancelled");
        assert_eq!(
            repository.booking_refund_calls,
            [("pay-1".to_owned(), "stay-1".to_owned(), 1_000)]
        );
        assert_eq!(
            repository.booking_refund_detail,
            [(1_000, "Guest requested".to_owned(), "staff-1".to_owned())]
        );
        let reservation = repository
            .snapshot
            .as_ref()
            .unwrap()
            .records
            .iter()
            .find(|record| record.id == "reservation-1")
            .unwrap();
        let history = reservation.data["history"].as_array().unwrap();
        assert_eq!(history.last().unwrap()["actor"], "staff-1");
        assert!(
            history.last().unwrap()["action"]
                .as_str()
                .unwrap()
                .contains("Guest requested")
        );
    }

    #[tokio::test]
    async fn guest_confirm_still_refuses_staff_proposal() {
        let now = public_now();
        let mut repository = staff_repo("pay_at_hotel");
        let quoted = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap();
        let err = confirm_booking_change(
            &mut repository,
            &fake_stripe(),
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            "acme",
            CHANGE_TOKEN,
            &quoted.token,
            PUBLIC_KEY,
            Some("cancel"),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_PROPOSAL_AUTHORITY");
        assert!(repository.inserted_changes.is_empty());
    }

    #[tokio::test]
    async fn staff_confirm_replay_and_kind() {
        let now = public_now();
        let stripe = fake_stripe();
        let mut repository = staff_repo("pay_at_hotel");
        // Dispatch quote: the forwarded items array issues a staff quote.
        let items = json!([{"stayId": "stay-1"}]);
        let dispatched = staff_booking_change(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "acme",
            "cancel-quote",
            Some(&items),
            None,
            "",
            now,
        )
        .await
        .unwrap();
        let token = match &dispatched {
            StaffBookingChangeOutcome::Quote(quoted) => {
                assert_eq!(quoted.proposal["staff"]["userId"], "staff-1");
                quoted.token.clone()
            }
            StaffBookingChangeOutcome::Confirm(_) => panic!("quote expected"),
        };
        // Dispatch confirm applies; the same key + token replays.
        let dispatched = staff_booking_change(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "acme",
            "cancel-confirm",
            None,
            Some(token.as_str()),
            PUBLIC_KEY,
            now,
        )
        .await
        .unwrap();
        assert!(matches!(dispatched, StaffBookingChangeOutcome::Confirm(_)));
        assert_eq!(settled_stay(&repository).data["state"], "cancelled");
        assert_eq!(repository.inserted_changes.len(), 1);
        let replayed = staff_change_confirm(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "acme",
            &token,
            PUBLIC_KEY,
            Some("cancel"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(replayed.summary.state, "cancelled");
        assert_eq!(repository.inserted_changes.len(), 1);
        assert_eq!(repository.emails.len(), 1);
        // Kind mismatch and empty key refuse before any write.
        let mut repository = staff_repo("pay_at_hotel");
        let quoted = staff_change_quote(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "cancel",
            &json!({"items": [{"stayId": "stay-1"}]}),
            now,
        )
        .await
        .unwrap();
        let err = staff_change_confirm(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "acme",
            &quoted.token,
            PUBLIC_KEY,
            Some("change"),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_PROPOSAL_KIND");
        let err = staff_change_confirm(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "acme",
            &quoted.token,
            "",
            Some("cancel"),
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, public_invalid().code);
        assert!(repository.inserted_changes.is_empty());
        // Unknown dispatch action refuses as an invalid record.
        let err = staff_booking_change(
            &mut repository,
            &stripe,
            &UnavailablePmsBookingStripeReader,
            &ReverseCipher,
            &FakeGuard(None),
            &config(),
            &staff_authority(),
            "acme",
            "refund-quote",
            None,
            None,
            PUBLIC_KEY,
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, record_invalid().code);
    }

    fn access_token() -> String {
        booking_link_token("secret", PmsBookingLinkKind::Access, "token-1")
    }

    fn authorized_repository(mut facts: PmsBookingMailFacts) -> FakeRepository {
        let token = access_token();
        facts.property.config_json = json!({
            "currency": "THB",
            "booking": {"address": "1 River", "contactEmail": "stay@example.com", "contactPhone": "+66", "rateIds": ["rate-1", "rate-2"]}
        })
        .to_string();
        FakeRepository {
            facts: Some(facts),
            access: Some(PmsBookingTokenRef {
                property_id: "property".into(),
                reservation_id: "reservation-1".into(),
            }),
            access_hash: Some(crate::domain::booking::booking_token_hash(&token)),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn public_catalog_keeps_only_approved_images() {
        let mut repository = FakeRepository {
            catalog: PmsBookingCatalog {
                hotels: vec![PmsBookingCatalogRow {
                    id: "property".into(),
                    name: "Riverside".into(),
                    config_json: json!({
                        "currency": "THB", "checkIn": "14:00", "checkOut": "11:00", "timezone": "Asia/Bangkok",
                        "booking": {"description": "d", "images": [{"publicationId": "ok"}, {"publicationId": "no"}], "roomContent": [{"id": "type-1", "images": [{"publicationId": "ok"}]}]}
                    })
                    .to_string(),
                }],
                approved_publications: vec!["ok".into()],
            },
            ..Default::default()
        };
        let catalog = public_catalog(&mut repository).await.unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0]["images"].as_array().unwrap().len(), 1);
        assert_eq!(
            catalog[0]["roomContent"][0]["images"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(catalog[0]["currency"], "THB");
    }

    #[tokio::test]
    async fn manage_booking_projects_summary_flags_rates_and_pending_change() {
        let mut repository = authorized_repository(facts());
        repository.flags = Some(PmsBookingPurchaseFlags {
            new_work: true,
            settle_existing: false,
            history: true,
        });
        repository.manage_refunds = vec![PmsManageRefundRow {
            id: "refund-1".into(),
            amount_minor: 500,
            state: "requested".into(),
            reason: "cancel".into(),
        }];
        repository.manage_documents = vec![PmsManageDocumentRow {
            id: "doc-1".into(),
            kind: "receipt".into(),
            created_at: 42,
        }];
        repository.pending_payment = Some(PmsPendingChangePayment {
            id: "attempt-9".into(),
            expires_at: 9_999,
        });
        repository.manage_rates = vec![
            record(
                "rate-1",
                "rate",
                json!({"active": true, "market": "public", "typeId": "type-1", "name": "Public"}),
            ),
            record(
                "rate-2",
                "rate",
                json!({"active": true, "market": "member", "typeId": "type-1", "name": "Member"}),
            ),
            record(
                "rate-9",
                "rate",
                json!({"active": true, "market": "public", "typeId": "type-1", "name": "Other"}),
            ),
        ];
        let managed = manage_booking(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &access_token(),
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(managed.summary.id, "reservation-1");
        assert_eq!(managed.refund_state.as_deref(), Some("requested"));
        assert_eq!(managed.documents.len(), 1);
        assert_eq!(managed.editable_rates.len(), 1);
        assert_eq!(managed.editable_rates[0].room_name, "Deluxe");
        // total 1000, posted 0, due 1000, advance 0.
        assert_eq!(managed.due_at_hotel, 2_000);
        let pending = managed.pending_change.clone().unwrap();
        assert_eq!(pending.expires_at, 9_999);
        assert_eq!(
            split_booking_link(PmsBookingLinkKind::Payment, &pending.attempt_token)
                .unwrap()
                .0,
            "attempt-9"
        );
        let wire = serde_json::to_value(&managed).unwrap();
        assert_eq!(wire["purchases"]["newWork"], true);
        assert_eq!(wire["refunds"][0]["amount_minor"], 500);
        assert_eq!(wire["dueAtHotel"], 2_000);
    }

    #[tokio::test]
    async fn manage_booking_without_new_work_gates_editable_rates_to_own() {
        let mut repository = authorized_repository(facts());
        repository.flags = Some(PmsBookingPurchaseFlags {
            new_work: false,
            settle_existing: true,
            history: true,
        });
        repository.manage_rates = vec![
            record(
                "rate-1",
                "rate",
                json!({"active": true, "market": "public", "typeId": "type-1", "name": "Public"}),
            ),
            record(
                "rate-2",
                "rate",
                json!({"active": true, "market": "public", "typeId": "type-1", "name": "Second"}),
            ),
        ];
        let managed = manage_booking(
            &mut repository,
            &FakeGuard(None),
            &config(),
            &access_token(),
            1_000,
        )
        .await
        .unwrap();
        // rate-1 is the stay's own rate; rate-2 is published but not own.
        assert_eq!(managed.editable_rates.len(), 1);
        assert_eq!(managed.editable_rates[0].id, "rate-1");
    }

    #[tokio::test]
    async fn recover_queues_access_mail_only_on_match_and_guard_pass() {
        let mut repository = authorized_repository(facts());
        repository.recovery = Some(PmsRecoveryMatch {
            property_id: "property".into(),
            reservation_id: "reservation-1".into(),
        });
        let message = recover_booking_access(
            &mut repository,
            &FakeGuard(None),
            &ReverseCipher,
            &config(),
            "acme",
            " BK-1 ",
            "ADA@example.com",
            "token-2",
            "mail-2",
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(message, BOOKING_RECOVERY_MESSAGE);
        assert_eq!(repository.emails.len(), 1);
        assert_eq!(repository.emails[0].kind, PmsBookingMailKind::Access);
        assert_eq!(repository.tokens.len(), 1);

        // Guard refusal stays silent.
        let mut refused = authorized_repository(facts());
        refused.recovery = Some(PmsRecoveryMatch {
            property_id: "property".into(),
            reservation_id: "reservation-1".into(),
        });
        let message = recover_booking_access(
            &mut refused,
            &FakeGuard(Some("PACKAGE_REQUIRED")),
            &ReverseCipher,
            &config(),
            "acme",
            "BK-1",
            "ada@example.com",
            "token-3",
            "mail-3",
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(message, BOOKING_RECOVERY_MESSAGE);
        assert!(refused.emails.is_empty());

        // No match stays silent.
        let mut unmatched = authorized_repository(facts());
        let message = recover_booking_access(
            &mut unmatched,
            &FakeGuard(None),
            &ReverseCipher,
            &config(),
            "acme",
            "BK-9",
            "ada@example.com",
            "token-4",
            "mail-4",
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(message, BOOKING_RECOVERY_MESSAGE);
        assert!(unmatched.emails.is_empty());
    }

    #[tokio::test]
    async fn guest_document_projects_snapshot_and_refuses_missing() {
        let snapshot = json!({
            "businessDate": "2026-11-10",
            "property": {"name": "Riverside", "currency": "THB"},
            "guest": {"name": "Ada"},
            "guestAccount": {"name": "Ada stay", "due": 250},
            "amount": 1_250,
            "entries": [{"data": {"date": "2026-11-10", "description": "Room", "net": 1000, "service": 0, "tax": 70, "total": 1070}}]
        });
        let mut repository = authorized_repository(facts());
        repository.guest_document = Some(PmsGuestDocumentRow {
            kind: "receipt".into(),
            snapshot_json: snapshot.to_string(),
            created_at: 777,
        });
        let document = guest_booking_document(
            &mut repository,
            &FakeGuard(None),
            &access_token(),
            "doc-1234567890ab",
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(document.number, "PMS-1234567890ab");
        assert_eq!(document.due_at_issue, 250);
        assert_eq!(document.entries.len(), 1);
        assert_eq!(document.entries[0].total, 1_070);

        let mut missing = authorized_repository(facts());
        assert_eq!(
            guest_booking_document(
                &mut missing,
                &FakeGuard(None),
                &access_token(),
                "doc-1",
                1_000,
            )
            .await
            .unwrap_err()
            .code,
            "PMS_DOCUMENT_NOT_FOUND"
        );
    }
}
