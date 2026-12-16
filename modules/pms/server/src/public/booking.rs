//! Native PMS public-booking link and private-mail ports.
//!
//! Composition supplies the current Account session/purchase authority, the
//! runtime secret, the public origin, the provider transport, the at-rest mail
//! cipher and the caller-owned PostgreSQL unit. This module mints no authority,
//! no provider credential, no payment result and no finance posting.
//!
//! Website reservation creation ([`create_public_reservation`]), public
//! quote issuance ([`public_quote`]), public offers
//! ([`public_offers`]), Stripe payment settlement
//! ([`reconcile_booking_payment`]) and its status read
//! ([`booking_payment_status`]) are landed with their PostgreSQL adapter.
//! Composition binds the Stripe checkout creator and reader (including
//! the verified `payment_intent.succeeded` time lookup) and the Finance
//! money capture on the pooled public mounts; the retained new-work /
//! settle-existing purchase wrapper and the snapshot
//! receipt-allocation hydrate step remain caller-side gaps. Change
//! settlement rides the same reconcile when a payment's purpose is
//! `change`; the guest change quote/confirm producers
//! ([`public_change_quote`]/[`confirm_booking_change`]) and the
//! composite [`cancel_public_reservation`] are landed with their
//! PostgreSQL adapter (`pms_w002`–`pms_w004` binds plus the write-context
//! guard). The staff quote/confirm dispatch ([`staff_booking_change`]
//! over [`staff_change_quote`]/[`staff_change_confirm`]) lands with the
//! same bodies behind a proven [`PmsStaffBookingAuthority`]; the guest
//! confirm still refuses any proposal carrying staff authority.
pub use crate::adapters::booking_postgres::{
    PgPmsBookingMailRepository, drain_booking_mail_turn, queue_booking_mail_on_postgres,
};
pub use crate::adapters::quote_postgres::staff_booking_search_on_postgres;
pub use crate::application::booking::{
    BOOKING_RECOVERY_MESSAGE, PUBLIC_BOOKING_ATTEMPT_TTL_MS, PUBLIC_BOOKING_QUOTE_TTL_MS,
    PmsBookingCatalog, PmsBookingCatalogRow, PmsBookingDeliveryReport, PmsBookingMailCipher,
    PmsBookingMailConfig, PmsBookingMailProvider, PmsBookingMailRepository,
    PmsBookingPaymentDrainReport, PmsBookingPurchaseFlags, PmsBookingPurchaseGuard,
    PmsBookingRefundProcessor, PmsBookingSettlementOutcome, PmsGuestDocumentEntry,
    PmsGuestDocumentResponse, PmsGuestDocumentRow, PmsManageBookingResponse, PmsManageDocumentRow,
    PmsManageRate, PmsManageRefundRow, PmsPendingChange, PmsPendingChangePayment, PmsPosConnection,
    PmsPublicBookingAllocationInsert, PmsPublicBookingChangeInsert, PmsPublicBookingChangeLookup,
    PmsPublicBookingChangePaymentInsert, PmsPublicBookingChangeRow, PmsPublicBookingCheckoutFacts,
    PmsPublicBookingCheckoutRequest, PmsPublicBookingCheckoutSession,
    PmsPublicBookingPaymentInsert, PmsPublicBookingPaymentIntentFacts, PmsPublicBookingPaymentRow,
    PmsPublicBookingReceipt, PmsPublicBookingRefundSourceRow, PmsPublicBookingRepository,
    PmsPublicBookingSnapshot, PmsPublicBookingStripe, PmsPublicBookingStripeReader,
    PmsPublicOffersHotel, PmsRecoveryMatch, PmsStaffBookingAuthority, PublicBookingPaymentStatus,
    PublicBookingResponse, PublicChangeQuoteResponse, PublicQuoteResponse,
    StaffBookingChangeOutcome, UnavailablePmsBookingRefundProcessor,
    UnavailablePmsBookingStripeReader, authorize_booking_link, booking_mail_body,
    booking_mail_idempotency_key, booking_management_summary, booking_payment_status,
    booking_rate_limit, cancel_public_reservation, confirm_booking_change,
    create_public_reservation, deliver_booking_emails, drain_pending_booking_payments,
    guest_booking_document, manage_booking, public_catalog, public_change_quote, public_offers,
    public_quote, queue_booking_mail, reconcile_booking_payment, recover_booking_access,
    staff_booking_change, staff_change_confirm, staff_change_quote,
};
pub use crate::application::quote::StaffBookingScope;
pub use crate::application::room_board::PmsBoardFuture;
pub use crate::domain::booking::{
    BLOCKED_MAIL_CODES, DEFAULT_RATE_LIMIT, DELIVERY_BATCH, MAIL_BLOCK_RETRY_MS, MAIL_LEASE_MS,
    MAIL_RETRY_CAP_MS, MAX_MAIL_ATTEMPTS, MAX_SUMMARY_ACCOUNTS, MAX_SUMMARY_ENTRIES,
    MAX_SUMMARY_ROOMS, MAX_TOKEN_LEN, PmsBookingCancellation, PmsBookingDeliveryOutcome,
    PmsBookingEmailClaim, PmsBookingEmailRow, PmsBookingGuest, PmsBookingHotel, PmsBookingLinkKind,
    PmsBookingMailFacts, PmsBookingMailKind, PmsBookingMailPayload, PmsBookingQueuedMail,
    PmsBookingSummary, PmsBookingSummaryRoom, PmsBookingTokenRef, PmsBookingTokenRow,
    RATE_LIMIT_CLEANUP_BUCKETS, RATE_WINDOW_MS, TOKEN_TTL_MS, blocked_mail_code,
    booking_link_token, booking_mail_payload, booking_mail_subject, booking_public_url,
    booking_summary, booking_token_hash, cancellation_eligibility, delivery_failure_outcome,
    delivery_retry_outcome, encode_uri_component, mail_lease_deadline, normalize_recovery_email,
    rate_limit_bucket, rate_limit_exceeded, sign_booking_value, split_booking_link,
    stale_rate_limit_bucket, validate_presented_token, verify_booking_link,
};
