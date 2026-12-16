//! Native PMS room-board and front-desk HTTP assembly. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the PMS
//! workspace, staff and package entitlement facts.
use crate::business_http::BusinessScopeSlugs;
use crate::pms_night_audit_guard::precompute_night_guard;
use crate::pms_staff_directory::precompute_staff_directory;
use crate::pms_workspace_facts::precompute_workspace_cross_owner;
use base64::{engine::general_purpose::STANDARD, Engine};
use erpx_commercial_server::public::capability_decision::{
    purchased_accesses, PgCapabilityDecisionReader, PurchasedAccess,
};
use erpx_commercial_server::public::purchases::{
    current_package_catalogue, PackageEnforcementMode,
};
use erpx_finance_server::public::money_snapshot::{
    lock_money_snapshot_sources, MoneySnapshotInput,
};
use erpx_finance_server::public::pms_money_capture::{
    FinancePmsMoneyCaptureRepository, PgFinancePmsMoneyCapture,
};
use erpx_finance_server::public::{
    embedded_currency_rules, prepare_journal, FinanceActor, FinanceCollation, JournalAuthority,
    JournalDraft, JournalError, JournalLineInput, JournalStatus, PgJournalPreparation,
    PgJournalStore,
};
use erpx_identity_access_server::public::{
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
    AccountPolicy, DeviceProof, RequestAudience,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis,
};
use erpx_pms_server::public::booking::{
    booking_payment_status, booking_rate_limit, cancel_public_reservation, confirm_booking_change,
    create_public_reservation, drain_pending_booking_payments, guest_booking_document,
    manage_booking, public_catalog, public_change_quote, public_offers, public_quote,
    queue_booking_mail_on_postgres, reconcile_booking_payment, recover_booking_access,
    staff_booking_search_on_postgres, staff_change_confirm, staff_change_quote,
    PgPmsBookingMailRepository, PmsBookingCatalog, PmsBookingEmailClaim, PmsBookingEmailRow,
    PmsBookingMailCipher, PmsBookingMailConfig, PmsBookingMailFacts, PmsBookingMailKind,
    PmsBookingMailRepository, PmsBookingPaymentDrainReport, PmsBookingPurchaseGuard,
    PmsBookingSettlementOutcome, PmsBookingTokenRef, PmsBookingTokenRow, PmsGuestDocumentResponse,
    PmsManageBookingResponse, PmsPosConnection, PmsPublicBookingAllocationInsert,
    PmsPublicBookingChangeInsert, PmsPublicBookingChangeLookup,
    PmsPublicBookingChangePaymentInsert, PmsPublicBookingChangeRow, PmsPublicBookingCheckoutFacts,
    PmsPublicBookingCheckoutRequest, PmsPublicBookingCheckoutSession,
    PmsPublicBookingPaymentInsert, PmsPublicBookingPaymentIntentFacts, PmsPublicBookingPaymentRow,
    PmsPublicBookingReceipt, PmsPublicBookingRefundSourceRow, PmsPublicBookingRepository,
    PmsPublicBookingSnapshot, PmsPublicBookingStripe, PmsPublicBookingStripeReader,
    PmsPublicOffersHotel, PmsStaffBookingAuthority, PublicBookingPaymentStatus,
    PublicBookingResponse, PublicChangeQuoteResponse, PublicQuoteResponse,
    StaffBookingChangeOutcome, StaffBookingScope, UnavailablePmsBookingRefundProcessor,
};
use erpx_pms_server::public::cashier::{
    decode_cashier_command, lock_cashier_sources, pms_cashier, PgPmsCashierRepository,
    PmsCashierActor, PmsCashierCommand, PmsCashierEffectsOut, PmsCashierHttpBackend,
    PmsCashierHttpCommandRequest, PmsCashierHttpContext, PmsCashierHttpFuture,
    PmsCashierHttpResponse, PmsCashierProperty,
};
use erpx_pms_server::public::front_desk::{
    lock_front_desk_sources, pms_front_desk, PgPmsFrontDeskRead, PmsFrontDeskSelection,
};
use erpx_pms_server::public::guest_account::{
    decode_guest_account_command, lock_guest_account_sources, pms_guest_account,
    PgPmsGuestAccountRepository, PmsGuestAccountActor, PmsGuestAccountCommand,
    PmsGuestAccountHttpBackend, PmsGuestAccountHttpCommandRequest, PmsGuestAccountHttpContext,
    PmsGuestAccountHttpFuture, PmsGuestAccountHttpResponse, PmsGuestAccountOperation,
};
use erpx_pms_server::public::money_capture::PmsMoneyQuote;
use erpx_pms_server::public::night_audit::{
    decode_night_audit_command, lock_night_audit_sources, pms_night_audit,
    PgPmsNightAuditRepository, PmsNightAuditActor, PmsNightAuditCommand, PmsNightAuditHttpBackend,
    PmsNightAuditHttpCommandRequest, PmsNightAuditHttpContext, PmsNightAuditHttpFuture,
    PmsNightAuditHttpResponse,
};
use erpx_pms_server::public::payment_status::{
    pms_payment_status, PgPmsPaymentStatusRead, PmsPaymentStatusFacts, PmsPaymentStatusFuture,
    PmsPaymentStatusHttpBackend, PmsPaymentStatusRequest, PmsPaymentStatusView,
};
use erpx_pms_server::public::pms_http::{
    PmsHttpBackend, PmsHttpBookingDrainRequest, PmsHttpBookingPaymentStatusRequest,
    PmsHttpBookingReconcileRequest, PmsHttpCreateReservationRequest, PmsHttpFrontDeskRequest,
    PmsHttpFuture, PmsHttpPublicCancelRequest, PmsHttpPublicCatalogRequest,
    PmsHttpPublicChangeConfirmRequest, PmsHttpPublicChangeQuoteRequest,
    PmsHttpPublicDocumentRequest, PmsHttpPublicManageRequest, PmsHttpPublicOffersRequest,
    PmsHttpPublicQuoteRequest, PmsHttpPublicRateLimitRequest, PmsHttpPublicRecoverRequest,
    PmsHttpReadRequest, PmsHttpRefundContextRequest, PmsHttpRefundRequest, PmsHttpResponse,
    PmsHttpStaffBookingChangeRequest, PmsHttpStaffBookingSearchRequest, PmsHttpStripeRefundRequest,
    PmsHttpWorkspaceCommandRequest, PmsHttpWorkspaceRequest, PmsRefundContextSelection,
    PmsWorkspaceSelection,
};
use erpx_pms_server::public::pms_workspace::{
    gates, pms_workspace, PgPmsWorkspaceRead, PmsWorkspaceCrossOwner, PmsWorkspaceRepository,
};
use erpx_pms_server::public::refund::{
    approve_refund, parse_parts, recover_receipt, refunds_for_finance, request_refund,
    retry_refund, settle_refund, PgPmsRefundRepository, PmsBoardFuture, PmsPosting, PmsPostingLine,
    PmsProviderReceipt, PmsProviderRefund, PmsRefundEffects, PmsRefundEffectsOut, PmsRefundMail,
    PmsRefundPart, PmsRefundPayment, PmsRefundProperty, PmsRefundProvider, PmsRefundPurchaseGuard,
    PmsRefundRepository, PmsRefundRequest, PmsRefundResult, PmsRefundSelection,
};
use erpx_pms_server::public::report::{
    pms_range_report, pms_report_entries, PgPmsReportRead, PmsReportEntries,
    PmsReportEntriesRequest, PmsReportHttpBackend, PmsReportHttpFuture, PmsReportHttpResponse,
    PmsReportRange, PmsReportRangeRequest,
};
use erpx_pms_server::public::reservation::{
    invalid as reservation_invalid, lock_reservation_sources, pms_reservation,
    PgPmsReservationRepository, PmsReservationActor, PmsReservationCancelInput,
    PmsReservationChangeInput, PmsReservationCommand, PmsReservationCommandInput,
    PmsReservationCreateInput, PmsReservationGuestInput, PmsReservationHttpBackend,
    PmsReservationHttpCommandRequest, PmsReservationHttpContext, PmsReservationHttpFuture,
    PmsReservationHttpResponse, PmsReservationLine, PmsReservationOperation,
};
use erpx_pms_server::public::room_board::{
    not_found as pms_property_not_found, pms_room_board, validate_properties, PgPmsBoardRead,
    PmsBoardActor, PmsBoardEntitlement, PmsBoardEntitlementPort, PmsBoardRepository,
    PmsBoardSelection, PmsPropertyRow, PmsRecord,
};
use erpx_pms_server::public::room_command::{
    decode_room_command, lock_room_command_sources, pms_room_command, PgPmsRoomCommandRepository,
    PmsRoomAssigneeScopePort, PmsRoomCommandActor, PmsRoomCommandHttpBackend,
    PmsRoomCommandHttpCommandRequest, PmsRoomCommandHttpContext, PmsRoomCommandHttpFuture,
    PmsRoomCommandHttpResponse, PmsRoomCommandInput,
};
use erpx_pms_server::public::stay_room::{
    decode_stay_room_command, lock_stay_room_sources, pms_stay_room, PgPmsStayRoomRepository,
    PmsStayRoomActor, PmsStayRoomCommand, PmsStayRoomEntitlement, PmsStayRoomEntitlementPort,
    PmsStayRoomHttpBackend, PmsStayRoomHttpCommandRequest, PmsStayRoomHttpContext,
    PmsStayRoomHttpFuture, PmsStayRoomHttpResponse,
};
use erpx_pms_server::public::guest::{
    PgPmsGuestRepository, PmsGuestActor, PmsGuestCommand, PmsGuestHttpResponse,
    decode_guest_command, lock_guest_sources, pms_guest,
};
use erpx_pms_server::public::inventory::{
    PgPmsInventoryRepository, PmsInventoryActor, PmsInventoryCommand, PmsInventoryHttpResponse,
    decode_inventory_command, lock_inventory_sources, pms_inventory,
};
use erpx_pms_server::public::records::{
    PgPmsRecordsRepository, PmsRecordsActor, PmsRecordsCommand, PmsRecordsHttpResponse,
    decode_records_command, lock_records_sources, pms_records,
};
use erpx_pms_server::public::property::{
    PgPmsPropertyPorts, PgPmsPropertyRepository, PmsPropertyActor, PmsPropertyCommand,
    PmsPropertyHttpResponse, decode_property_command, lock_property_sources, pms_property,
};
use erpx_pms_server::public::stay_lifecycle::{
    PgPmsStayLifecycleRepository, PmsStayLifecycleActor, PmsStayLifecycleCommand,
    PmsStayLifecycleEntitlementPort, PmsStayLifecycleHttpResponse, decode_stay_lifecycle_command,
    lock_stay_lifecycle_sources, pms_stay_lifecycle,
};
use erpx_pms_server::public::stripe_payment::{
    CounterIntentFacts, CounterPaymentProvider, CounterPaymentRow, CounterPurchaseGuard,
    CounterRefundFacts, PgPmsCounterPaymentRepository,
};
use erpx_pms_server::public::stripe_refund::{
    approve_stripe_refund, recover_stripe_refund, request_stripe_refund,
    PgPmsStripeRefundPurchaseGuard, PgPmsStripeRefundRepository, PmsStripeRefundEffectsPoster,
    PmsStripeRefundRepository, StripeRefundApproveFacts,
};
use erpx_pos_server::public::stripe::StripeMode;
use erpx_pos_server::public::stripe_provider::{
    StripeApiClient, StripeHttpMethod, StripeProviderPort, StripeProviderRequest,
};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PMS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_UNAVAILABLE",
        "The PMS workspace is unavailable.",
    )
}

/// Existing fail-closed code for refund actions whose verified provider
/// transport is not yet usable from composition (see `PmsRefundProviderImpl`).
fn refund_provider_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_REFUND_UNAVAILABLE",
        "The native Stripe refund provider is unavailable.",
    )
}

/// Fail-closed code for booking Stripe settlement reads whose configured
/// POS credential is absent for the attempt's mode (see
/// `PmsBookingStripeReaderImpl`); matches the owner port's unavailable code.
fn booking_stripe_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_STRIPE_UNAVAILABLE",
        "Booking payment status needs the Stripe reader port.",
    )
}

fn refund_command_invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_REFUND_COMMAND_INVALID",
        "Use one bounded booking refund command.",
    )
}

fn refund_field<'a>(command: &'a Value, key: &str) -> Result<&'a str, BusinessError> {
    command
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(refund_command_invalid)
}

/// One refund outcome as HTTP data: the retained `{id,state,...}` result plus
/// the declarative Finance effects (already posted before commit by
/// `PmsService::refund`; the TS transport returns only `{id,state}`).
fn refund_outcome_value(result: &PmsRefundResult, effects: &PmsRefundEffectsOut) -> Value {
    let mut value = serde_json::to_value(result).unwrap_or(Value::Null);
    if let Value::Object(fields) = &mut value {
        let mut effects_value = serde_json::Map::new();
        effects_value.insert(
            "postings".into(),
            serde_json::to_value(&effects.postings).unwrap_or(Value::Null),
        );
        effects_value.insert(
            "documents".into(),
            serde_json::to_value(&effects.documents).unwrap_or(Value::Null),
        );
        fields.insert("effects".into(), Value::Object(effects_value));
    }
    value
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct PmsSources;

impl HoldingWorkSourcePreparation for PmsSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_front_desk_sources(c).await })
    }
}

#[derive(Clone, Copy)]
struct PmsGuestAccountSources;

impl HoldingWorkSourcePreparation for PmsGuestAccountSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_guest_account_sources(c).await })
    }
}

#[derive(Clone, Copy)]
struct PmsCashierSources;

impl HoldingWorkSourcePreparation for PmsCashierSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_cashier_sources(c).await })
    }
}
#[derive(Clone, Copy)]
struct PmsStayLifecycleSources;

impl HoldingWorkSourcePreparation for PmsStayLifecycleSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_stay_lifecycle_sources(c).await })
    }
}
#[derive(Clone, Copy)]
struct PmsGuestSources;

impl HoldingWorkSourcePreparation for PmsGuestSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_guest_sources(c).await })
    }
}
#[derive(Clone, Copy)]
struct PmsInventorySources;

impl HoldingWorkSourcePreparation for PmsInventorySources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_inventory_sources(c).await })
    }
}
#[derive(Clone, Copy)]
struct PmsRecordsSources;

impl HoldingWorkSourcePreparation for PmsRecordsSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_records_sources(c).await })
    }
}
#[derive(Clone, Copy)]
struct PmsPropertySources;

impl HoldingWorkSourcePreparation for PmsPropertySources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_property_sources(c).await })
    }
}

/// Stay-lifecycle settlement entitlement: same disabled contract as the
/// stay-room family (no enforced package document for PMS today).
struct PmsStayLifecycleEntitlementImpl;

impl PmsStayLifecycleEntitlementPort for PmsStayLifecycleEntitlementImpl {
    type Error = BusinessError;
    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsStayRoomEntitlement, Self::Error>
    {
        Box::pin(async {
            Ok(PmsStayRoomEntitlement {
                enforced: false,
                settle_existing_allowed: true,
            })
        })
    }
}

#[derive(Clone, Copy)]
struct PmsReservationSources;

impl HoldingWorkSourcePreparation for PmsReservationSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_reservation_sources(c).await })
    }
}

#[derive(Clone, Copy)]
struct PmsRoomCommandSources;

impl HoldingWorkSourcePreparation for PmsRoomCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_room_command_sources(c).await })
    }
}

#[derive(Clone, Copy)]
struct PmsNightAuditSources;

impl HoldingWorkSourcePreparation for PmsNightAuditSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_night_audit_sources(c).await })
    }
}

/// Assignment-scope fact resolved by composition in the same serializable
/// snapshot as the PMS unit. The retained `readAssignments2` is a read-only
/// Identity fact; the PMS adapter never claims Identity authority.
struct PmsRoomAssigneeScope(bool);

impl PmsRoomAssigneeScopePort for PmsRoomAssigneeScope {
    type Error = BusinessError;
    fn assignee_in_scope<'a>(
        &'a mut self,
        _company_id: &'a str,
        _branch_id: &'a str,
        _assignee_id: &'a str,
        _now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, bool, Self::Error> {
        let allowed = self.0;
        Box::pin(async move { Ok(allowed) })
    }
}

#[derive(Clone, Copy)]
struct PmsStayRoomSources;

impl HoldingWorkSourcePreparation for PmsStayRoomSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_stay_room_sources(c).await })
    }
}

/// Commercial `pms.front-desk` settlement entitlement. The current runtime has
/// no enforced package document for PMS, so this preserves the retained
/// disabled contract instead of inventing a grant. A configured enforcement
/// mode must replace it through the Commercial capability-decision port.
struct PmsStayRoomEntitlementImpl;

impl PmsStayRoomEntitlementPort for PmsStayRoomEntitlementImpl {
    type Error = BusinessError;
    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsStayRoomEntitlement, Self::Error>
    {
        Box::pin(async {
            Ok(PmsStayRoomEntitlement {
                enforced: false,
                settle_existing_allowed: true,
            })
        })
    }
}

#[derive(Clone, Copy)]
struct PmsRefundSources;

/// Pre-snapshot fence for the booking-refund tables. The PMS owner exports
/// no `lock_refund_sources`, so composition takes the same reviewed fence
/// shape as `lock_stay_room_sources` (`SHARE ROW EXCLUSIVE ... NOWAIT` over
/// a serializable unit) across every table `PgPmsRefundRepository` touches;
/// NOWAIT contention maps to the caller-retryable
/// `PRE_SNAPSHOT_LOCK_CONTENDED`.
impl HoldingWorkSourcePreparation for PmsRefundSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if !c.is_in_transaction() {
                return Err(PersistenceError::new("PMS_REFUND_TRANSACTION_REQUIRED").into());
            }
            if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *c)
                .await?
                != "serializable"
            {
                return Err(PersistenceError::new("PMS_REFUND_SERIALIZABLE_REQUIRED").into());
            }
            sqlx::query(
                "LOCK TABLE pms_properties,pms_records,pms_booking_payments,\
                 pms_booking_refund_requests,pms_booking_allocations,\
                 pms_booking_refund_attempts IN SHARE ROW EXCLUSIVE MODE NOWAIT",
            )
            .execute(&mut *c)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
            Ok(())
        })
    }
}

#[derive(Clone, Copy)]
struct PmsStripeRefundSources;

/// Pre-snapshot fence for the counter-Stripe refund tables. The PMS owner
/// exports no `lock_stripe_refund_sources`, so composition takes the same
/// reviewed fence shape as `PmsRefundSources` above (`SHARE ROW EXCLUSIVE
/// ... NOWAIT` over a serializable unit) across every table
/// `PgPmsStripeRefundRepository` touches (`pms_stripe_payments`,
/// `pms_properties`, `pms_records`); NOWAIT contention maps to the
/// caller-retryable `PRE_SNAPSHOT_LOCK_CONTENDED`.
impl HoldingWorkSourcePreparation for PmsStripeRefundSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if !c.is_in_transaction() {
                return Err(PersistenceError::new("PMS_REFUND_TRANSACTION_REQUIRED").into());
            }
            if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *c)
                .await?
                != "serializable"
            {
                return Err(PersistenceError::new("PMS_REFUND_SERIALIZABLE_REQUIRED").into());
            }
            sqlx::query(
                "LOCK TABLE pms_properties,pms_records,pms_stripe_payments \
                 IN SHARE ROW EXCLUSIVE MODE NOWAIT",
            )
            .execute(&mut *c)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
            Ok(())
        })
    }
}

/// Settle-existing purchase guard for refund approval/settle/retry/recovery.
/// No enforced package document exists for this capability yet, so this
/// preserves the retained disabled contract
/// (`settle_existing_allowed: true`), exactly like
/// `PmsStayRoomEntitlementImpl`; a configured enforcement mode must replace
/// it through the Commercial capability-decision port.
struct PmsRefundPurchaseGuardImpl;

impl PmsRefundPurchaseGuard for PmsRefundPurchaseGuardImpl {
    fn require_settle_existing<'a>(
        &'a self,
        _property_id: &'a str,
        _permission: Option<&'a str>,
        _now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

/// Counter-Stripe refund purchase guard (TS `requirePmsCounterPurchase` /
/// `withPmsCounterPurchasedTransaction`, `adapters/counter-purchase-boundary.ts`:
/// disabled mode returns immediately; enforced mode checks the
/// `pms.guest-accounts`/`finance.hotel-posting` settle-existing capabilities
/// and re-asserts the actor permission). No enforced package document or
/// capability-decision facts are bound for this capability yet, so this
/// preserves the retained disabled contract exactly like
/// `PmsRefundPurchaseGuardImpl` above; permission authority is enforced by
/// the authorizer `WorkAuthorizationRequest` plus the domain actor checks.
/// A configured enforcement mode must replace it through the Commercial
/// capability-decision port.
struct PmsCounterPurchaseGuardImpl;

impl CounterPurchaseGuard for PmsCounterPurchaseGuardImpl {
    fn require_purchase<'a>(
        &'a self,
        _company_id: &'a str,
        _property_id: Option<&'a str>,
        _permission: Option<&'a str>,
        _now: i64,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

/// Verified Stripe provider for counter-Stripe refund recovery over the POS
/// `StripeApiClient` transport (the same client TS `stripeCall` wraps, with
/// the per-mode secret pair from `stripe_clients_from_env`). Recovery only
/// reads the existing provider refund (`GET refunds/{id}`, TS
/// `recoverPmsStripeRefund`); creation/intent/cancel belong to the
/// not-yet-wired counter create/process/drain legs and fail closed with
/// `PMS_REFUND_UNAVAILABLE` — no provider fact is ever minted here. A mode
/// without a configured client likewise fails closed.
struct PmsCounterStripeProviderImpl {
    test: Option<Arc<StripeApiClient>>,
    live: Option<Arc<StripeApiClient>>,
}

impl PmsCounterStripeProviderImpl {
    fn new() -> Self {
        let (test, live) = stripe_clients_from_env();
        Self { test, live }
    }

    fn client(&self, livemode: bool) -> Option<&Arc<StripeApiClient>> {
        if livemode {
            self.live.as_ref()
        } else {
            self.test.as_ref()
        }
    }

    async fn get(&self, row: &CounterPaymentRow, path: String) -> Result<Value, BusinessError> {
        let client = self
            .client(row.livemode)
            .ok_or_else(refund_provider_unavailable)?;
        let request = StripeProviderRequest {
            mode: if row.livemode {
                StripeMode::Live
            } else {
                StripeMode::Test
            },
            method: StripeHttpMethod::Get,
            path,
            account_id: Some(row.account_id.clone()),
            idempotency_key: None,
            form: vec![],
        };
        client.execute(&request).await
    }
}

impl CounterPaymentProvider for PmsCounterStripeProviderImpl {
    fn create_promptpay<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
        Box::pin(async { Err(refund_provider_unavailable()) })
    }

    fn intent<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
        Box::pin(async { Err(refund_provider_unavailable()) })
    }

    fn cancel_intent<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async { Err(refund_provider_unavailable()) })
    }

    fn create_refund<'a>(
        &'a self,
        _row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
        Box::pin(async { Err(refund_provider_unavailable()) })
    }

    fn provider_refund<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
        refund_id: &'a str,
    ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
        Box::pin(async move {
            let value = self.get(row, format!("refunds/{refund_id}")).await?;
            let text = |key: &str| {
                value
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|field| !field.is_empty())
                    .map(str::to_owned)
            };
            let mut metadata = BTreeMap::new();
            if let Some(fields) = value.get("metadata").and_then(Value::as_object) {
                for (key, field) in fields {
                    if let Some(field) = field.as_str() {
                        metadata.insert(key.clone(), field.to_owned());
                    }
                }
            }
            Ok(CounterRefundFacts {
                id: text("id").unwrap_or_else(|| refund_id.to_owned()),
                // Absent status stays empty: the domain failed-recovery leg
                // folds it to `PMS_REFUND_PROVIDER_PENDING`, as TS folds a
                // missing provider status.
                status: text("status").unwrap_or_default(),
                amount: value.get("amount").and_then(Value::as_i64),
                metadata,
            })
        })
    }
}

/// Refund mail queue port. The trait carries only reservation/holding_slug
/// (no property id, config or connection), while the retained
/// `queue_booking_mail` semantics (one sealed private-link mail written in
/// the caller's unit) need all three, and the refund repository borrows the
/// unit connection for the whole settle call. So this port only records the
/// queued intents in order; `PmsService::refund` drains them onto the same
/// connection after the repository is dropped and before commit (see the
/// settle arm), so a mail/config failure still rolls back the settlement
/// instead of dropping the guest notice silently.
struct PmsRefundMailImpl {
    queued: Mutex<Vec<(String, String)>>,
}

impl PmsRefundMailImpl {
    fn new() -> Self {
        Self {
            queued: Mutex::new(Vec::new()),
        }
    }

    fn drain(&self) -> Result<Vec<(String, String)>, BusinessError> {
        let mut queued = self
            .queued
            .lock()
            .map_err(|_| refund_provider_unavailable())?;
        Ok(std::mem::take(&mut *queued))
    }
}

impl PmsRefundMail for PmsRefundMailImpl {
    fn queue_refund<'a>(
        &'a self,
        reservation_id: &'a str,
        holding_slug: &'a str,
        _now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async move {
            self.queued
                .lock()
                .map_err(|_| refund_provider_unavailable())?
                .push((reservation_id.to_owned(), holding_slug.to_owned()));
            Ok(())
        })
    }
}

/// Original-payment mismatch at the provider boundary (owner trait contract
/// for `create_refund`): the PaymentIntent did not succeed, or its amount or
/// `pms_booking_payment_id` metadata is not this booking payment.
fn refund_payment_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_REFUND_PAYMENT_MISMATCH",
        "Original payment does not match the booking payment.",
    )
}

/// Map one Stripe refund object to the owner provider facts. The domain
/// settle match re-validates amount/currency/metadata, so a malformed
/// provider object fails closed here and never mints a result.
fn map_provider_refund(value: &Value) -> Result<PmsProviderRefund, BusinessError> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .filter(|field| !field.is_empty())
            .map(str::to_owned)
    };
    // Owner trait contract: payment_id is the `pms_booking_payment_id`
    // metadata (the PMS booking payment row id), never the Stripe
    // PaymentIntent id — the domain settle match compares that metadata
    // to the booking payment id, so a PaymentIntent id mismatches every
    // real refund. Missing/empty metadata stays None and fails closed.
    let payment_id = value
        .get("metadata")
        .and_then(|metadata| metadata.get("pms_booking_payment_id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    Ok(PmsProviderRefund {
        id: text("id").ok_or_else(refund_provider_unavailable)?,
        amount: value
            .get("amount")
            .and_then(Value::as_i64)
            .ok_or_else(refund_provider_unavailable)?,
        currency: text("currency"),
        status: text("status").ok_or_else(refund_provider_unavailable)?,
        payment_id,
        request_id: value
            .get("metadata")
            .and_then(|metadata| metadata.get("pms_booking_refund_id"))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
    })
}

/// Real Stripe refund provider over the POS `StripeApiClient` transport (the
/// same client the booking reader and TS `stripeCall` wrap), with the
/// per-mode secret pair from `stripe_clients_from_env`; a mode without a
/// configured client fails closed and mints no provider fact. The PMS facts
/// mapping follows the owner trait contract exactly: checkout session →
/// PaymentIntent verification before create, latest-charge PromptPay,
/// verified receipt time from the retained row value, publishable metadata
/// plus the caller idempotency key, and `instructions_email` only for
/// PromptPay. Guest e-mail is a read-only PMS fact read through the bound
/// Holding pool (`load_mail_facts`, the booking-mail fact source); without
/// a bound pool it fails closed.
struct PmsRefundProviderImpl {
    test: Option<Arc<StripeApiClient>>,
    live: Option<Arc<StripeApiClient>>,
    pool: Option<DatabasePool>,
}

impl PmsRefundProviderImpl {
    fn new(pool: Option<DatabasePool>) -> Self {
        let (test, live) = stripe_clients_from_env();
        Self { test, live, pool }
    }

    fn client(&self, livemode: bool) -> Option<&Arc<StripeApiClient>> {
        if livemode {
            self.live.as_ref()
        } else {
            self.test.as_ref()
        }
    }

    fn request(
        livemode: bool,
        method: StripeHttpMethod,
        path: String,
        account_id: &str,
        idempotency_key: Option<String>,
        form: Vec<(String, String)>,
    ) -> StripeProviderRequest {
        StripeProviderRequest {
            mode: if livemode {
                StripeMode::Live
            } else {
                StripeMode::Test
            },
            method,
            path,
            account_id: Some(account_id.to_owned()),
            idempotency_key,
            form,
        }
    }

    async fn get(&self, payment: &PmsRefundPayment, path: String) -> Result<Value, BusinessError> {
        let client = self
            .client(payment.livemode)
            .ok_or_else(refund_provider_unavailable)?;
        let request = Self::request(
            payment.livemode,
            StripeHttpMethod::Get,
            path,
            &payment.account_id,
            None,
            vec![],
        );
        client.execute(&request).await
    }

    /// Paid Checkout session facts: `payment_status == paid` plus the
    /// PaymentIntent id (string or expanded object).
    async fn session(
        &self,
        payment: &PmsRefundPayment,
    ) -> Result<(bool, Option<String>), BusinessError> {
        let checkout_id = payment
            .checkout_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or_else(refund_provider_unavailable)?;
        let value = self
            .get(payment, format!("checkout/sessions/{checkout_id}"))
            .await?;
        let paid = value.get("payment_status").and_then(Value::as_str) == Some("paid");
        let intent_id = match value.get("payment_intent") {
            Some(Value::String(id)) if !id.is_empty() => Some(id.clone()),
            Some(Value::Object(intent)) => intent
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
            _ => None,
        };
        Ok((paid, intent_id))
    }

    async fn payment_intent(
        &self,
        payment: &PmsRefundPayment,
        intent_id: &str,
    ) -> Result<Value, BusinessError> {
        self.get(payment, format!("payment_intents/{intent_id}"))
            .await
    }
}

impl PmsRefundProvider for PmsRefundProviderImpl {
    fn provider_refund<'a>(
        &'a self,
        payment: &'a PmsRefundPayment,
        refund_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsProviderRefund, BusinessError>
    {
        Box::pin(async move {
            let value = self.get(payment, format!("refunds/{refund_id}")).await?;
            map_provider_refund(&value)
        })
    }

    fn create_refund<'a>(
        &'a self,
        payment: &'a PmsRefundPayment,
        request: &'a PmsRefundRequest,
        _part: &'a [PmsRefundPart],
        promptpay: bool,
        email: &'a str,
        idempotency_key: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsProviderRefund, BusinessError>
    {
        Box::pin(async move {
            let client = self
                .client(payment.livemode)
                .ok_or_else(refund_provider_unavailable)?;
            let (_, intent_id) = self.session(payment).await?;
            let intent_id = intent_id.ok_or_else(refund_payment_mismatch)?;
            let intent = self.payment_intent(payment, &intent_id).await?;
            if intent.get("status").and_then(Value::as_str) != Some("succeeded")
                || intent.get("amount_received").and_then(Value::as_i64)
                    != Some(payment.amount_minor)
                || intent
                    .get("metadata")
                    .and_then(|metadata| metadata.get("pms_booking_payment_id"))
                    .and_then(Value::as_str)
                    != Some(payment.id.as_str())
            {
                return Err(refund_payment_mismatch());
            }
            let mut form = vec![
                ("payment_intent".to_owned(), intent_id),
                ("amount".to_owned(), request.amount_minor.to_string()),
                (
                    "metadata[pms_booking_payment_id]".to_owned(),
                    payment.id.clone(),
                ),
                (
                    "metadata[pms_booking_refund_id]".to_owned(),
                    request.id.clone(),
                ),
            ];
            if promptpay {
                form.push(("instructions_email".to_owned(), email.to_owned()));
            }
            let provider_request = Self::request(
                payment.livemode,
                StripeHttpMethod::Post,
                "refunds".to_owned(),
                &payment.account_id,
                Some(idempotency_key.to_owned()),
                form,
            );
            let value = client.execute(&provider_request).await?;
            map_provider_refund(&value)
        })
    }

    fn promptpay<'a>(
        &'a self,
        payment: &'a PmsRefundPayment,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let retained: Vec<String> = serde_json::from_str::<Vec<Value>>(&payment.methods_json)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            if retained.len() == 1 && retained[0] == "promptpay" {
                return Ok(true);
            }
            let (_, intent_id) = self.session(payment).await?;
            let Some(intent_id) = intent_id else {
                return Ok(false);
            };
            let intent = self.payment_intent(payment, &intent_id).await?;
            let charge_type = match intent.get("latest_charge") {
                Some(Value::String(charge_id)) => {
                    let charge = self.get(payment, format!("charges/{charge_id}")).await?;
                    charge
                        .get("payment_method_details")
                        .and_then(|details| details.get("type"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                }
                Some(Value::Object(charge)) => charge
                    .get("payment_method_details")
                    .and_then(|details| details.get("type"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                _ => None,
            };
            Ok(charge_type.as_deref() == Some("promptpay"))
        })
    }

    fn receipt<'a>(
        &'a self,
        payment: &'a PmsRefundPayment,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsProviderReceipt, BusinessError>
    {
        Box::pin(async move {
            let (paid, intent_id) = self.session(payment).await?;
            let intent_id = intent_id.ok_or_else(refund_payment_mismatch)?;
            let intent = self.payment_intent(payment, &intent_id).await?;
            // Verified completion time (retained rule, mirroring
            // `PmsBookingStripeReaderImpl::verified_payment_time`): the
            // retained row value when safe, otherwise pending — never a
            // local receipt/redirect time and never the PI `created` time.
            let succeeded_at = match payment.provider_succeeded_at {
                Some(value) if value > 0 => value,
                _ => {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "PMS_SUCCESS_TIME_PENDING",
                        "Waiting for verified provider completion time",
                    ));
                }
            };
            Ok(PmsProviderReceipt {
                session_paid: paid,
                payment_intent_id: intent_id,
                succeeded: intent.get("status").and_then(Value::as_str) == Some("succeeded"),
                amount_received: intent
                    .get("amount_received")
                    .and_then(Value::as_i64)
                    .ok_or_else(refund_provider_unavailable)?,
                currency: intent
                    .get("currency")
                    .and_then(Value::as_str)
                    .ok_or_else(refund_provider_unavailable)?
                    .to_owned(),
                payment_id: intent
                    .get("metadata")
                    .and_then(|metadata| metadata.get("pms_booking_payment_id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                succeeded_at,
            })
        })
    }

    fn guest_email<'a>(
        &'a self,
        payment: &'a PmsRefundPayment,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, String, BusinessError> {
        Box::pin(async move {
            let Some(pool) = &self.pool else {
                return Err(refund_provider_unavailable());
            };
            let mut connection = pool
                .raw()
                .acquire()
                .await
                .map_err(|_| refund_provider_unavailable())?;
            let mut repository = PgPmsBookingMailRepository::new(&mut *connection);
            let facts = repository
                .load_mail_facts(&payment.property_id, &payment.reservation_id)
                .await
                .map_err(business)?;
            facts
                .guest
                .data
                .get("email")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|email| !email.is_empty())
                .map(str::to_owned)
                .ok_or_else(refund_provider_unavailable)
        })
    }
}

/// History purchase guard for booking payment-status reads (retained
/// `requirePurchase({purpose: "history"})`, `pms-booking.ts:663`). No
/// enforced package document exists for this capability yet, so this
/// preserves the retained disabled contract
/// (`settle_existing_allowed: true`), exactly like
/// `PmsRefundPurchaseGuardImpl` above; a configured enforcement mode must
/// replace it through the Commercial capability-decision port. Bound inline
/// at the booking-payment-status call site, like the refund guard at the
/// refund command site.
struct PmsBookingPurchaseGuardImpl;

impl PmsBookingPurchaseGuard for PmsBookingPurchaseGuardImpl {
    fn require_history<'a>(
        &'a self,
        _property_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

/// Fail-closed code for a booking-mail payload that cannot be sealed or
/// opened under the retained TS envelope; mirrors the owner
/// `record_invalid` code for unreadable booking-mail facts.
fn booking_mail_cipher_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_BOOKING_RECORD_INVALID",
        "The booking mail payload could not be sealed safely.",
    )
}

/// At-rest booking-mail cipher matching the retained TS format exactly
/// (`pms-booking.ts:48-66`): AES-256-GCM, key
/// `sha256("pms-mail:" + BETTER_AUTH_SECRET)`, 12-byte random IV, the mail
/// id as AAD, and the `{"iv","body","tag"}` base64 envelope with the tag
/// split out of the sealed body — so a mail sealed by either runtime opens
/// in the other. Key material derives per construction from the same
/// retained env secret as `PmsService::booking_mail_config` and is never
/// stored at rest or logged. Bound inline at the booking-payment-status
/// call site, like the guard above and the refund guard at `:1519`.
struct PmsBookingMailCipherImpl {
    key: [u8; 32],
}

impl PmsBookingMailCipherImpl {
    /// Runtime cipher from the retained `BETTER_AUTH_SECRET`; absent or
    /// empty secret fails closed at the call site.
    fn from_env() -> Option<Self> {
        let secret = std::env::var("BETTER_AUTH_SECRET")
            .ok()
            .filter(|value| !value.is_empty())?;
        let mut key = [0u8; 32];
        key.copy_from_slice(&Sha256::digest(format!("pms-mail:{secret}").as_bytes()));
        Some(Self { key })
    }

    fn key(&self) -> Result<LessSafeKey, BusinessError> {
        Ok(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, &self.key).map_err(|_| booking_mail_cipher_invalid())?,
        ))
    }
}

impl PmsBookingMailCipher for PmsBookingMailCipherImpl {
    fn protect(&self, mail_id: &str, plaintext: &str) -> Result<String, BusinessError> {
        let mut nonce = [0u8; 12];
        SecureRandom::fill(&SystemRandom::new(), &mut nonce)
            .map_err(|_| booking_mail_cipher_invalid())?;
        let mut sealed = plaintext.as_bytes().to_vec();
        self.key()?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(mail_id.as_bytes()),
                &mut sealed,
            )
            .map_err(|_| booking_mail_cipher_invalid())?;
        let tag = sealed.split_off(sealed.len() - 16);
        Ok(serde_json::json!({
            "iv": STANDARD.encode(nonce),
            "body": STANDARD.encode(&sealed),
            "tag": STANDARD.encode(&tag),
        })
        .to_string())
    }

    fn unprotect(&self, mail_id: &str, sealed: &str) -> Result<String, BusinessError> {
        let envelope: Value =
            serde_json::from_str(sealed).map_err(|_| booking_mail_cipher_invalid())?;
        let field = |name: &str| {
            envelope
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(booking_mail_cipher_invalid)
        };
        let nonce_bytes = STANDARD
            .decode(field("iv")?)
            .map_err(|_| booking_mail_cipher_invalid())?;
        let mut body = STANDARD
            .decode(field("body")?)
            .map_err(|_| booking_mail_cipher_invalid())?;
        let tag = STANDARD
            .decode(field("tag")?)
            .map_err(|_| booking_mail_cipher_invalid())?;
        if nonce_bytes.len() != 12 || tag.len() != 16 {
            return Err(booking_mail_cipher_invalid());
        }
        let nonce = <[u8; 12]>::try_from(nonce_bytes.as_slice())
            .map_err(|_| booking_mail_cipher_invalid())?;
        body.extend_from_slice(&tag);
        let plain = self
            .key()?
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(mail_id.as_bytes()),
                &mut body,
            )
            .map_err(|_| booking_mail_cipher_invalid())?;
        String::from_utf8(plain.to_vec()).map_err(|_| booking_mail_cipher_invalid())
    }
}

/// Clock adapter for the Finance capture producer, which takes its
/// clock by value while the PMS service holds it in an `Arc`.
struct BookingCaptureClock<C>(Arc<C>);

impl<C: Clock> Clock for BookingCaptureClock<C> {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

/// Booking repository wrapper binding the one effect the PMS adapter
/// cannot own: the Finance money-snapshot capture
/// (`PgFinancePmsMoneyCapture` behind `lock_money_snapshot_sources`, the
/// shape `public/money_capture.rs` prescribes for composition). Every
/// other method delegates unchanged to the PMS PostgreSQL adapter on
/// the same caller unit, so a capture failure rolls the whole booking
/// unit back instead of dropping snapshots silently. An empty batch
/// stays a no-op, exactly as the adapter's fail-closed leg did.
struct CapturingBookingRepository<'a, C> {
    inner: PgPmsBookingMailRepository<'a>,
    clock: Arc<C>,
}

impl<'a, C: Clock + Send + Sync + 'static> CapturingBookingRepository<'a, C> {
    fn new(inner: PgPmsBookingMailRepository<'a>, clock: Arc<C>) -> Self {
        Self { inner, clock }
    }
}

impl<C: Clock + Send + Sync + 'static> PmsBookingMailRepository
    for CapturingBookingRepository<'_, C>
{
    type Error = Error;

    fn load_mail_facts<'a>(
        &'a mut self,
        property_id: &'a str,
        reservation_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsBookingMailFacts, Self::Error>
    {
        self.inner.load_mail_facts(property_id, reservation_id)
    }

    fn insert_token<'a>(
        &'a mut self,
        row: &'a PmsBookingTokenRow,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_token(row)
    }

    fn insert_email<'a>(
        &'a mut self,
        row: &'a PmsBookingEmailRow,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_email(row)
    }

    fn claim_next_email<'a>(
        &'a mut self,
        lease_until: i64,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Option<PmsBookingEmailClaim>,
        Self::Error,
    > {
        self.inner.claim_next_email(lease_until, now)
    }

    fn renew_token<'a>(
        &'a mut self,
        token_id: &'a str,
        expires_at: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.renew_token(token_id, expires_at)
    }

    fn mark_sent<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_sent(id, now)
    }

    fn mark_retry<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        next_attempt_at: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_retry(id, state, next_attempt_at)
    }

    fn mark_blocked<'a>(
        &'a mut self,
        id: &'a str,
        code: &'a str,
        next_attempt_at: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_blocked(id, code, next_attempt_at)
    }

    fn prune_rate_limits<'a>(
        &'a mut self,
        oldest_bucket: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.prune_rate_limits(oldest_bucket)
    }

    fn bump_rate_limit<'a>(
        &'a mut self,
        key_hash: &'a str,
        bucket: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, i64, Self::Error> {
        self.inner.bump_rate_limit(key_hash, bucket)
    }

    fn read_access_token<'a>(
        &'a mut self,
        token_hash: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Option<PmsBookingTokenRef>,
        Self::Error,
    > {
        self.inner.read_access_token(token_hash, now)
    }
}

impl<C: Clock + Send + Sync + 'static> PmsPublicBookingRepository
    for CapturingBookingRepository<'_, C>
{
    fn load_locked_snapshot<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        PmsPublicBookingSnapshot,
        Self::Error,
    > {
        self.inner.load_locked_snapshot(property_id)
    }

    fn property_id_for_reservation<'a>(
        &'a mut self,
        reservation_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, String, Self::Error> {
        self.inner.property_id_for_reservation(reservation_id)
    }

    fn load_public_catalog<'a>(
        &'a mut self,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsBookingCatalog, Self::Error>
    {
        self.inner.load_public_catalog()
    }

    fn read_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Option<PmsPublicBookingReceipt>,
        Self::Error,
    > {
        self.inner.read_receipt(key)
    }

    fn read_pos_connection<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Option<PmsPosConnection>,
        Self::Error,
    > {
        self.inner.read_pos_connection(company_id)
    }

    fn read_pos_settings<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, Option<Value>, Self::Error> {
        self.inner.read_pos_settings(company_id)
    }

    fn persist_snapshot<'a>(
        &'a mut self,
        property: &'a PmsPropertyRow,
        initial: &'a [PmsRecord],
        records: &'a [PmsRecord],
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.persist_snapshot(property, initial, records, now)
    }

    fn capture_money_quotes<'a>(
        &'a mut self,
        company_id: &'a str,
        quotes: &'a [PmsMoneyQuote],
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if quotes.is_empty() {
                return Ok(());
            }
            lock_money_snapshot_sources(self.inner.connection_mut()).await?;
            let company = CompanyId::new(company_id.to_owned())?;
            let inputs: Vec<MoneySnapshotInput> = quotes
                .iter()
                .map(|quote| MoneySnapshotInput {
                    source_type: quote.source_type.clone(),
                    source_id: quote.source_id.clone(),
                    amount_kind: quote.amount_kind.clone(),
                    transaction_date: quote.transaction_date.clone(),
                    currency: quote.currency.clone(),
                    currency_scale: quote.currency_scale,
                    amount_units: quote.amount_units,
                })
                .collect();
            PgFinancePmsMoneyCapture::new(
                self.inner.connection_mut(),
                BookingCaptureClock(Arc::clone(&self.clock)),
            )
            .capture_money_snapshots(&company, &inputs)
            .await?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        property_id: &'a str,
        body_hash: &'a str,
        reservation_id: &'a str,
        response_json: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_receipt(
            key,
            property_id,
            body_hash,
            reservation_id,
            response_json,
            now,
        )
    }

    fn insert_payment<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingPaymentInsert,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_payment(row)
    }

    fn read_payment<'a>(
        &'a mut self,
        attempt_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Option<PmsPublicBookingPaymentRow>,
        Self::Error,
    > {
        self.inner.read_payment(attempt_id)
    }

    fn write_checkout_session<'a>(
        &'a mut self,
        attempt_id: &'a str,
        session_id: &'a str,
        checkout_url: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner
            .write_checkout_session(attempt_id, session_id, checkout_url, now)
    }

    fn lock_payment<'a>(
        &'a mut self,
        attempt_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Option<PmsPublicBookingPaymentRow>,
        Self::Error,
    > {
        self.inner.lock_payment(attempt_id)
    }

    fn record_payment_intent<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner
            .record_payment_intent(attempt_id, payment_intent_id, now)
    }

    #[allow(clippy::too_many_arguments)]
    fn mark_payment_paid_observed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: Option<&'a str>,
        provider_succeeded_at: Option<i64>,
        paid_at: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_payment_paid_observed(
            attempt_id,
            payment_intent_id,
            provider_succeeded_at,
            paid_at,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn mark_payment_paid_locked<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: Option<&'a str>,
        provider_succeeded_at: Option<i64>,
        paid_at: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_payment_paid_locked(
            attempt_id,
            payment_intent_id,
            provider_succeeded_at,
            paid_at,
        )
    }

    fn insert_allocation<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingAllocationInsert,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_allocation(row)
    }

    fn mark_payment_confirmed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_payment_confirmed(attempt_id, now)
    }

    fn insert_payment_refund_request<'a>(
        &'a mut self,
        id: &'a str,
        attempt_id: &'a str,
        amount_minor: i64,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner
            .insert_payment_refund_request(id, attempt_id, amount_minor, now)
    }

    #[allow(clippy::too_many_arguments)]
    fn mark_payment_settled_out<'a>(
        &'a mut self,
        attempt_id: &'a str,
        status: &'a str,
        refund_state: Option<&'a str>,
        refund_requested_at: Option<i64>,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_payment_settled_out(
            attempt_id,
            status,
            refund_state,
            refund_requested_at,
            now,
        )
    }

    fn read_booking_change<'a>(
        &'a mut self,
        payment_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Option<PmsPublicBookingChangeRow>,
        Self::Error,
    > {
        self.inner.read_booking_change(payment_id)
    }

    fn mark_booking_change<'a>(
        &'a mut self,
        change_id: &'a str,
        state: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_booking_change(change_id, state)
    }

    fn read_online_refund_sources<'a>(
        &'a mut self,
        stay_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Vec<PmsPublicBookingRefundSourceRow>,
        Self::Error,
    > {
        self.inner.read_online_refund_sources(stay_id)
    }

    #[allow(clippy::too_many_arguments)]
    fn request_booking_refund<'a>(
        &'a mut self,
        payment_id: &'a str,
        stay_id: &'a str,
        amount_minor: i64,
        reason: &'a str,
        requested_by: &'a str,
        now: i64,
        records: &'a mut [PmsRecord],
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.request_booking_refund(
            payment_id,
            stay_id,
            amount_minor,
            reason,
            requested_by,
            now,
            records,
        )
    }

    fn read_attempt_receipt_response<'a>(
        &'a mut self,
        reservation_id: &'a str,
        attempt_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, Option<String>, Self::Error> {
        self.inner
            .read_attempt_receipt_response(reservation_id, attempt_id)
    }

    fn write_context<'a>(
        &'a mut self,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.write_context()
    }

    fn read_booking_change_by_key<'a>(
        &'a mut self,
        key: &'a str,
        reservation_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        Option<PmsPublicBookingChangeLookup>,
        Self::Error,
    > {
        self.inner.read_booking_change_by_key(key, reservation_id)
    }

    fn read_change_payment_id<'a>(
        &'a mut self,
        proposal_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, Option<String>, Self::Error> {
        self.inner.read_change_payment_id(proposal_id)
    }

    fn read_pending_booking_change<'a>(
        &'a mut self,
        reservation_id: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, Option<String>, Self::Error> {
        self.inner.read_pending_booking_change(reservation_id, now)
    }

    fn expire_pending_booking_changes<'a>(
        &'a mut self,
        reservation_id: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner
            .expire_pending_booking_changes(reservation_id, now)
    }

    fn insert_booking_change<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingChangeInsert,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_booking_change(row)
    }

    fn insert_change_payment<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingChangePaymentInsert,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_change_payment(row)
    }

    fn read_due_booking_payment_ids<'a>(
        &'a mut self,
        pending_updated_before: i64,
        expired_expires_after: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, Vec<String>, Self::Error> {
        self.inner
            .read_due_booking_payment_ids(pending_updated_before, expired_expires_after)
    }

    fn read_due_booking_refund_ids<'a>(
        &'a mut self,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, Vec<String>, Self::Error> {
        self.inner.read_due_booking_refund_ids()
    }

    fn mark_payment_drained<'a>(
        &'a mut self,
        attempt_id: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_payment_drained(attempt_id, now)
    }

    fn mark_payment_drain_failed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        code: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_payment_drain_failed(attempt_id, code, now)
    }

    fn mark_refund_drain_failed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        code: &'a str,
        now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_refund_drain_failed(attempt_id, code, now)
    }
}

/// Real Stripe reader for booking payment settlement (retained session /
/// PaymentIntent reads and open-session expiry, `pms-booking.ts:680-692`).
/// Delegates to the POS `StripeApiClient` transport (the same client TS
/// `stripeCall` wraps) with the per-mode secret pair
/// (`POS_STRIPE_TEST_SECRET_KEY` / `POS_STRIPE_LIVE_SECRET_KEY`, cf.
/// `stripe-provider.ts:6-11`); a mode without a configured client fails
/// closed and mints no provider fact. The verified-time leg returns the
/// retained row value when known, otherwise runs the retained
/// `payment_intent.succeeded` event lookup (`stripe-payment-time.ts`)
/// through the transport's allowlisted `events` list read (query carried
/// as GET form pairs): up to five pages of 100 events created since one
/// hour before the attempt, matching this PaymentIntent's object id;
/// no match stays the retained `PMS_SUCCESS_TIME_PENDING` conflict —
/// never a local receipt or redirect time.
/// Per-mode POS Stripe clients from the retained env pair
/// (`POS_STRIPE_TEST_SECRET_KEY` / `POS_STRIPE_LIVE_SECRET_KEY`, cf.
/// `stripe-provider.ts:6-11`); either mode may be absent and then fails
/// closed per attempt mode at the bound port. Shared by the booking reader
/// and the refund provider so both bind the same credentials.
fn stripe_clients_from_env() -> (Option<Arc<StripeApiClient>>, Option<Arc<StripeApiClient>>) {
    let test = std::env::var("POS_STRIPE_TEST_SECRET_KEY")
        .ok()
        .filter(|value| !value.is_empty())
        .and_then(|secret| StripeApiClient::test(secret).ok())
        .map(Arc::new);
    let live = std::env::var("POS_STRIPE_LIVE_SECRET_KEY")
        .ok()
        .filter(|value| !value.is_empty())
        .and_then(|secret| StripeApiClient::live(secret).ok())
        .map(Arc::new);
    (test, live)
}

struct PmsBookingStripeReaderImpl {
    test: Option<Arc<StripeApiClient>>,
    live: Option<Arc<StripeApiClient>>,
}

impl PmsBookingStripeReaderImpl {
    /// Runtime reader from the retained env pair, mirroring
    /// `PmsService::booking_mail_config`; either mode may be absent and
    /// then fails closed per attempt mode.
    fn from_env() -> Self {
        let (test, live) = stripe_clients_from_env();
        Self { test, live }
    }

    fn client(&self, livemode: bool) -> Option<&Arc<StripeApiClient>> {
        if livemode {
            self.live.as_ref()
        } else {
            self.test.as_ref()
        }
    }

    fn request(
        livemode: bool,
        method: StripeHttpMethod,
        path: String,
        account_id: &str,
        idempotency_key: Option<String>,
        form: Vec<(String, String)>,
    ) -> StripeProviderRequest {
        StripeProviderRequest {
            mode: if livemode {
                StripeMode::Live
            } else {
                StripeMode::Test
            },
            method,
            path,
            account_id: Some(account_id.to_owned()),
            idempotency_key,
            form,
        }
    }
}

impl PmsPublicBookingStripeReader for PmsBookingStripeReaderImpl {
    fn checkout_session<'a>(
        &'a self,
        livemode: bool,
        account_id: &'a str,
        checkout_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        PmsPublicBookingCheckoutFacts,
        BusinessError,
    > {
        let Some(client) = self.client(livemode).cloned() else {
            return Box::pin(async move { Err(booking_stripe_unavailable()) });
        };
        let request = Self::request(
            livemode,
            StripeHttpMethod::Get,
            format!("checkout/sessions/{checkout_id}"),
            account_id,
            None,
            vec![],
        );
        Box::pin(async move {
            let value = client.execute(&request).await?;
            Ok(PmsPublicBookingCheckoutFacts {
                payment_status: value
                    .get("payment_status")
                    .and_then(Value::as_str)
                    .ok_or_else(booking_stripe_unavailable)?
                    .to_owned(),
                status: value
                    .get("status")
                    .and_then(Value::as_str)
                    .ok_or_else(booking_stripe_unavailable)?
                    .to_owned(),
                payment_intent_id: value
                    .get("payment_intent")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn expire_checkout_session<'a>(
        &'a self,
        livemode: bool,
        account_id: &'a str,
        checkout_id: &'a str,
        payment_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, (), BusinessError> {
        let Some(client) = self.client(livemode).cloned() else {
            return Box::pin(async move { Err(booking_stripe_unavailable()) });
        };
        let request = Self::request(
            livemode,
            StripeHttpMethod::Post,
            format!("checkout/sessions/{checkout_id}/expire"),
            account_id,
            Some(format!("pms-expire-{payment_id}")),
            vec![],
        );
        Box::pin(async move {
            client.execute(&request).await?;
            Ok(())
        })
    }

    fn payment_intent<'a>(
        &'a self,
        livemode: bool,
        account_id: &'a str,
        intent_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        PmsPublicBookingPaymentIntentFacts,
        BusinessError,
    > {
        let Some(client) = self.client(livemode).cloned() else {
            return Box::pin(async move { Err(booking_stripe_unavailable()) });
        };
        let request = Self::request(
            livemode,
            StripeHttpMethod::Get,
            format!("payment_intents/{intent_id}"),
            account_id,
            None,
            vec![],
        );
        Box::pin(async move {
            let value = client.execute(&request).await?;
            Ok(PmsPublicBookingPaymentIntentFacts {
                id: value
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(booking_stripe_unavailable)?
                    .to_owned(),
                status: value
                    .get("status")
                    .and_then(Value::as_str)
                    .ok_or_else(booking_stripe_unavailable)?
                    .to_owned(),
                amount_received: value
                    .get("amount_received")
                    .and_then(Value::as_i64)
                    .ok_or_else(booking_stripe_unavailable)?,
                currency: value
                    .get("currency")
                    .and_then(Value::as_str)
                    .ok_or_else(booking_stripe_unavailable)?
                    .to_owned(),
                payment_id: value
                    .get("metadata")
                    .and_then(|metadata| metadata.get("pms_booking_payment_id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn verified_payment_time<'a>(
        &'a self,
        livemode: bool,
        account_id: &'a str,
        intent_id: &'a str,
        known: Option<i64>,
        created_at: i64,
        _now: i64,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, i64, BusinessError> {
        if let Some(value) = known.filter(|value| *value > 0) {
            return Box::pin(async move { Ok(value) });
        }
        let Some(client) = self.client(livemode).cloned() else {
            return Box::pin(async move { Err(booking_stripe_unavailable()) });
        };
        let account_id = account_id.to_owned();
        let intent_id = intent_id.to_owned();
        Box::pin(async move {
            let pending = || {
                BusinessError::new(
                    FailureKind::Conflict,
                    "PMS_SUCCESS_TIME_PENDING",
                    "Waiting for verified provider completion time",
                )
            };
            let mut after: Option<String> = None;
            for _page in 0..5 {
                let mut form = vec![
                    ("type".to_owned(), "payment_intent.succeeded".to_owned()),
                    ("limit".to_owned(), "100".to_owned()),
                    (
                        "created[gte]".to_owned(),
                        (created_at - 3_600_000).div_euclid(1000).to_string(),
                    ),
                ];
                if let Some(after) = &after {
                    form.push(("starting_after".to_owned(), after.clone()));
                }
                let request = Self::request(
                    livemode,
                    StripeHttpMethod::Get,
                    "events".to_owned(),
                    &account_id,
                    None,
                    form,
                );
                let value = client.execute(&request).await?;
                let data = value
                    .get("data")
                    .and_then(Value::as_array)
                    .ok_or_else(booking_stripe_unavailable)?;
                for event in data {
                    let object_id = event
                        .get("data")
                        .and_then(|data| data.get("object"))
                        .and_then(|object| object.get("id"))
                        .and_then(Value::as_str);
                    if object_id == Some(intent_id.as_str()) {
                        let created = event.get("created").and_then(Value::as_i64);
                        return match created {
                            Some(created) if created > 0 => Ok(created.saturating_mul(1000)),
                            _ => Err(pending()),
                        };
                    }
                }
                let has_more = value
                    .get("has_more")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if !has_more || data.is_empty() {
                    break;
                }
                after = data
                    .last()
                    .and_then(|event| event.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if after.is_none() {
                    break;
                }
            }
            Err(pending())
        })
    }
}

/// Real Stripe Checkout creator for public reservation creation
/// (retained `bookingCheckout` session creation, `pms-booking.ts:645`):
/// one pinned `POST checkout/sessions` through the same POS transport
/// and per-mode credentials as the reader above, idempotency key
/// `pms-booking-{attempt}`. A mode without a configured client fails
/// closed and mints no provider fact; the returned URL is rechecked
/// against the retained `checkout.stripe.com` host rule by the owner.
struct PmsBookingStripeImpl {
    test: Option<Arc<StripeApiClient>>,
    live: Option<Arc<StripeApiClient>>,
}

impl PmsBookingStripeImpl {
    fn from_env() -> Self {
        let (test, live) = stripe_clients_from_env();
        Self { test, live }
    }

    fn client(&self, livemode: bool) -> Option<&Arc<StripeApiClient>> {
        if livemode {
            self.live.as_ref()
        } else {
            self.test.as_ref()
        }
    }
}

impl PmsPublicBookingStripe for PmsBookingStripeImpl {
    fn live_enabled(&self) -> bool {
        std::env::var("PMS_STRIPE_LIVE_ENABLED").is_ok_and(|value| value == "true")
    }

    fn create_checkout_session<'a>(
        &'a self,
        request: &'a PmsPublicBookingCheckoutRequest,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<
        'a,
        PmsPublicBookingCheckoutSession,
        BusinessError,
    > {
        let Some(client) = self.client(request.livemode).cloned() else {
            return Box::pin(async move { Err(booking_stripe_unavailable()) });
        };
        let mut form = vec![
            ("mode".to_owned(), "payment".to_owned()),
            ("customer_email".to_owned(), request.guest_email.clone()),
        ];
        for (index, method) in request.methods.iter().enumerate() {
            form.push((format!("payment_method_types[{index}]"), method.clone()));
        }
        form.extend([
            (
                "line_items[0][price_data][currency]".to_owned(),
                "thb".to_owned(),
            ),
            (
                "line_items[0][price_data][unit_amount]".to_owned(),
                request.amount_minor.to_string(),
            ),
            (
                "line_items[0][price_data][product_data][name]".to_owned(),
                "Hotel reservation".to_owned(),
            ),
            ("line_items[0][quantity]".to_owned(), "1".to_owned()),
            (
                "metadata[pms_booking_payment_id]".to_owned(),
                request.payment_id.clone(),
            ),
            (
                "payment_intent_data[metadata][pms_booking_payment_id]".to_owned(),
                request.payment_id.clone(),
            ),
            ("success_url".to_owned(), request.success_url.clone()),
            ("cancel_url".to_owned(), request.success_url.clone()),
            (
                "expires_at".to_owned(),
                (request.expires_at + 60_000).div_euclid(1000).to_string(),
            ),
        ]);
        let provider_request = StripeProviderRequest {
            mode: if request.livemode {
                StripeMode::Live
            } else {
                StripeMode::Test
            },
            method: StripeHttpMethod::Post,
            path: "checkout/sessions".to_owned(),
            account_id: Some(request.account_id.clone()),
            idempotency_key: Some(format!("pms-booking-{}", request.payment_id)),
            form,
        };
        Box::pin(async move {
            let value = client.execute(&provider_request).await?;
            Ok(PmsPublicBookingCheckoutSession {
                id: value
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(booking_stripe_unavailable)?
                    .to_owned(),
                url: value
                    .get("url")
                    .and_then(Value::as_str)
                    .ok_or_else(booking_stripe_unavailable)?
                    .to_owned(),
            })
        })
    }
}

struct PmsEntitlementImpl;

impl PmsBoardEntitlementPort for PmsEntitlementImpl {
    type Error = BusinessError;
    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsBoardEntitlement, Self::Error>
    {
        Box::pin(async {
            Ok(PmsBoardEntitlement {
                enforced: false,
                history_allowed: false,
            })
        })
    }
}

/// Workspace entitlement bound from the purchases map already read in
/// `workspace()` (TS wrapper gate, adapters/pms.ts:633-636): enforced
/// only in enforced mode, history from `pms.front-desk`. The owner
/// `require_history` (domain/room_board.rs:226-234) then duplicates the
/// composition pre-gate with the same code/message; the pre-gate stays
/// the TS-order authority (it fires before the beta/department gate).
/// The port carries no connection, so composition must precompute this
/// value — it cannot read Commercial facts itself.
struct PmsPurchasesEntitlement {
    enforced: bool,
    history_allowed: bool,
}

impl PmsBoardEntitlementPort for PmsPurchasesEntitlement {
    type Error = BusinessError;
    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> erpx_pms_server::public::room_board::PmsBoardFuture<'a, PmsBoardEntitlement, Self::Error>
    {
        let entitlement = PmsBoardEntitlement {
            enforced: self.enforced,
            history_allowed: self.history_allowed,
        };
        Box::pin(async move { Ok(entitlement) })
    }
}

#[derive(Clone)]
pub struct PmsConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl PmsConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn pms_actor(current: &AuthorizedWorkContext) -> Result<PmsBoardActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(PmsBoardActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

/// in TS order. The Rust result is a `BTreeMap`, so wire key order is
/// alphabetical on both sides after JSON serialization.
const PMS_PURCHASE_CAPABILITIES: [&str; 10] = [
    "pms.reservations",
    "pms.front-desk",
    "pms.rooms",
    "pms.housekeeping",
    "pms.guest-accounts",
    "pms.night-audit",
    "pms.minibar",
    "pms.linen",
    "inventory.stock-core",
    "finance.hotel-posting",
];

/// TS `pmsCommandPurchases` scopes (domain/package-commands.ts) restricted to
/// the bare-claimed operations: (capability, settle_existing) pairs. Purpose
/// history applies only to DUE `booking.retry_email` and is not read here.
fn pms_workspace_purchase_scopes(operation: &str) -> Vec<(&'static str, bool)> {
    let settle = operation.starts_with("payment.")
        || operation.starts_with("refund.")
        || operation.starts_with("credit.")
        || operation.starts_with("cash.")
        || operation.starts_with("night.")
        || operation.starts_with("charge.correction.")
        || matches!(
            operation,
            "reservation.cancel"
                | "reservation.no_show"
                | "block.release"
                | "stay.assign"
                | "charge.reverse"
                | "guest_account.transfer"
                | "task.assign"
                | "task.start"
                | "task.complete"
                | "task.inspect"
                | "maintenance.close"
        );
    let capability = if operation.starts_with("night.") {
        "pms.night-audit"
    } else if operation.starts_with("reservation.") || operation.starts_with("booking.") {
        "pms.reservations"
    } else if operation.starts_with("room.")
        || operation.starts_with("room_type.")
        || operation.starts_with("rate.")
        || operation.starts_with("block.")
    {
        "pms.rooms"
    } else if operation.starts_with("task.") || operation.starts_with("maintenance.") {
        "pms.housekeeping"
    } else if operation.starts_with("guest_account.")
        || operation.starts_with("charge.")
        || operation.starts_with("payment.")
        || operation.starts_with("refund.")
        || operation.starts_with("credit.")
    {
        "pms.guest-accounts"
    } else {
        "pms.front-desk"
    };
    let mut scopes = vec![(capability, settle)];
    if operation.starts_with("charge.")
        || operation.starts_with("payment.")
        || operation.starts_with("refund.")
        || operation.starts_with("credit.")
        || operation.starts_with("night.")
        || operation == "guest_account.transfer"
    {
        scopes.push(("finance.hotel-posting", settle));
    }
    scopes
}

/// Enforced-mode purchase gate for one bare workspace command. Disabled mode
/// reads no facts (S2 pattern); shadow reads facts without denying. Denial
/// mirrors TS checkPurchasedCapability: 403 + decision code via
/// PackageDecisionCode::as_code (a &'static str, no leak) + fixed message.
async fn pms_workspace_purchase_gate(
    connection: &mut PgConnection,
    company: &CompanyId,
    operation: &str,
    now: i64,
) -> Result<(), Error> {
    let mode = pms_package_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let scopes = pms_workspace_purchase_scopes(operation);
    let catalogue = current_package_catalogue()?;
    let facts = PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue)
        .facts()
        .await?;
    let capabilities: Vec<String> = scopes
        .iter()
        .map(|(capability, _)| capability.to_string())
        .collect();
    let accesses = purchased_accesses(
        &catalogue,
        &facts,
        company.as_str(),
        &capabilities,
        mode,
        TimestampMillis::new(now),
    )?;
    if mode == PackageEnforcementMode::Enforced {
        for (capability, settle) in &scopes {
            let access = &accesses[*capability];
            let allowed = if *settle {
                access.settle_existing
            } else {
                access.new_work
            };
            if !allowed {
                let code = if *settle {
                    access.codes.settle_existing
                } else {
                    access.codes.new_work
                }
                .as_code();
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    code,
                    "This package does not permit the requested work.",
                )
                .into());
            }
        }
    }
    Ok(())
}

/// TS mode source (`pmsPackageEnforcementMode`, commercial
/// adapters/development-package-enforcement.ts): the PMS env key only.
/// Unset means disabled; invalid values and non-local enforcement fail
/// closed with the same codes/messages as TS. Semantics copied verbatim
/// from collaboration_social_home.rs:407-430 `enforcement()`.
fn pms_package_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_PMS_PACKAGE_ENFORCEMENT").as_deref() {
        Ok("shadow") => PackageEnforcementMode::Shadow,
        Ok("enforced") => PackageEnforcementMode::Enforced,
        Ok("disabled") | Err(std::env::VarError::NotPresent) => PackageEnforcementMode::Disabled,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// TS `PurchasedAccess` wire shape (commercial
/// public/purchase-boundary-client.ts: `newWork`/`settleExisting`/
/// `history`/`revision` plus `codes` keyed by the kebab-case purpose
/// names `new-work`/`settle-existing`/`history`). Hand-mapped because the
/// Rust `PurchasedAccessCodes` serde names are camelCase (`newWork`,
/// application/capability_decision.rs:64-70); naive `to_value` would
/// rename two codes keys. Decision-code values serialize
/// SCREAMING_SNAKE_CASE (`GRANTED`, domain/packages.rs:404-412), matching
/// the TS strings.
fn pms_purchases_value(accesses: &BTreeMap<String, PurchasedAccess>) -> Value {
    Value::Object(
        accesses
            .iter()
            .map(|(capability, access)| {
                (
                    capability.clone(),
                    serde_json::json!({
                        "newWork": access.new_work,
                        "settleExisting": access.settle_existing,
                        "history": access.history,
                        "revision": access.revision,
                        "codes": {
                            "new-work": access.codes.new_work,
                            "settle-existing": access.codes.settle_existing,
                            "history": access.codes.history,
                        },
                    }),
                )
            })
            .collect(),
    )
}

/// TS-exact branch-area gate (application/pms.ts pmsCommand): department-
/// scoped or beta actors are refused after the per-operation permission
/// require and before any repository borrow. Message has no trailing period.
fn pms_workspace_branch_gate(actor: &PmsBoardActor, beta: bool) -> Result<(), BusinessError> {
    if actor.department_id.is_some() || beta {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_BRANCH_REQUIRED",
            "Select a company or branch area",
        ));
    }
    Ok(())
}

fn pms_workspace_has_attachments(command: &Value) -> bool {
    command
        .get("attachmentSetIds")
        .and_then(Value::as_array)
        .is_some_and(|ids| !ids.is_empty())
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

/// Real Finance poster for counter-Stripe refund approval effects (TS
/// `post`/`effects`, `application/pms.ts:1400-1434,1465-1466`): for each
/// posting, exactly one open Company period for the business date
/// (`PMS_PERIOD_CLOSED`), then a posted `pms` journal built from the
/// property config (`chartId`, `currency`, account resolution incl.
/// `onlineAccounting.refundPayable`, `minorToDecimal` scale-2 amounts,
/// branch/property/record dimensions), the PMS posting row (`pms_w074`)
/// and the command-assertion clear. Runs on the caller's connection, so
/// any failure rolls back the PMS writes. Approval effects carry no
/// documents/stock/sources (domain `PmsRefundEffects` postings only);
/// a document-bearing effect fails closed instead of being dropped.
struct PmsStripeRefundFinancePoster<C> {
    finance_actor: FinanceActor,
    clock: Arc<C>,
}

struct PmsStripeRefundJournalAuthority {
    actor: FinanceActor,
    draft: JournalDraft,
}

impl JournalAuthority for PmsStripeRefundJournalAuthority {
    type Error = PgTransactionError<JournalError>;

    async fn authorize(
        &mut self,
        actor: &FinanceActor,
        draft: &JournalDraft,
    ) -> Result<(), Self::Error> {
        let lines = draft.lines.len() == self.draft.lines.len()
            && draft.lines.iter().zip(&self.draft.lines).all(|(a, b)| {
                a.account_id == b.account_id
                    && a.debit == b.debit
                    && a.credit == b.credit
                    && a.description == b.description
                    && a.dimensions == b.dimensions
            });
        if actor != &self.actor
            || !lines
            || draft.chart_id != self.draft.chart_id
            || draft.period_id != self.draft.period_id
            || draft.entry_date != self.draft.entry_date
            || draft.currency != self.draft.currency
            || draft.fx_rate != self.draft.fx_rate
            || draft.memo != self.draft.memo
            || draft.source_type != self.draft.source_type
            || draft.source_id != self.draft.source_id
            || draft.is_opening
        {
            return Err(JournalError {
                kind: FailureKind::Forbidden,
                code: "PMS_FINANCE_BINDING_REQUIRED",
                message: "Use the currently authorized PMS posting.".into(),
            }
            .into());
        }
        Ok(())
    }
}

fn pms_journal_error(error: PgTransactionError<JournalError>) -> BusinessError {
    match error {
        PgTransactionError::Persistence(_) => refund_provider_unavailable(),
        PgTransactionError::Business(error) => BusinessError::new(
            error.kind,
            error.code,
            "The PMS Finance posting was rejected.",
        ),
    }
}

/// TS `minorToDecimal(value)` at scale 2 (`finance-money.ts:13`).
fn pms_minor_decimal(value: i64) -> String {
    let absolute = value.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if value < 0 { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

/// TS account resolution (`pms.ts:1416`): cancellation fees and the online
/// liability accounts resolve outside `accounts`.
fn pms_posting_account(config: &Value, account: &str) -> Option<String> {
    let resolved = if account == "cancellationFee" {
        config
            .get("bookingFees")
            .and_then(|value| value.get("account"))
    } else if account == "refundPayable" || account == "unallocated" {
        config
            .get("onlineAccounting")
            .and_then(|value| value.get(account))
    } else {
        config.get("accounts").and_then(|value| value.get(account))
    };
    resolved
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Post PMS journal effects (TS `post`, `application/pms.ts:1400-1431`): for
/// each posting, exactly one open Company period for the business date
/// (`PMS_PERIOD_CLOSED`), then a posted `pms` journal from the property
/// config, the PMS posting row (`pms_w074`) and the command-assertion
/// clear. Runs on the caller's connection, so any failure rolls back the
/// PMS writes. Shared by the counter-Stripe and booking-refund posters.
async fn post_pms_journals<C: Clock + Send + Sync + 'static>(
    connection: &mut PgConnection,
    finance_actor: &FinanceActor,
    clock: &C,
    actor: &PmsBoardActor,
    property: &PmsRefundProperty,
    postings: &[PmsPosting],
) -> Result<(), BusinessError> {
    if property.company_id != actor.company_id {
        return Err(scope());
    }
    let config: Value =
        serde_json::from_str(&property.config_json).map_err(|_| refund_provider_unavailable())?;
    let text = |key: &str| {
        config
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let chart_id = text("chartId").ok_or_else(refund_provider_unavailable)?;
    let currency = text("currency").ok_or_else(refund_provider_unavailable)?;
    for posting in postings {
        let periods: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' \
             AND start_date<=$2 AND end_date>=$2 FOR SHARE",
        )
        .bind(actor.company_id.as_str())
        .bind(&posting.date)
        .bind(&posting.date)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
        if periods.len() != 1 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PMS_PERIOD_CLOSED",
                "An open accounting period is required for this business date.",
            ));
        }
        let mut lines = Vec::with_capacity(posting.lines.len());
        for line in &posting.lines {
            let account_id = pms_posting_account(&config, &line.account)
                .ok_or_else(refund_provider_unavailable)?;
            lines.push(JournalLineInput {
                account_id,
                description: Some(posting.source.clone()),
                debit: pms_minor_decimal(line.debit),
                credit: pms_minor_decimal(line.credit),
                dimensions: Some(BTreeMap::from([
                    ("branchId".to_owned(), property.branch_id.clone()),
                    ("propertyId".to_owned(), property.id.clone()),
                    ("recordId".to_owned(), posting.record_id.clone()),
                ])),
            });
        }
        let draft = JournalDraft {
            chart_id: chart_id.clone(),
            period_id: periods.into_iter().next().unwrap_or_default(),
            entry_date: posting.date.clone(),
            currency: currency.clone(),
            fx_rate: None,
            is_opening: false,
            memo: posting.source.clone(),
            source_type: "pms".to_owned(),
            source_id: Some(property.id.clone()),
            lines,
        };
        let journal_key = uuid::Uuid::new_v4().to_string();
        let key =
            CommandKey::new(journal_key.clone()).map_err(|_| refund_provider_unavailable())?;
        let rules = embedded_currency_rules().map_err(|_| refund_provider_unavailable())?;
        let collation = FinanceCollation::english().map_err(|_| refund_provider_unavailable())?;
        let mut authority = PmsStripeRefundJournalAuthority {
            actor: finance_actor.clone(),
            draft: draft.clone(),
        };
        let plan = {
            let mut ports = PgJournalPreparation::new(
                connection,
                finance_actor,
                &mut authority,
                clock,
                &rules,
                &collation,
            )
            .map_err(pms_journal_error)?;
            prepare_journal(
                &mut ports,
                finance_actor,
                &draft,
                &key,
                JournalStatus::Posted,
            )
            .await
            .map_err(pms_journal_error)?
        };
        PgJournalStore::new(
            finance_actor.holding_id.clone(),
            finance_actor.company_id.clone(),
            connection,
        )
        .persist(&plan)
        .await
        .map_err(pms_journal_error)?;
        sqlx::query(
            "INSERT INTO pms_postings(id,property_id,source_key,record_id,journal_id,business_date) \
             VALUES($1,$2,$3,$4,$5,$6)",
        )
        .bind(&journal_key)
        .bind(property.id.as_str())
        .bind(&posting.source)
        .bind(&posting.record_id)
        .bind(plan.journal_id())
        .bind(&posting.date)
        .execute(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
        sqlx::query("DELETE FROM command_assertions WHERE command_id=$1")
            .bind(&journal_key)
            .execute(&mut *connection)
            .await
            .map_err(|_| refund_provider_unavailable())?;
    }
    Ok(())
}

/// Allocation tail (TS `effects` tail + `syncAllocations`,
/// `pms.ts:1468-1470,1518-1574`): rebuild Finance allocations for qualifying
/// guests from opening balances and issued receipts, on this connection.
/// Shared by the counter-Stripe and booking-refund posters.
async fn sync_pms_allocations<C: Clock + Send + Sync + 'static>(
    connection: &mut PgConnection,
    clock: &C,
    actor: &PmsBoardActor,
    property: &PmsRefundProperty,
    allocation_facts: &erpx_pms_server::public::stripe_refund::PmsRefundAllocationFacts,
    has_effects: bool,
) -> Result<(), BusinessError> {
    use erpx_pms_server::public::stripe_refund::{
        plan_sync_allocations, PmsAllocationGuestData, PmsAllocationReceipt,
    };
    if has_effects {
        let mut data: BTreeMap<String, PmsAllocationGuestData> = BTreeMap::new();
        for guest in &allocation_facts.guests {
            let qualifies = guest.invoice_id.is_some()
                || allocation_facts.entries.iter().any(|entry| {
                    entry.guest_account_id == guest.id
                        && entry.method == "opening"
                        && entry.kind == "charge"
                });
            if !qualifies {
                continue;
            }
            let opening: Vec<(String, i64)> = sqlx::query_as::<_, (String, i64)>(
                "SELECT b.finance_invoice_id,b.amount_minor \
                 FROM pms_import_balances b \
                 JOIN pms_records r ON r.id=b.entry_id AND r.property_id=b.property_id \
                 WHERE b.property_id=$1 AND r.data_json::jsonb->>'guestAccountId'=$2 \
                 AND b.pocket='due' AND b.finance_invoice_id IS NOT NULL \
                 ORDER BY b.source_key",
            )
            .bind(property.id.as_str())
            .bind(&guest.id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| refund_provider_unavailable())?;
            if guest.invoice_id.is_none() && opening.is_empty() {
                continue;
            }
            let receipt_rows: Vec<(String, String)> = sqlx::query_as::<_, (String, String)>(
                "SELECT COALESCE(finance_id,id),snapshot_json FROM pms_documents \
                     WHERE property_id=$1 AND guest_account_id=$2 \
                     AND (kind='receipt' OR (kind='opening' AND finance_id IS NOT NULL)) \
                     ORDER BY created_at,id",
            )
            .bind(property.id.as_str())
            .bind(&guest.id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| refund_provider_unavailable())?;
            let mut receipts = Vec::with_capacity(receipt_rows.len());
            for (document_id, snapshot_json) in receipt_rows {
                let snapshot: Value = serde_json::from_str(&snapshot_json)
                    .map_err(|_| refund_provider_unavailable())?;
                let Some(source) = snapshot
                    .get("entries")
                    .and_then(Value::as_array)
                    .and_then(|entries| entries.first())
                else {
                    continue;
                };
                let (Some(entry_id), Some(kind)) = (
                    source.get("id").and_then(Value::as_str),
                    source.pointer("/data/kind").and_then(Value::as_str),
                ) else {
                    continue;
                };
                receipts.push(PmsAllocationReceipt {
                    document_id,
                    entry_id: entry_id.to_owned(),
                    kind: kind.to_owned(),
                    total: source
                        .pointer("/data/total")
                        .and_then(Value::as_i64)
                        .unwrap_or(0),
                });
            }
            data.insert(
                guest.id.clone(),
                PmsAllocationGuestData { opening, receipts },
            );
        }
        let plans = plan_sync_allocations(allocation_facts, has_effects, &data)?;
        for plan in plans {
            for target in plan.targets {
                sqlx::query(
                    "DELETE FROM finance_allocations \
                     WHERE invoice_id=$1 AND company_id=$2",
                )
                .bind(&target.invoice_id)
                .bind(actor.company_id.as_str())
                .execute(&mut *connection)
                .await
                .map_err(|_| refund_provider_unavailable())?;
                sqlx::query(
                    "UPDATE finance_invoices SET outstanding_minor=$1,\
                     base_outstanding_minor=$2,\
                     status=CASE WHEN $3=0 THEN 'paid' \
                     WHEN $4<total_minor THEN 'partially_paid' ELSE 'posted' END,\
                     version=version+1,updated_at=$5 WHERE id=$6 AND company_id=$7",
                )
                .bind(target.outstanding)
                .bind(target.outstanding)
                .bind(target.outstanding)
                .bind(target.outstanding)
                .bind(clock.now().get())
                .bind(&target.invoice_id)
                .bind(actor.company_id.as_str())
                .execute(&mut *connection)
                .await
                .map_err(|_| refund_provider_unavailable())?;
                for (payment_id, amount) in target.allocations {
                    sqlx::query(
                        "INSERT INTO finance_allocations(id,company_id,payment_id,\
                         invoice_id,amount_minor,created_by,created_at) \
                         VALUES($1,$2,$3,$4,$5,$6,$7)",
                    )
                    .bind(uuid::Uuid::new_v4().to_string())
                    .bind(actor.company_id.as_str())
                    .bind(&payment_id)
                    .bind(&target.invoice_id)
                    .bind(amount)
                    .bind(actor.user_id.as_str())
                    .bind(clock.now().get())
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| refund_provider_unavailable())?;
                }
            }
        }
    }
    Ok(())
}

fn pms_record_tuple(row: (String, String, i64, i64, String)) -> Result<PmsRecord, BusinessError> {
    let data: Value = serde_json::from_str(&row.4).map_err(|_| refund_provider_unavailable())?;
    Ok(PmsRecord {
        id: row.0,
        kind: row.1,
        version: row.2,
        updated_at: row.3,
        data,
    })
}

/// Allocation facts for the touched guest accounts: their guest-account and
/// entry records plus the refund records entries reference for pockets
/// (owner `from_records` projection, TS snapshot slices).
async fn booking_allocation_facts(
    connection: &mut PgConnection,
    property: &PmsRefundProperty,
    guest_account_ids: &[String],
) -> Result<erpx_pms_server::public::stripe_refund::PmsRefundAllocationFacts, BusinessError> {
    let mut records: Vec<PmsRecord> = Vec::new();
    let mut refund_ids: Vec<String> = Vec::new();
    for guest_account_id in guest_account_ids {
        let account = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='guest_account'",
        )
        .bind(property.id.as_str())
        .bind(guest_account_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?
        .ok_or_else(refund_provider_unavailable)?;
        records.push(pms_record_tuple(account)?);
        let entries = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND kind='entry' \
             AND data_json::jsonb->>'guestAccountId'=$2 ORDER BY id",
        )
        .bind(property.id.as_str())
        .bind(guest_account_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
        for entry in entries {
            let record = pms_record_tuple(entry)?;
            let original_id = record
                .data
                .get("originalId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty());
            if let Some(original_id) = original_id {
                if !refund_ids.iter().any(|id| id == original_id) {
                    refund_ids.push(original_id.to_owned());
                }
            }
            records.push(record);
        }
    }
    for refund_id in &refund_ids {
        if let Some(row) = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='refund'",
        )
        .bind(property.id.as_str())
        .bind(refund_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?
        {
            records.push(pms_record_tuple(row)?);
        }
    }
    Ok(erpx_pms_server::public::stripe_refund::PmsRefundAllocationFacts::from_records(&records))
}

/// Real Finance poster for booking-refund effects (TS `post`/`document`/
/// `effects`, `application/pms.ts:1400-1434,1465-1520`): journals via
/// `post_pms_journals`, then each refund document (Finance party when the
/// guest account has none, the Finance refund payment against the entry's
/// clearing account, and the PMS document snapshot), then the allocation
/// tail for the touched guests. Runs on the caller's connection before
/// commit, so any failure rolls back the PMS writes. Documents of any
/// other kind fail closed instead of being dropped.
async fn post_booking_refund_effects<C: Clock + Send + Sync + 'static>(
    connection: &mut PgConnection,
    finance_actor: &FinanceActor,
    clock: &C,
    actor: &PmsBoardActor,
    property: &PmsRefundProperty,
    effects: &PmsRefundEffectsOut,
    guest_account_ids: &[String],
) -> Result<(), BusinessError> {
    post_pms_journals(
        connection,
        finance_actor,
        clock,
        actor,
        property,
        &effects.postings,
    )
    .await?;
    let config: Value =
        serde_json::from_str(&property.config_json).map_err(|_| refund_provider_unavailable())?;
    let currency = config
        .get("currency")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(refund_provider_unavailable)?
        .to_owned();
    let now = clock.now().get();
    for document in &effects.documents {
        if document.kind != "refund" {
            return Err(refund_provider_unavailable());
        }
        let load_record = |row: (String, String, i64, i64, String)| pms_record_tuple(row);
        let account = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='guest_account'",
        )
        .bind(property.id.as_str())
        .bind(&document.guest_account_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?
        .ok_or_else(refund_provider_unavailable)?;
        let account = load_record(account)?;
        let guest_id = account
            .data
            .get("guestId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(refund_provider_unavailable)?
            .to_owned();
        let guest = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='guest'",
        )
        .bind(property.id.as_str())
        .bind(&guest_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?
        .ok_or_else(refund_provider_unavailable)?;
        let guest = load_record(guest)?;
        let party = match account
            .data
            .get("partyId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            Some(party) => party.to_owned(),
            None => {
                let party = format!("pms-guest-{guest_id}");
                let name = guest
                    .data
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .ok_or_else(refund_provider_unavailable)?;
                sqlx::query(
                    "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) \
                     VALUES($1,$2,'customer',$3,$4,$5,'active',$6,$6)",
                )
                .bind(&party)
                .bind(actor.company_id.as_str())
                .bind(format!("PMS-{guest_id}"))
                .bind(name)
                .bind(&currency)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| refund_provider_unavailable())?;
                party
            }
        };
        let entry = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='entry'",
        )
        .bind(property.id.as_str())
        .bind(&document.entry_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?
        .ok_or_else(refund_provider_unavailable)?;
        let entry = load_record(entry)?;
        let method = entry
            .data
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let bank_account = pms_posting_account(
            &config,
            if method == "transfer" {
                "bank"
            } else if method == "cash" {
                "cash"
            } else {
                "edc"
            },
        )
        .ok_or_else(refund_provider_unavailable)?;
        let journal_id: Option<String> = sqlx::query_scalar(
            "SELECT journal_id FROM pms_postings WHERE property_id=$1 AND record_id=$2",
        )
        .bind(property.id.as_str())
        .bind(&document.entry_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
        sqlx::query(
            "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,created_by,approved_by,created_at,updated_at) \
             VALUES($1,$2,$3,'refund',$4,$5,$6,$7,0,$8,'settled',$9,$10,$10,$11,$11)",
        )
        .bind(&document.id)
        .bind(actor.company_id.as_str())
        .bind(&party)
        .bind(format!("PMS-R-{}", document.id))
        .bind(&property.business_date)
        .bind(&currency)
        .bind(document.amount)
        .bind(&bank_account)
        .bind(journal_id)
        .bind(actor.user_id.as_str())
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
        let property_name: String =
            sqlx::query_scalar("SELECT name FROM pms_properties WHERE id=$1")
                .bind(property.id.as_str())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| refund_provider_unavailable())?
                .ok_or_else(refund_provider_unavailable)?;
        let snapshot = serde_json::json!({
            "property": {
                "name": property_name,
                "country": config.get("country").cloned().unwrap_or(Value::Null),
                "currency": currency,
                "branchId": property.branch_id,
            },
            "guest": guest.data,
            "guestAccount": account.data,
            "entries": [{
                "id": entry.id,
                "kind": entry.kind,
                "version": entry.version,
                "updatedAt": entry.updated_at,
                "data": entry.data,
            }],
            "amount": document.amount,
            "businessDate": property.business_date,
            "issuedBy": actor.user_id,
            "accountingRevision": config.get("revision").cloned().unwrap_or(Value::Null),
        });
        sqlx::query(
            "INSERT INTO pms_documents(id,property_id,guest_account_id,kind,finance_id,snapshot_json,created_at) \
             VALUES($1,$2,$3,'refund',$4,$5,$6)",
        )
        .bind(&document.id)
        .bind(property.id.as_str())
        .bind(&document.guest_account_id)
        .bind(&document.id)
        .bind(snapshot.to_string())
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
    }
    let has_effects = !effects.postings.is_empty() || !effects.documents.is_empty();
    if has_effects && !guest_account_ids.is_empty() {
        let facts = booking_allocation_facts(connection, property, guest_account_ids).await?;
        sync_pms_allocations(connection, clock, actor, property, &facts, has_effects).await?;
    }
    Ok(())
}

impl<C: Clock + Send + Sync + 'static> PmsStripeRefundEffectsPoster
    for PmsStripeRefundFinancePoster<C>
{
    fn post_effects<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor: &'a PmsBoardActor,
        property: &'a PmsRefundProperty,
        effects: &'a PmsRefundEffects,
        allocation_facts: &'a erpx_pms_server::public::stripe_refund::PmsRefundAllocationFacts,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if property.company_id != actor.company_id {
                return Err(scope());
            }
            // Approval returns postings only; TS `document` needs snapshot
            // guest/entry facts this port does not carry. Never drop one.
            if !effects.documents.is_empty() {
                return Err(refund_provider_unavailable());
            }
            post_pms_journals(
                connection,
                &self.finance_actor,
                &*self.clock,
                actor,
                property,
                &effects.postings,
            )
            .await?;
            let has_effects = !effects.postings.is_empty() || !effects.documents.is_empty();
            sync_pms_allocations(
                connection,
                &*self.clock,
                actor,
                property,
                allocation_facts,
                has_effects,
            )
            .await
        })
    }
}

/// TS production guard (application/pms.ts:1599-1604): in production, only
/// cash tenders may post a direct staff receipt; transfer/edc receipts must
/// arrive through verified bank evidence (`payment.verify_transfer`, DUE).
/// Bare dispatch calls this before permission (retained order); the loopback
/// service calls it at closure entry. A missing/non-string method reaches
/// the decoder's `PMS_CASHIER_REQUEST_INVALID` instead (TS zod-parses
/// `input.method` and 422s — schema-error code parity is lead decision C4).
fn pms_cashier_production_guard(method: &str) -> Result<(), BusinessError> {
    if std::env::var("NODE_ENV").ok().as_deref() == Some("production") && method != "cash" {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_BANK_VERIFICATION_REQUIRED",
            "Hotel bank and card payments or refunds require verified evidence before posting",
        ));
    }
    Ok(())
}

fn cashier_postings(effects: &PmsCashierEffectsOut) -> Vec<PmsPosting> {
    effects
        .postings
        .iter()
        .map(|posting| PmsPosting {
            source: posting.source.clone(),
            record_id: posting.record_id.clone(),
            date: posting.date.clone(),
            lines: posting
                .lines
                .iter()
                .map(|line| PmsPostingLine {
                    account: line.account.clone(),
                    debit: line.debit,
                    credit: line.credit,
                })
                .collect(),
        })
        .collect()
}

/// Real Finance poster for staff-receipt effects (TS `post`/`document`/
/// `effects`, application/pms.ts:1400-1431,1465-1495): journals via
/// `post_pms_journals` (converted to the shared refund `PmsPosting` shape),
/// then each receipt document (Finance party when the guest account has
/// none, the Finance receipt payment against the entry's tender account,
/// and the PMS document snapshot), then the allocation tail for the touched
/// guest. Runs on the caller's connection after the repository is dropped,
/// before commit, so any failure rolls back the PMS writes. Documents of
/// any other kind fail closed instead of being dropped. Cloned from
/// `post_booking_refund_effects` with kind `receipt` (TS `document()`
/// receipt branch uses the same `PMS-R-` payment number as refunds).
async fn post_cashier_receipt_effects<C: Clock + Send + Sync + 'static>(
    connection: &mut PgConnection,
    finance_actor: &FinanceActor,
    clock: &C,
    actor: &PmsBoardActor,
    property: &PmsCashierProperty,
    effects: &PmsCashierEffectsOut,
) -> Result<(), BusinessError> {
    let property = PmsRefundProperty {
        id: property.id.clone(),
        company_id: property.company_id.clone(),
        branch_id: property.branch_id.clone(),
        business_date: property.business_date.clone(),
        config_json: property.config_json.clone(),
    };
    let postings = cashier_postings(effects);
    post_pms_journals(
        connection,
        finance_actor,
        clock,
        actor,
        &property,
        &postings,
    )
    .await?;
    let config: Value =
        serde_json::from_str(&property.config_json).map_err(|_| refund_provider_unavailable())?;
    let currency = config
        .get("currency")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(refund_provider_unavailable)?
        .to_owned();
    let now = clock.now().get();
    for document in &effects.documents {
        if document.kind != "receipt" {
            return Err(refund_provider_unavailable());
        }
        let load_record = |row: (String, String, i64, i64, String)| pms_record_tuple(row);
        let account = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='guest_account'",
        )
        .bind(property.id.as_str())
        .bind(&document.guest_account_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?
        .ok_or_else(refund_provider_unavailable)?;
        let account = load_record(account)?;
        let guest_id = account
            .data
            .get("guestId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(refund_provider_unavailable)?
            .to_owned();
        let guest = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='guest'",
        )
        .bind(property.id.as_str())
        .bind(&guest_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?
        .ok_or_else(refund_provider_unavailable)?;
        let guest = load_record(guest)?;
        let party = match account
            .data
            .get("partyId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            Some(party) => party.to_owned(),
            None => {
                let party = format!("pms-guest-{guest_id}");
                let name = guest
                    .data
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .ok_or_else(refund_provider_unavailable)?;
                sqlx::query(
                    "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) \
                     VALUES($1,$2,'customer',$3,$4,$5,'active',$6,$6)",
                )
                .bind(&party)
                .bind(actor.company_id.as_str())
                .bind(format!("PMS-{guest_id}"))
                .bind(&currency)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| refund_provider_unavailable())?;
                party
            }
        };
        let entry = sqlx::query_as::<_, (String, String, i64, i64, String)>(
            "SELECT id,kind,version,updated_at,data_json FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind='entry'",
        )
        .bind(property.id.as_str())
        .bind(&document.entry_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?
        .ok_or_else(refund_provider_unavailable)?;
        let entry = load_record(entry)?;
        let method = entry
            .data
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let bank_account = pms_posting_account(
            &config,
            if method == "transfer" {
                "bank"
            } else if method == "cash" {
                "cash"
            } else {
                "edc"
            },
        )
        .ok_or_else(refund_provider_unavailable)?;
        let journal_id: Option<String> = sqlx::query_scalar(
            "SELECT journal_id FROM pms_postings WHERE property_id=$1 AND record_id=$2",
        )
        .bind(property.id.as_str())
        .bind(&document.entry_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
        sqlx::query(
            "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,created_by,approved_by,created_at,updated_at) \
             VALUES($1,$2,$3,'receipt',$4,$5,$6,$7,0,$8,'settled',$9,$10,$10,$11,$11)",
        )
        .bind(&document.id)
        .bind(actor.company_id.as_str())
        .bind(&party)
        .bind(format!("PMS-R-{}", document.id))
        .bind(&property.business_date)
        .bind(&currency)
        .bind(document.amount)
        .bind(&bank_account)
        .bind(journal_id)
        .bind(actor.user_id.as_str())
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
        let property_name: String =
            sqlx::query_scalar("SELECT name FROM pms_properties WHERE id=$1")
                .bind(property.id.as_str())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| refund_provider_unavailable())?
                .ok_or_else(refund_provider_unavailable)?;
        let snapshot = serde_json::json!({
            "property": {
                "name": property_name,
                "country": config.get("country").cloned().unwrap_or(Value::Null),
                "currency": currency,
                "branchId": property.branch_id,
            },
            "guest": guest.data,
            "guestAccount": account.data,
            "entries": [{
                "id": entry.id,
                "kind": entry.kind,
                "version": entry.version,
                "updatedAt": entry.updated_at,
                "data": entry.data,
            }],
            "amount": document.amount,
            "businessDate": property.business_date,
            "issuedBy": actor.user_id,
            "accountingRevision": config.get("revision").cloned().unwrap_or(Value::Null),
        });
        sqlx::query(
            "INSERT INTO pms_documents(id,property_id,guest_account_id,kind,finance_id,snapshot_json,created_at) \
             VALUES($1,$2,$3,'receipt',$4,$5,$6)",
        )
        .bind(&document.id)
        .bind(property.id.as_str())
        .bind(&document.guest_account_id)
        .bind(&document.id)
        .bind(snapshot.to_string())
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| refund_provider_unavailable())?;
    }
    let has_effects = !effects.postings.is_empty() || !effects.documents.is_empty();
    if has_effects && !effects.documents.is_empty() {
        let guest_account_ids = vec![effects.documents[0].guest_account_id.clone()];
        let facts = booking_allocation_facts(connection, &property, &guest_account_ids).await?;
        sync_pms_allocations(connection, clock, actor, &property, &facts, has_effects).await?;
    }
    Ok(())
}

pub struct PmsService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: PmsConfiguration,
    clock: Arc<C>,
    booking_mail: Option<Arc<PmsBookingMailConfig>>,
    /// Holding pool for read-only PMS fact ports bound inline at the refund
    /// command site (guest e-mail lookup); bound at construction via
    /// `with_pool`, absent pool fails those reads closed.
    pool: Option<DatabasePool>,
}

impl<C: Clock + Send + Sync + 'static> PmsService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: PmsConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            booking_mail: None,
            pool: None,
        }
    }

    pub fn with_booking_mail_config(mut self, config: Arc<PmsBookingMailConfig>) -> Self {
        self.booking_mail = Some(config);
        self
    }

    pub fn with_pool(mut self, pool: DatabasePool) -> Self {
        self.pool = Some(pool);
        self
    }

    /// Runtime booking-mail config from the retained env pair
    /// (`BETTER_AUTH_SECRET`/`RESEND_FROM`, cf. `pms-booking.ts`); the
    /// origin is the Holding's public URL supplied by the gateway.
    pub fn booking_mail_config(origin: String) -> Option<Arc<PmsBookingMailConfig>> {
        let secret = std::env::var("BETTER_AUTH_SECRET")
            .ok()
            .filter(|value| !value.is_empty())?;
        let from = std::env::var("RESEND_FROM")
            .ok()
            .filter(|value| !value.is_empty())?;
        Some(Arc::new(PmsBookingMailConfig::new(secret, from, origin)))
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "pms.read".into(),
            module: Some("pms".into()),
            destination: "pms".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    /// Native PromptPay payment-status read on the caller's Holding unit.
    pub async fn payment_status(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        id: String,
    ) -> Result<PmsPaymentStatusView, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        let facts = PmsPaymentStatusFacts {
                            company_id: company.as_str().to_owned(),
                            id,
                        };
                        let mut repository = PgPmsPaymentStatusRead::new(connection);
                        Ok(pms_payment_status(&facts, &mut repository).await?)
                    })
                },
            )
            .await
    }

    /// Native public-quote issuance on the caller's Holding unit. The
    /// booking-mail config is held as an `Arc` like the clock (the deferred
    /// executor requires a `Clone` closure) and bound at construction via
    /// `with_booking_mail_config`/`booking_mail_config`; fail closed when
    /// the runtime env pair is absent.
    pub async fn public_quote(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        property_id: String,
        raw: Value,
    ) -> Result<PublicQuoteResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let config = self.booking_mail.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let config = config.clone();
                    let property_id = property_id.clone();
                    let raw = raw.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        let Some(config) = config else {
                            return Err(unavailable().into());
                        };
                        let mut repository = PgPmsBookingMailRepository::new(connection);
                        let now = clock.now().get();
                        public_quote(&mut repository, &config, &property_id, &raw, now).await
                    })
                },
            )
            .await
    }

    /// Native public booking payment-status read (and the settlement
    /// reconcile it drives) on the caller's Holding unit, mirroring
    /// `public_quote` above. The history guard, Stripe reader and
    /// booking-mail cipher are bound inline here exactly like the refund
    /// guard/provider/mail at the refund command site (`:1519` precedent):
    /// the guard preserves the retained disabled contract, the reader
    /// fails closed per mode without its configured credential, and the
    /// cipher derives from the same retained env secret as the booking-mail
    /// config. Fail closed when the runtime config/cipher env is absent.
    pub async fn booking_payment_status(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        token: String,
    ) -> Result<PublicBookingPaymentStatus, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let config = self.booking_mail.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let config = config.clone();
                    let token = token.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        let Some(config) = config else {
                            return Err(unavailable().into());
                        };
                        let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
                            return Err(unavailable().into());
                        };
                        let guard = PmsBookingPurchaseGuardImpl;
                        let stripe = PmsBookingStripeReaderImpl::from_env();
                        let mut repository = PgPmsBookingMailRepository::new(connection);
                        let now = clock.now().get();
                        booking_payment_status(
                            &mut repository,
                            &stripe,
                            &cipher,
                            &guard,
                            &config,
                            &token,
                            now,
                        )
                        .await
                    })
                },
            )
            .await
    }

    /// Staff booking availability/quote search on the caller's Holding
    /// unit (mirrors retained `staffBookingSearch`): `pms.reservations`
    /// permission plus the history purchase guard stay composition-side;
    /// the trial-only producer writes nothing.
    pub async fn staff_booking_search(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        property_id: String,
        action: String,
        input: Value,
    ) -> Result<PmsHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: "pms.reservations".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let property_id = property_id.clone();
                    let action = action.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.reservations")?;
                        let guard = PmsBookingPurchaseGuardImpl;
                        guard.require_history(&property_id).await?;
                        let workspace = current.selection().workspace();
                        let scope = StaffBookingScope {
                            company_id: workspace.company_id.as_str().to_owned(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            beta: current.beta(),
                        };
                        let now = clock.now().get();
                        let data = staff_booking_search_on_postgres(
                            connection,
                            &scope,
                            &property_id,
                            &action,
                            &input,
                            now,
                        )
                        .await?;
                        Ok(PmsHttpResponse {
                            data,
                            context: serde_json::json!({}),
                        })
                    })
                },
            )
            .await
    }

    /// Staff booking-change composite behind the authorizer unit
    /// (mirrors retained staff lane): `pms.approve` when the request
    /// carries the override flag, else `pms.reservations`; module gate
    /// `pms`. Quote actions run trial-only on the plain adapter;
    /// confirm actions run on the capture-bound repository with both
    /// Stripe ports and the mail cipher, exactly as the guest mounts.
    /// Fails closed without booking-mail config (or cipher env on
    /// confirm).
    #[allow(clippy::too_many_arguments)]
    pub async fn staff_booking_change(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        slug: String,
        action: String,
        reservation_id: String,
        reason: String,
        override_flag: bool,
        items: Option<Value>,
        proposal_token: Option<String>,
        idempotency_key: String,
    ) -> Result<StaffBookingChangeOutcome, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let booking_mail = self.booking_mail.clone();
        let permission = if override_flag {
            "pms.approve"
        } else {
            "pms.reservations"
        };
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let booking_mail = booking_mail.clone();
                    let slug = slug.clone();
                    let action = action.clone();
                    let reservation_id = reservation_id.clone();
                    let reason = reason.clone();
                    let items = items.clone();
                    let proposal_token = proposal_token.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission(permission)?;
                        let Some(config) = booking_mail.clone() else {
                            return Err(unavailable().into());
                        };
                        let actor = pms_actor(&current)?;
                        let authority = PmsStaffBookingAuthority {
                            user_id: actor.user_id,
                            company_id: actor.company_id,
                            branch_id: actor.branch_id,
                            department_id: actor.department_id,
                            beta: current.beta(),
                            reservation_id,
                            reason,
                            override_flag,
                        };
                        let guard = PmsBookingPurchaseGuardImpl;
                        let now = clock.now().get();
                        // Owner Error is PgTransactionError<BusinessError>,
                        // the same alias as this crate's Error (:146), so
                        // `?` carries codes through unchanged. Branch
                        // here exactly like the guest mounts (plain repo
                        // for the trial-only quote :3377, capturing repo
                        // for confirm :3412); the owner also exports the
                        // staff_booking_change dispatch over both.
                        if let Some(kind) = action.strip_suffix("-quote") {
                            let mut repository = PgPmsBookingMailRepository::new(connection);
                            // Missing items forwards Null; the owner
                            // parse_change_items refuses PMS_CHANGE_INPUT.
                            let raw = serde_json::json!({"items": items});
                            let quoted = staff_change_quote(
                                &mut repository,
                                &guard,
                                &config,
                                &authority,
                                kind,
                                &raw,
                                now,
                            )
                            .await?;
                            Ok(StaffBookingChangeOutcome::Quote(quoted))
                        } else {
                            let Some(kind) = action.strip_suffix("-confirm") else {
                                // Router allow-list makes this unreachable.
                                return Err(BusinessError::new(
                                    FailureKind::InvalidInput,
                                    "PMS_STAFF_BOOKING_CHANGE_INVALID",
                                    "Use one bounded staff booking change request.",
                                )
                                .into());
                            };
                            let Some(token) = proposal_token.filter(|token| !token.is_empty())
                            else {
                                return Err(BusinessError::new(
                                    FailureKind::InvalidInput,
                                    "PMS_STAFF_BOOKING_CHANGE_INVALID",
                                    "Use one bounded staff booking change request.",
                                )
                                .into());
                            };
                            let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
                                return Err(unavailable().into());
                            };
                            let mut repository = CapturingBookingRepository::new(
                                PgPmsBookingMailRepository::new(connection),
                                Arc::clone(&clock),
                            );
                            let stripe = PmsBookingStripeImpl::from_env();
                            let reader = PmsBookingStripeReaderImpl::from_env();
                            let confirmed = staff_change_confirm(
                                &mut repository,
                                &stripe,
                                &reader,
                                &cipher,
                                &guard,
                                &config,
                                &authority,
                                &slug,
                                &token,
                                &idempotency_key,
                                Some(kind),
                                now,
                            )
                            .await?;
                            Ok(StaffBookingChangeOutcome::Confirm(confirmed))
                        }
                    })
                },
            )
            .await
    }

    /// Pool-bound public-quote issuance (anonymous, like
    /// `public_offers` below): the authorizer-bound `public_quote`
    /// above requires a Holding Account proof, which public guests do
    /// not hold, so anonymous issuance runs on the bound Holding pool
    /// unit instead. Quote issuance is trial-only (no capture), so the
    /// plain PostgreSQL adapter suffices; fails closed without pool
    /// or booking-mail config (the signing secret lives there).
    pub async fn public_quote_pooled(
        &self,
        property_id: String,
        raw: Value,
    ) -> Result<PublicQuoteResponse, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = PgPmsBookingMailRepository::new(&mut unit);
        let now = self.clock.now().get();
        let quote = public_quote(&mut repository, &config, &property_id, &raw, now)
            .await
            .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(quote)
    }

    /// Pool-bound public-booking offers (availability) for anonymous
    /// callers: the Holding/unit authority of the authorizer-bound
    /// reads cannot apply (no Account session exists on the public
    /// surface), so the read runs on the bound Holding pool inside one
    /// transaction the locked-snapshot reads require. The Holding is
    /// already resolved by the HTTP target (host + slug); published
    /// state and pricing stay owner rules. Fails closed without a pool.
    pub async fn public_offers(
        &self,
        search: Value,
        property_id: Option<String>,
    ) -> Result<Vec<PmsPublicOffersHotel>, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = PgPmsBookingMailRepository::new(&mut unit);
        let now = self.clock.now().get();
        let offers = public_offers(&mut repository, &search, property_id.as_deref(), now)
            .await
            .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(offers)
    }

    /// Pool-bound public-booking catalog read (anonymous, like
    /// `public_offers` above): every published hotel rendered with
    /// only approved attachment publications, on the bound Holding
    /// pool inside one transaction. Fails closed without a pool.
    pub async fn public_catalog(&self) -> Result<Vec<serde_json::Value>, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = PgPmsBookingMailRepository::new(&mut unit);
        let catalog = public_catalog(&mut repository).await.map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(catalog)
    }

    /// Pool-bound public-booking rate-limit check: bumps the caller's
    /// bucket on the bound Holding pool inside one transaction and fails
    /// with `PMS_RATE_LIMIT` past the explicit limit. Fails closed
    /// without a pool.
    pub async fn booking_rate_limit(&self, key: &str, limit: i64) -> Result<(), BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = PgPmsBookingMailRepository::new(&mut unit);
        let now = self.clock.now().get();
        booking_rate_limit(&mut repository, key, Some(limit), now)
            .await
            .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(())
    }
    /// Pool-bound guest booking document read (link-token authorized,
    /// anonymous surface): same pool/transaction shape as
    /// `public_catalog`, with the composition purchase guard bound
    /// exactly as at sibling pooled wrappers. Fails closed without
    /// a pool.
    pub async fn public_document(
        &self,
        token: String,
        document_id: String,
    ) -> Result<PmsGuestDocumentResponse, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = PgPmsBookingMailRepository::new(&mut unit);
        let guard = PmsBookingPurchaseGuardImpl;
        let now = self.clock.now().get();
        let document = guest_booking_document(&mut repository, &guard, &token, &document_id, now)
            .await
            .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(document)
    }

    /// Pool-bound guest booking manage read (link-token authorized,
    /// anonymous surface): same pool/transaction shape as
    /// `public_document`, with the booking-mail config bound exactly
    /// as at `public_recover` (the owner needs the config secret for
    /// the pending-change payment token). Fails closed without a
    /// pool or mail config.
    pub async fn public_manage(
        &self,
        token: String,
    ) -> Result<PmsManageBookingResponse, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = PgPmsBookingMailRepository::new(&mut unit);
        let guard = PmsBookingPurchaseGuardImpl;
        let now = self.clock.now().get();
        let managed = manage_booking(&mut repository, &guard, &config, &token, now)
            .await
            .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(managed)
    }

    /// Pool-bound public-booking access recovery (anonymous): the
    /// owner queues the recovery mail inside the same transaction,
    /// with the booking-mail config and cipher bound exactly as at
    /// `booking_payment_status_pooled`. Fails closed without pool,
    /// mail config or cipher env.
    pub async fn public_recover(
        &self,
        holding_slug: &str,
        number: String,
        email: String,
    ) -> Result<String, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = PgPmsBookingMailRepository::new(&mut unit);
        let guard = PmsBookingPurchaseGuardImpl;
        let now = self.clock.now().get();
        let token_id = uuid::Uuid::new_v4().to_string();
        let email_id = uuid::Uuid::new_v4().to_string();
        let message = recover_booking_access(
            &mut repository,
            &guard,
            &cipher,
            &config,
            holding_slug,
            &number,
            &email,
            &token_id,
            &email_id,
            now,
        )
        .await
        .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(message)
    }

    /// Pool-bound public-booking payment-status poll (anonymous, like
    /// `public_offers` above): settle-reconcile plus status read on the
    /// Holding pool unit, with the capture-bound repository, the real
    /// Stripe reader, the booking-mail cipher and the history guard
    /// bound exactly as at the authorizer-bound call site above. The
    /// attempt token signature is the authority; fails closed without
    /// pool, mail config or cipher env.
    pub async fn booking_payment_status_pooled(
        &self,
        token: String,
    ) -> Result<PublicBookingPaymentStatus, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = CapturingBookingRepository::new(
            PgPmsBookingMailRepository::new(&mut unit),
            Arc::clone(&self.clock),
        );
        let guard = PmsBookingPurchaseGuardImpl;
        let stripe = PmsBookingStripeReaderImpl::from_env();
        let now = self.clock.now().get();
        let status = booking_payment_status(
            &mut repository,
            &stripe,
            &cipher,
            &guard,
            &config,
            &token,
            now,
        )
        .await
        .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(status)
    }

    /// Pool-bound booking-payment reconcile by payment id (POS Stripe
    /// drain caller, like the poll above): settlement reconcile on the
    /// Holding pool unit, with the capture-bound repository, the real
    /// Stripe reader, the booking-mail cipher and config bound exactly
    /// as at the payment-status call site. The retained settle-existing
    /// purchase authority stays with this pool unit wrapper
    /// (`booking.rs` reconcile note); fails closed without pool, mail
    /// config or cipher env.
    pub async fn reconcile_booking_payment_pooled(
        &self,
        payment_id: String,
    ) -> Result<PmsBookingSettlementOutcome, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = CapturingBookingRepository::new(
            PgPmsBookingMailRepository::new(&mut unit),
            Arc::clone(&self.clock),
        );
        let stripe = PmsBookingStripeReaderImpl::from_env();
        let now = self.clock.now().get();
        let outcome =
            reconcile_booking_payment(&mut repository, &stripe, &cipher, &config, &payment_id, now)
                .await
                .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(outcome)
    }

    /// Pool-bound booking-payment drain turn (Holding jobs caller, like
    /// the reconcile above): one bounded turn on the Holding pool unit —
    /// reconcile every due attempt, then process every due refund — with
    /// the capture-bound repository, the real Stripe reader, the
    /// booking-mail cipher and config bound exactly as at the
    /// payment-status call site. The refund leg stays fail-closed
    /// (`UnavailablePmsBookingRefundProcessor`): no system-actor Finance
    /// effects binding exists for the pooled worker yet, so each due
    /// refund records its failure code and stays due instead of minting
    /// a settlement here. Fails closed without pool, mail config or
    /// cipher env.
    pub async fn drain_booking_payments_pooled(
        &self,
    ) -> Result<PmsBookingPaymentDrainReport, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = CapturingBookingRepository::new(
            PgPmsBookingMailRepository::new(&mut unit),
            Arc::clone(&self.clock),
        );
        let stripe = PmsBookingStripeReaderImpl::from_env();
        let refunds = UnavailablePmsBookingRefundProcessor;
        let now = self.clock.now().get();
        let report = drain_pending_booking_payments(
            &mut repository,
            &stripe,
            &cipher,
            &config,
            &refunds,
            now,
        )
        .await
        .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(report)
    }

    /// Pool-bound public reservation creation (anonymous, like the
    /// poll above): creation, payment-attempt insert, money capture
    /// and checkout-session creation run on the Holding pool unit with
    /// the capture-bound repository and both real Stripe ports. The
    /// retained new-work purchase wrapper and snapshot
    /// receipt-allocation hydrate stay caller-side gaps (see the owner
    /// producer note); everything else fails closed without pool, mail
    /// config or cipher env.
    pub async fn create_public_reservation(
        &self,
        slug: String,
        raw: Value,
        key: String,
    ) -> Result<PublicBookingResponse, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = CapturingBookingRepository::new(
            PgPmsBookingMailRepository::new(&mut unit),
            Arc::clone(&self.clock),
        );
        let guard = PmsBookingPurchaseGuardImpl;
        let stripe = PmsBookingStripeImpl::from_env();
        let reader = PmsBookingStripeReaderImpl::from_env();
        let now = self.clock.now().get();
        let created = create_public_reservation(
            &mut repository,
            &stripe,
            &reader,
            &cipher,
            &guard,
            &config,
            &slug,
            &raw,
            &key,
            now,
        )
        .await
        .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(created)
    }

    /// Pool-bound guest change/cancel quote (anonymous, like the
    /// poll above): signed-proposal issuance on the Holding pool unit
    /// with the history guard bound as at the payment-status call
    /// site. The presented management-token hash is the authority;
    /// fails closed without pool or booking-mail config (the signing
    /// secret lives there). Trial-only — no capture, so the plain
    /// PostgreSQL adapter suffices.
    pub async fn public_change_quote(
        &self,
        token: String,
        kind: String,
        raw: Value,
    ) -> Result<PublicChangeQuoteResponse, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = PgPmsBookingMailRepository::new(&mut unit);
        let guard = PmsBookingPurchaseGuardImpl;
        let now = self.clock.now().get();
        let quoted =
            public_change_quote(&mut repository, &guard, &config, &token, &kind, &raw, now)
                .await
                .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(quoted)
    }

    /// Pool-bound guest change/cancel confirm (anonymous, like the
    /// creation above): inline apply or the `purpose='change'`
    /// attempt insert, money capture and checkout-session creation run
    /// on the Holding pool unit with the capture-bound repository and
    /// both real Stripe ports. Fails closed without pool, mail config
    /// or cipher env.
    #[allow(clippy::too_many_arguments)]
    pub async fn confirm_booking_change(
        &self,
        slug: String,
        token: String,
        proposal_token: String,
        key: String,
        kind: String,
    ) -> Result<PublicBookingResponse, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = CapturingBookingRepository::new(
            PgPmsBookingMailRepository::new(&mut unit),
            Arc::clone(&self.clock),
        );
        let guard = PmsBookingPurchaseGuardImpl;
        let stripe = PmsBookingStripeImpl::from_env();
        let reader = PmsBookingStripeReaderImpl::from_env();
        let now = self.clock.now().get();
        let confirmed = confirm_booking_change(
            &mut repository,
            &stripe,
            &reader,
            &cipher,
            &guard,
            &config,
            &slug,
            &token,
            &proposal_token,
            &key,
            Some(kind.as_str()),
            now,
        )
        .await
        .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(confirmed)
    }

    /// Pool-bound guest whole-booking cancel (anonymous composite):
    /// the cancel quote + inline confirm run on the Holding pool unit
    /// with the same bindings as the confirm above. Fails closed
    /// without pool, mail config or cipher env.
    pub async fn cancel_public_reservation(
        &self,
        slug: String,
        token: String,
    ) -> Result<PublicBookingResponse, BusinessError> {
        let Some(pool) = self.pool.clone() else {
            return Err(unavailable());
        };
        let Some(config) = self.booking_mail.clone() else {
            return Err(unavailable());
        };
        let Some(cipher) = PmsBookingMailCipherImpl::from_env() else {
            return Err(unavailable());
        };
        let mut unit = pool.raw().begin().await.map_err(|_| unavailable())?;
        let mut repository = CapturingBookingRepository::new(
            PgPmsBookingMailRepository::new(&mut unit),
            Arc::clone(&self.clock),
        );
        let guard = PmsBookingPurchaseGuardImpl;
        let stripe = PmsBookingStripeImpl::from_env();
        let reader = PmsBookingStripeReaderImpl::from_env();
        let now = self.clock.now().get();
        let cancelled = cancel_public_reservation(
            &mut repository,
            &stripe,
            &reader,
            &cipher,
            &guard,
            &config,
            &slug,
            &token,
            now,
        )
        .await
        .map_err(business)?;
        unit.commit().await.map_err(|_| unavailable())?;
        Ok(cancelled)
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: PmsBoardSelection,
    ) -> Result<PmsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let selection = selection.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        let actor = pms_actor(current)?;
                        let now = clock.now().get();
                        // Staff rows are precomputed on this connection
                        // before PgPmsBoardRead borrows it: the board
                        // owner calls staff() unconditionally, and two
                        // live &mut PgConnection borrows cannot coexist.
                        let mut staff = precompute_staff_directory(
                            connection,
                            &actor.company_id,
                            &[actor.branch_id.clone()],
                            now,
                        )
                        .await?;
                        let mut repository = PgPmsBoardRead::new(connection);
                        let mut entitlement = PmsEntitlementImpl;
                        let data = pms_room_board(
                            &actor,
                            &selection,
                            &mut repository,
                            &mut staff,
                            &mut entitlement,
                            now,
                        )
                        .await?;
                        Ok(PmsHttpResponse {
                            data: data.value(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn front_desk<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: PmsFrontDeskSelection,
    ) -> Result<PmsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let selection = selection.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        let actor = pms_actor(current)?;
                        let mut repository = PgPmsFrontDeskRead::new(connection);
                        let mut entitlement = PmsEntitlementImpl;
                        let now = clock.now().get();
                        let data = pms_front_desk(
                            &actor,
                            &selection,
                            &mut repository,
                            &mut entitlement,
                            now,
                        )
                        .await?;
                        Ok(PmsHttpResponse {
                            data: data.value(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Bare workspace read on the exact `/pms` path. The selection was
    /// already parsed and bounded at ingress. The owner use case
    /// (`pms_workspace`) owns property resolution, per-view dispatch,
    /// visibility, readiness and every gated companion section; PMS
    /// tables run through `PgPmsWorkspaceRead` on this authorizer-bound
    /// connection and cross-owner facts are precomputed on the same
    /// connection before the repository borrows it (see
    /// `pms_workspace_facts`), exactly like the night-audit guard.
    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: PmsWorkspaceSelection,
    ) -> Result<PmsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selection = selection.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        let actor = pms_actor(current)?;
                        let now = clock.now().get();
                        // No composition require_action pre-call: the owner
                        // use case repeats it as its first statement
                        // (pms_workspace.rs:341). Skipping it here lets the
                        // department/beta gate below fire after the TS
                        // wrapper purchases gate, like TS.
                        // purchases and fire the history gate before the
                        // owner call. Disabled mode reads no facts and
                        // attaches nothing; the owner entitlement stub
                        // stays inert behind this gate.
                        let mode = pms_package_mode()?;
                        let purchases_enforced = mode == PackageEnforcementMode::Enforced;
                        let purchases = if mode == PackageEnforcementMode::Disabled {
                            None
                        } else {
                            let catalogue = current_package_catalogue()?;
                            let facts = PgCapabilityDecisionReader::new(
                                company.clone(),
                                connection,
                                &catalogue,
                            )
                            .facts()
                            .await?;
                            Some(purchased_accesses(
                                &catalogue,
                                &facts,
                                company.as_str(),
                                &PMS_PURCHASE_CAPABILITIES.map(str::to_owned),
                                mode,
                                TimestampMillis::new(now),
                            )?)
                        };
                        if purchases
                            .as_ref()
                            .is_some_and(|accesses| !accesses["pms.front-desk"].history)
                        {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "PACKAGE_REQUIRED",
                                "This package does not permit the requested Hotel workspace.",
                            )
                            .into());
                        }
                        // TS application gate (application/pms.ts:1182-1183):
                        // department-scoped or beta actors are refused here,
                        // after the wrapper purchases gate and before any
                        // property read. Message is byte-identical to TS
                        // (no trailing period); the owner repeats both
                        // checks, so this gate is the bare-path authority
                        // without touching shared owner/domain gates.
                        if actor.department_id.is_some() || current.beta() {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "PMS_BRANCH_REQUIRED",
                                "Select a company or branch area",
                            )
                            .into());
                        }
                        // History gate runs inside the owner use case
                        // (entitlement.require_history); department/beta
                        // already refused above (owner repeats both).
                        // `current.beta()` is passed through below.
                        let mut repository = PgPmsBoardRead::new(connection);
                        let properties = validate_properties(
                            &actor,
                            repository
                                .properties(&actor.company_id, actor.branch_id.as_deref())
                                .await?,
                        )?;
                        let selected = match selection.property_id.as_deref() {
                            Some(id) => Some(
                                properties
                                    .iter()
                                    .find(|row| row.id == id)
                                    .cloned()
                                    .ok_or_else(pms_property_not_found)?,
                            ),
                            None => properties.first().cloned(),
                        };
                        // Cross-owner facts are read on this connection
                        // before PgPmsWorkspaceRead borrows it (night-audit
                        // guard precedent, pms.rs:4926-4933). `selected`
                        // mirrors the owner resolution (property_id find,
                        // else first); the owner re-resolves on the
                        // workspace repository.
                        let mut cross_owner =
                            precompute_workspace_cross_owner(connection, &actor, selected.as_ref())
                                .await?;
                        // Staff rows (TS `readAssignments`) precomputed on
                        // this connection before the repository borrows it,
                        // like cross-owner facts above. The owner asks for
                        // selected.branch ?? actor.branch, so cache both
                        // distinct branches; views whose staff gate is off
                        // run no query (domain `gates()` is the single
                        // source for the staff clause).
                        let mut staff_branches: Vec<Option<String>> = Vec::new();
                        if gates(&actor, &selection, selected.is_some()).staff {
                            staff_branches.push(actor.branch_id.clone());
                            if let Some(row) = &selected {
                                let branch = Some(row.branch_id.clone());
                                if !staff_branches.contains(&branch) {
                                    staff_branches.push(branch);
                                }
                            }
                        }
                        let mut staff_directory = precompute_staff_directory(
                            connection,
                            &actor.company_id,
                            &staff_branches,
                            now,
                        )
                        .await?;
                        let mut repository = PgPmsWorkspaceRead::new(connection);
                        let mut entitlement = PmsPurchasesEntitlement {
                            enforced: purchases_enforced,
                            history_allowed: purchases
                                .as_ref()
                                .is_some_and(|accesses| accesses["pms.front-desk"].history),
                        };
                        let data = pms_workspace(
                            &actor,
                            current.beta(),
                            &selection,
                            &mut repository,
                            &mut cross_owner,
                            &mut staff_directory,
                            &mut entitlement,
                            now,
                        )
                        .await?;
                        // data is PmsWorkspaceData: its dashboard_has_stays
                        // already rides on snapshot and its
                        // transfer_bank_evidence clone already rides on
                        // workspace (domain/room_board.rs:461,503-505), so
                        // only workspace.value() is served, plus the TS
                        // wrapper's `purchases` sibling key when
                        // enforcement is not disabled (adapters/pms.ts:638).
                        let mut data = data.workspace.value();
                        if let Some(accesses) = purchases.as_ref() {
                            if let Some(object) = data.as_object_mut() {
                                object.insert("purchases".into(), pms_purchases_value(accesses));
                            }
                        }
                        Ok(PmsHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Native PMS refund request-context read (request + payment property,
    /// account and livemode) over the caller's owner connection. Read-only;
    /// no unit, lock or write. The mutation that consumes the context keeps
    /// its own permission and transaction in the caller.
    pub async fn refund_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: PmsRefundContextSelection,
    ) -> Result<PmsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let selection = selection.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        let mut repository = PgPmsRefundRepository::new(connection);
                        let refund_context = repository
                            .request_with_payment_context(&selection.request_id, company.as_str())
                            .await?
                            .ok_or_else(|| {
                                BusinessError::new(
                                    FailureKind::NotFound,
                                    "PMS_REFUND_CONTEXT_ABSENT",
                                    "No such refund request for the current Company.",
                                )
                            })?;
                        Ok(PmsHttpResponse {
                            data: serde_json::to_value(&refund_context)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one native booking-refund command (`request`, `approve`,
    /// `settle`, `retry`, `recover-receipt`, `finance`) over PMS-owned rows.
    /// The transport action/command were already bounded at ingress; the
    /// actor, Company scope, purchase guard and IAM linked-person snapshot
    /// (`command_iam_metadata().person_user_ids`, for the independent
    /// approval/retry `samePerson` gate) come from the authorized context,
    /// never from the command. `requestedBy` is likewise session-derived.
    /// The Stripe provider is the real POS-client port and the purchase
    /// guard preserves the retained disabled contract (above). Finance
    /// effects are posted on this connection before commit — after the
    /// owner writes, once the repository is dropped, exactly like
    /// `stripe_refund_approve` — so a poster failure rolls back the PMS
    /// writes. Settle mail intents recorded by the mail port are drained
    /// the same way (sealed refund mail on this connection, before
    /// commit); absent booking-mail config/cipher fails closed.
    pub async fn refund(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        action: String,
        command: Value,
    ) -> Result<PmsHttpResponse, Error> {
        // Retained permission table (`operationPermission` / route gates):
        // refund.request is cashier work, approve/retry are PMS approval,
        // recovery is Finance approval, the finance list is Finance read.
        // HTTP settle has no retained actor (the TS path is the provider
        // worker), so it takes approver-grade PMS permission.
        let permission = match action.as_str() {
            "request" => "pms.cashier",
            "approve" | "settle" | "retry" => "pms.approve",
            "recover-receipt" => "finance.approve",
            "finance" => "finance.read",
            _ => return Err(refund_command_invalid().into()),
        };
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let pool = self.pool.clone();
        let booking_mail_config = self.booking_mail.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsRefundSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let action = action.clone();
                    let command = command.clone();
                    let pool = pool.clone();
                    let booking_mail_config = booking_mail_config.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let actor = pms_actor(current)?;
                        let person_ids: Vec<String> = current
                            .command_iam_metadata()
                            .person_user_ids
                            .iter()
                            .map(|id| id.as_str().to_owned())
                            .collect();
                        let now = clock.now().get();
                        let guard = PmsRefundPurchaseGuardImpl;
                        let provider = PmsRefundProviderImpl::new(pool.clone());
                        let mail = PmsRefundMailImpl::new();
                        let mut repository = PgPmsRefundRepository::new(connection);
                        let data = match action.as_str() {
                            "request" => {
                                let wanted = command
                                    .get("wanted")
                                    .and_then(Value::as_array)
                                    .ok_or_else(refund_command_invalid)?;
                                let mut selections = Vec::with_capacity(wanted.len());
                                for part in wanted {
                                    selections.push(PmsRefundSelection {
                                        stay_id: refund_field(part, "stayId")?.to_owned(),
                                        amount: part
                                            .get("amount")
                                            .and_then(Value::as_i64)
                                            .filter(|amount| *amount > 0)
                                            .ok_or_else(refund_command_invalid)?,
                                    });
                                }
                                let request_id = command
                                    .get("requestId")
                                    .and_then(Value::as_str)
                                    .filter(|value| !value.is_empty())
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                                let result = request_refund(
                                    &mut repository,
                                    refund_field(&command, "paymentId")?,
                                    refund_field(&command, "propertyId")?,
                                    &selections,
                                    refund_field(&command, "reason")?,
                                    &actor.user_id,
                                    &request_id,
                                    now,
                                )
                                .await?;
                                serde_json::to_value(&result)
                                    .map_err(|_| Error::from(unavailable()))?
                            }
                            "approve" => {
                                // Poster facts are read before the owner
                                // write: `approval_target` only resolves a
                                // `requested` row, which approval consumes.
                                let target = repository
                                    .approval_target(
                                        refund_field(&command, "id")?,
                                        company.as_str(),
                                    )
                                    .await?;
                                let pre_property = match &target {
                                    Some((_, property_id)) => {
                                        repository.property(property_id).await?
                                    }
                                    None => None,
                                };
                                let outcome = approve_refund(
                                    &mut repository,
                                    &guard,
                                    &actor,
                                    &person_ids,
                                    refund_field(&command, "id")?,
                                    now,
                                )
                                .await?;
                                let property =
                                    pre_property.ok_or_else(|| Error::from(unavailable()))?;
                                let request = repository
                                    .request(&outcome.result.id)
                                    .await?
                                    .ok_or_else(|| Error::from(unavailable()))?;
                                let mut guest_ids: Vec<String> = Vec::new();
                                for part in &parse_parts(&request.allocations_json)? {
                                    if !guest_ids.contains(&part.guest_account_id) {
                                        guest_ids.push(part.guest_account_id.clone());
                                    }
                                }
                                drop(repository);
                                let finance_actor = FinanceActor {
                                    user_id: current.user_id().clone(),
                                    holding_id: current.holding_id().clone(),
                                    company_id: company.clone(),
                                    assignment_id: current.selection().assignment().id.clone(),
                                };
                                post_booking_refund_effects(
                                    connection,
                                    &finance_actor,
                                    clock.as_ref(),
                                    &actor,
                                    &property,
                                    &outcome.effects,
                                    &guest_ids,
                                )
                                .await?;
                                refund_outcome_value(&outcome.result, &outcome.effects)
                            }
                            "settle" => {
                                let outcomes = settle_refund(
                                    &mut repository,
                                    &provider,
                                    &guard,
                                    &mail,
                                    refund_field(&command, "id")?,
                                    now,
                                )
                                .await?;
                                // Poster/mail facts per outcome, read while
                                // the repository still borrows the unit.
                                let mut jobs: Vec<(
                                    PmsRefundProperty,
                                    Vec<String>,
                                    PmsRefundPayment,
                                )> = Vec::with_capacity(outcomes.len());
                                for outcome in &outcomes {
                                    let request = repository
                                        .request(&outcome.result.id)
                                        .await?
                                        .ok_or_else(|| Error::from(unavailable()))?;
                                    let payment = repository
                                        .payment_by_id(&request.payment_id)
                                        .await?
                                        .ok_or_else(|| Error::from(unavailable()))?;
                                    let property = repository
                                        .property(&payment.property_id)
                                        .await?
                                        .ok_or_else(|| Error::from(unavailable()))?;
                                    let mut guest_ids: Vec<String> = Vec::new();
                                    for part in &parse_parts(&request.allocations_json)? {
                                        if !guest_ids.contains(&part.guest_account_id) {
                                            guest_ids.push(part.guest_account_id.clone());
                                        }
                                    }
                                    for document in &outcome.effects.documents {
                                        if !guest_ids.contains(&document.guest_account_id) {
                                            guest_ids.push(document.guest_account_id.clone());
                                        }
                                    }
                                    jobs.push((property, guest_ids, payment));
                                }
                                let queued = mail.drain()?;
                                if queued.len() != outcomes.len() {
                                    return Err(Error::from(unavailable()));
                                }
                                drop(repository);
                                let finance_actor = FinanceActor {
                                    user_id: current.user_id().clone(),
                                    holding_id: current.holding_id().clone(),
                                    company_id: company.clone(),
                                    assignment_id: current.selection().assignment().id.clone(),
                                };
                                for ((property, guest_ids, _payment), outcome) in
                                    jobs.iter().zip(outcomes.iter())
                                {
                                    post_booking_refund_effects(
                                        connection,
                                        &finance_actor,
                                        clock.as_ref(),
                                        &actor,
                                        property,
                                        &outcome.effects,
                                        guest_ids,
                                    )
                                    .await?;
                                }
                                // Drain the recorded refund mails onto this
                                // connection (see `PmsRefundMailImpl`): one
                                // sealed kind=`refund` mail per settled
                                // outcome, still inside the unit.
                                let mail_config = booking_mail_config
                                    .clone()
                                    .ok_or_else(|| Error::from(unavailable()))?;
                                let cipher = PmsBookingMailCipherImpl::from_env()
                                    .ok_or_else(|| Error::from(unavailable()))?;
                                for (
                                    (property, _guest_ids, payment),
                                    (reservation_id, holding_slug),
                                ) in jobs.iter().zip(queued.iter())
                                {
                                    if payment.reservation_id != *reservation_id
                                        || payment.holding_slug != *holding_slug
                                    {
                                        return Err(Error::from(unavailable()));
                                    }
                                    queue_booking_mail_on_postgres(
                                        connection,
                                        &cipher,
                                        &mail_config,
                                        &property.id,
                                        reservation_id,
                                        holding_slug,
                                        PmsBookingMailKind::Refund,
                                        &uuid::Uuid::new_v4().to_string(),
                                        &uuid::Uuid::new_v4().to_string(),
                                        now,
                                    )
                                    .await
                                    .map_err(business)?;
                                }
                                Value::Array(
                                    outcomes
                                        .iter()
                                        .map(|outcome| {
                                            refund_outcome_value(&outcome.result, &outcome.effects)
                                        })
                                        .collect(),
                                )
                            }
                            "retry" => {
                                let result = retry_refund(
                                    &mut repository,
                                    &provider,
                                    &guard,
                                    &actor,
                                    &person_ids,
                                    refund_field(&command, "id")?,
                                    refund_field(&command, "reason")?,
                                    now,
                                )
                                .await?;
                                serde_json::to_value(&result)
                                    .map_err(|_| Error::from(unavailable()))?
                            }
                            "recover-receipt" => {
                                // Poster facts are read before the owner
                                // write: `recovery_payment` only resolves a
                                // `refund_review` payment awaiting recovery.
                                let pre_payment = repository
                                    .recovery_payment(
                                        refund_field(&command, "id")?,
                                        company.as_str(),
                                    )
                                    .await?;
                                let pre_guest = match &pre_payment {
                                    Some(payment) => {
                                        repository
                                            .stay_account(
                                                &payment.property_id,
                                                &payment.reservation_id,
                                            )
                                            .await?
                                    }
                                    None => None,
                                };
                                let pre_property = match &pre_payment {
                                    Some(payment) => {
                                        repository.property(&payment.property_id).await?
                                    }
                                    None => None,
                                };
                                let outcome = recover_receipt(
                                    &mut repository,
                                    &provider,
                                    &guard,
                                    &actor,
                                    refund_field(&command, "id")?,
                                    refund_field(&command, "reason")?,
                                    now,
                                )
                                .await?;
                                let property =
                                    pre_property.ok_or_else(|| Error::from(unavailable()))?;
                                let guest_ids =
                                    pre_guest.map(|guest| vec![guest]).unwrap_or_default();
                                drop(repository);
                                let finance_actor = FinanceActor {
                                    user_id: current.user_id().clone(),
                                    holding_id: current.holding_id().clone(),
                                    company_id: company.clone(),
                                    assignment_id: current.selection().assignment().id.clone(),
                                };
                                post_booking_refund_effects(
                                    connection,
                                    &finance_actor,
                                    clock.as_ref(),
                                    &actor,
                                    &property,
                                    &outcome.effects,
                                    &guest_ids,
                                )
                                .await?;
                                refund_outcome_value(&outcome.result, &outcome.effects)
                            }
                            "finance" => {
                                let rows =
                                    refunds_for_finance(&mut repository, &actor, now).await?;
                                serde_json::to_value(&rows)
                                    .map_err(|_| Error::from(unavailable()))?
                            }
                            _ => return Err(Error::from(refund_command_invalid())),
                        };
                        Ok(PmsHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Approve one requested counter-Stripe refund (TS
    /// `approvePmsStripeRefund`, `application/pms-stripe.ts:491-518`) over
    /// PMS-owned rows. The purchased unit is held across
    /// `approve_stripe_refund` and the effects post: `execute_with_sources`
    /// commits only when this closure returns `Ok`, so a poster failure
    /// rolls back the PMS writes exactly as TS `tx.persistEffects`
    /// (`pms-stripe.ts:512`, inside the approval transaction) rolling back
    /// on failure. The Rust service defers its PMS writes until after the
    /// accounting gate and returns the effects declaratively
    /// (`application/stripe_refund.rs:262-274`), so posting them here,
    /// before commit, is the only point where rollback still covers both.
    /// The purchase guard is the w220 `PgPmsStripeRefundPurchaseGuard`
    /// default (retained disabled contract until enforced facts are bound).
    /// The bound poster is the real Finance poster
    /// (`PmsStripeRefundFinancePoster` above): it posts each effect through
    /// the Finance journal on this same connection (TS `post`,
    /// `application/pms.ts:1400-1431`) before commit, so any failure —
    /// closed period, unresolvable account, journal/persist error — rolls
    /// back the PMS writes; empty effects are the TS no-op loops
    /// (`application/pms.ts:1432-1434,1465-1466`).
    pub async fn stripe_refund_approve(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        payment_id: String,
    ) -> Result<PmsHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: "pms.approve".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsStripeRefundSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let payment_id = payment_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission("pms.approve")?;
                        let actor = pms_actor(current)?;
                        let person_ids: Vec<String> = current
                            .command_iam_metadata()
                            .person_user_ids
                            .iter()
                            .map(|id| id.as_str().to_owned())
                            .collect();
                        let now = clock.now().get();
                        let guard = PgPmsStripeRefundPurchaseGuard::default();
                        let finance_actor = FinanceActor {
                            user_id: current.user_id().clone(),
                            holding_id: current.holding_id().clone(),
                            company_id: company.clone(),
                            assignment_id: current.selection().assignment().id.clone(),
                        };
                        let mut poster = PmsStripeRefundFinancePoster {
                            finance_actor,
                            clock: clock.clone(),
                        };
                        let facts = StripeRefundApproveFacts {
                            company_id: company.as_str().to_owned(),
                            payment_id,
                        };
                        let mut repository = PgPmsStripeRefundRepository::new(connection);
                        let outcome = approve_stripe_refund(
                            &mut repository,
                            &guard,
                            &actor,
                            &person_ids,
                            &facts,
                            now,
                        )
                        .await?;
                        // The service resolves the property internally but
                        // returns only `{id,state}`; the poster needs the
                        // full property (TS snapshot property). Approval
                        // succeeded, so the locked reads must still resolve
                        // inside this same unit.
                        let property_id = repository
                            .approval_property(&facts.payment_id, company.as_str())
                            .await?
                            .ok_or_else(|| {
                                BusinessError::new(
                                    FailureKind::NotFound,
                                    "PMS_PAYMENT_NOT_FOUND",
                                    "Payment not found",
                                )
                            })?;
                        let property =
                            repository.property(&property_id).await?.ok_or_else(|| {
                                BusinessError::new(
                                    FailureKind::NotFound,
                                    "PMS_NOT_FOUND",
                                    "Hotel not found in this workspace.",
                                )
                            })?;
                        drop(repository);
                        poster
                            .post_effects(
                                connection,
                                &actor,
                                &property,
                                &outcome.effects,
                                &outcome.allocation_facts,
                            )
                            .await?;
                        Ok(PmsHttpResponse {
                            data: serde_json::to_value(&outcome.result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Request one counter-Stripe refund (TS `requestPmsStripeRefund`,
    /// `application/pms-stripe.ts:425`) over PMS-owned rows. Mirrors the
    /// approval unit shape: the purchased serializable unit is held across
    /// the reserve + mark (retained `pms_w061` via
    /// `PgPmsCounterPaymentRepository`), so any failure rolls back the
    /// guest-account reserve. Permission is `pms.cashier` at the authorizer
    /// and re-checked on the actor in the owner facade; the purchase guard
    /// preserves the retained disabled contract (above).
    pub async fn stripe_refund_request(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        payment_id: String,
        amount_minor: i64,
        reason: String,
    ) -> Result<PmsHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: "pms.cashier".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsStripeRefundSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let payment_id = payment_id.clone();
                    let reason = reason.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission("pms.cashier")?;
                        let actor = pms_actor(current)?;
                        let now = clock.now().get();
                        let guard = PmsCounterPurchaseGuardImpl;
                        let mut repository = PgPmsCounterPaymentRepository::new(connection);
                        let result = request_stripe_refund(
                            &mut repository,
                            &guard,
                            &actor,
                            &payment_id,
                            amount_minor,
                            &reason,
                            now,
                        )
                        .await?;
                        Ok(PmsHttpResponse {
                            data: serde_json::to_value(&result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Recover one independently approved counter-Stripe refund (TS
    /// `recoverPmsStripeRefund`, `application/pms-stripe.ts:511`) over
    /// PMS-owned rows. Permission is `pms.approve` at the authorizer and
    /// re-checked (with the no-department and reason gates) in the owner
    /// facade; the IAM linked-person snapshot feeds the independence gate.
    /// The verified provider refund read (`PmsCounterStripeProviderImpl`)
    /// runs inside this purchased unit, exactly as the booking-refund
    /// settle reads its provider inside `execute_with_sources`; a provider
    /// failure rolls back before any mark. Marks reuse retained
    /// `pms_w072`/`pms_w073` via `PgPmsCounterPaymentRepository`.
    pub async fn stripe_refund_recover(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        payment_id: String,
        reason: String,
        payer_email: Option<String>,
    ) -> Result<PmsHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: "pms.approve".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsStripeRefundSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let payment_id = payment_id.clone();
                    let reason = reason.clone();
                    let payer_email = payer_email.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission("pms.approve")?;
                        let actor = pms_actor(current)?;
                        let person_ids: Vec<String> = current
                            .command_iam_metadata()
                            .person_user_ids
                            .iter()
                            .map(|id| id.as_str().to_owned())
                            .collect();
                        let now = clock.now().get();
                        let guard = PmsCounterPurchaseGuardImpl;
                        let provider = PmsCounterStripeProviderImpl::new();
                        let mut repository = PgPmsCounterPaymentRepository::new(connection);
                        let result = recover_stripe_refund(
                            &mut repository,
                            &provider,
                            &guard,
                            &actor,
                            &person_ids,
                            &payment_id,
                            &reason,
                            payer_email.as_deref(),
                            now,
                        )
                        .await?;
                        Ok(PmsHttpResponse {
                            data: serde_json::to_value(&result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one native `stay.assign`/`stay.move` command. Context selectors
    /// supplied by transport are compared with the retained Account selection;
    /// they never become authority. The commercial entitlement is the retained
    /// disabled contract until a package enforcement document exists.
    pub async fn stay_room(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        selected_context: PmsStayRoomHttpContext,
        key: CommandKey,
        command: PmsStayRoomCommand,
    ) -> Result<PmsStayRoomHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: "pms.frontdesk".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsStayRoomSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selected_context = selected_context.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission("pms.frontdesk")?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        if selected_context.company_id != workspace.company_id.as_str()
                            || selected_context.branch_slug.as_deref()
                                != workspace.branch_slug.as_deref()
                            || selected_context.department_slug.as_deref()
                                != workspace.department_slug.as_deref()
                            || selected_context.assignment_id != assignment.id.as_str()
                            || selected_context.revision != selected.revision()
                            || selected_context.assignment_version != assignment.version
                        {
                            return Err(Error::from(BusinessError::new(
                                FailureKind::Conflict,
                                "WORK_CONTEXT_CHANGED",
                                "Your selected work context changed. Review the current workspace and role.",
                            )));
                        }
                        let actor = PmsStayRoomActor {
                            board: pms_actor(current)?,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsStayRoomRepository::new(connection);
                        let mut entitlement = PmsStayRoomEntitlementImpl;
                        let now = clock.now().get();
                        let result = pms_stay_room(
                            &actor,
                            &key,
                            &command,
                            &mut repository,
                            &mut entitlement,
                            now,
                        )
                        .await?;
                        Ok(PmsStayRoomHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one native room/housekeeping command. Permission and People
    /// assignment scope follow the retained PMS operation table; the context
    /// selectors are compared with the retained Account selection and never
    /// become authority.
    pub async fn room_command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        selected_context: PmsRoomCommandHttpContext,
        key: CommandKey,
        command: erpx_pms_server::public::room_command::PmsRoomCommand,
    ) -> Result<PmsRoomCommandHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsRoomCommandSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selected_context = selected_context.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        if selected_context.company_id != workspace.company_id.as_str()
                            || selected_context.branch_slug.as_deref()
                                != workspace.branch_slug.as_deref()
                            || selected_context.department_slug.as_deref()
                                != workspace.department_slug.as_deref()
                            || selected_context.assignment_id != assignment.id.as_str()
                            || selected_context.revision != selected.revision()
                            || selected_context.assignment_version != assignment.version
                        {
                            return Err(Error::from(BusinessError::new(
                                FailureKind::Conflict,
                                "WORK_CONTEXT_CHANGED",
                                "Your selected work context changed. Review the current workspace and role.",
                            )));
                        }
                        let board = pms_actor(current)?;
                        let now = clock.now().get();
                        // Retained `readAssignments2`: the selected owner must be
                        // a current assignment for this company/branch. The read
                        // runs before the PMS repository borrows the connection
                        // and stays inside the same serializable snapshot.
                        let assignee_allowed = match &command.input {
                            PmsRoomCommandInput::TaskAssign { assignee_id, .. } => {
                                let branch = board.branch_id.as_deref().unwrap_or("");
                                sqlx::query_scalar::<_, i32>(
                                    "SELECT 1 FROM assignments \
                                     WHERE user_id=$1 AND company_id=$2 AND revoked_at IS NULL \
                                     AND valid_from<=$3 AND valid_until>$3 \
                                     AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=$4))",
                                )
                                .bind(assignee_id)
                                .bind(&board.company_id)
                                .bind(now)
                                .bind(branch)
                                .fetch_optional(&mut *connection)
                                .await?
                                .is_some()
                            }
                            _ => true,
                        };
                        let actor = PmsRoomCommandActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsRoomCommandRepository::new(connection);
                        let mut scope = PmsRoomAssigneeScope(assignee_allowed);
                        let result = pms_room_command(
                            &actor,
                            &key,
                            &command,
                            &mut repository,
                            &mut scope,
                            now,
                        )
                        .await?;
                        Ok(PmsRoomCommandHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one native day-close command (`night.start`/`night.resume`).
    /// Permission and assignment scope follow the retained PMS operation
    /// table; the context selectors are compared with the retained Account
    /// selection and never become authority. Guard facts are precomputed on
    /// this connection before the repository borrows it (see
    /// `pms_night_audit_guard`); a failed precompute fails closed.
    pub async fn night_audit(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        selected_context: PmsNightAuditHttpContext,
        key: CommandKey,
        command: PmsNightAuditCommand,
    ) -> Result<PmsNightAuditHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsNightAuditSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selected_context = selected_context.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        if selected_context.company_id != workspace.company_id.as_str()
                            || selected_context.branch_slug.as_deref()
                                != workspace.branch_slug.as_deref()
                            || selected_context.department_slug.as_deref()
                                != workspace.department_slug.as_deref()
                            || selected_context.assignment_id != assignment.id.as_str()
                            || selected_context.revision != selected.revision()
                            || selected_context.assignment_version != assignment.version
                        {
                            return Err(Error::from(BusinessError::new(
                                FailureKind::Conflict,
                                "WORK_CONTEXT_CHANGED",
                                "Your selected work context changed. Review the current workspace and role.",
                            )));
                        }
                        let board = pms_actor(current)?;
                        let now = clock.now().get();
                        // Guard facts are read on this connection before the
                        // repository borrows it and stay inside the same
                        // serializable snapshot; a failed precompute leaves
                        // an empty guard that fails closed at the port.
                        let mut guard =
                            precompute_night_guard(connection, &board, &command).await;
                        let actor = PmsNightAuditActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsNightAuditRepository::new(connection);
                        let result = pms_night_audit(
                            &actor,
                            &key,
                            &command,
                            &mut repository,
                            &mut guard,
                            now,
                        )
                        .await?;
                        Ok(PmsNightAuditHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Native PMS range report (occupancy/ADR/RevPAR/flow/balances) over the
    /// caller's owner connection. Read-only; no unit, lock or write.
    pub async fn report_range<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: PmsReportRange,
    ) -> Result<PmsReportHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                WorkAuthorizationRequest {
                    permission: "pms.reports".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selection = selection.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        current.require_permission("pms.reports")?;
                        let actor = pms_actor(current)?;
                        let mut repository = PgPmsReportRead::new(connection);
                        let now = clock.now().get();
                        let data =
                            pms_range_report(&actor, &selection, &mut repository, now).await?;
                        Ok(PmsReportHttpResponse {
                            data: serde_json::to_value(data)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Native PMS charge-entry history read for one property/business date.
    pub async fn report_entries<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        selection: PmsReportEntries,
    ) -> Result<PmsReportHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                WorkAuthorizationRequest {
                    permission: "pms.reports".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selection = selection.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        current.require_permission("pms.reports")?;
                        let actor = pms_actor(current)?;
                        let mut repository = PgPmsReportRead::new(connection);
                        let now = clock.now().get();
                        let data =
                            pms_report_entries(&actor, &selection, &mut repository, now).await?;
                        Ok(PmsReportHttpResponse {
                            data: serde_json::to_value(data)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one native staff reservation command (create/change/cancel).
    /// Public booking, payment providers, email delivery and Finance posting
    /// remain outside this owner slice.
    pub async fn reservation_command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        selected_context: PmsReservationHttpContext,
        key: CommandKey,
        command: PmsReservationCommand,
    ) -> Result<PmsReservationHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsReservationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selected_context = selected_context.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        if selected_context.company_id != workspace.company_id.as_str()
                            || selected_context.branch_slug.as_deref()
                                != workspace.branch_slug.as_deref()
                            || selected_context.department_slug.as_deref()
                                != workspace.department_slug.as_deref()
                            || selected_context.assignment_id != assignment.id.as_str()
                            || selected_context.revision != selected.revision()
                            || selected_context.assignment_version != assignment.version
                        {
                            return Err(Error::from(BusinessError::new(
                                FailureKind::Conflict,
                                "WORK_CONTEXT_CHANGED",
                                "Your selected work context changed. Review the current workspace and role.",
                            )));
                        }
                        let actor = PmsReservationActor {
                            board: pms_actor(current)?,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsReservationRepository::new(connection);
                        let now = clock.now().get();
                        let result =
                            pms_reservation(&actor, &key, &command, &mut repository, now).await?;
                        Ok(PmsReservationHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace reservation command (`reservation.create` /
    /// `reservation.change` / `reservation.cancel`) over PMS-owned rows. The
    /// bare path carries no loopback work-context selectors, so the
    /// authorizer-resolved current selection is authoritative and the actor
    /// is built from it directly; `reservation_command` remains the loopback
    /// variant that cross-checks supplied selectors.
    pub async fn workspace_reservation_command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsReservationCommand,
    ) -> Result<PmsReservationHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        let operation = command.operation().as_str();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsReservationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(connection, &company, operation, now).await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsReservationActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsReservationRepository::new(connection);
                        let result =
                            pms_reservation(&actor, &key, &command, &mut repository, now).await?;
                        Ok(PmsReservationHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace guest-account/charge command over PMS-owned
    /// rows (loopback sibling: `guest_account`).
    pub async fn workspace_guest_account(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsGuestAccountCommand,
    ) -> Result<PmsGuestAccountHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        let operation = command.operation().as_str();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsGuestAccountSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(connection, &company, operation, now).await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsGuestAccountActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsGuestAccountRepository::new(connection);
                        let result =
                            pms_guest_account(&actor, &key, &command, &mut repository, now).await?;
                        Ok(PmsGuestAccountHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace stay-room command (loopback sibling:
    /// `stay_room`). The entitlement stub stays inert; the purchase gate
    /// above is the bare-path authority (decision D4).
    pub async fn workspace_stay_room(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsStayRoomCommand,
    ) -> Result<PmsStayRoomHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let operation = command.operation().as_str();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: "pms.frontdesk".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsStayRoomSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission("pms.frontdesk")?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(connection, &company, operation, now).await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsStayRoomActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsStayRoomRepository::new(connection);
                        let mut entitlement = PmsStayRoomEntitlementImpl;
                        let result = pms_stay_room(
                            &actor,
                            &key,
                            &command,
                            &mut repository,
                            &mut entitlement,
                            now,
                        )
                        .await?;
                        Ok(PmsStayRoomHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace room/housekeeping command (loopback sibling:
    /// `room_command`). The TaskAssign assignee precompute is preserved
    /// verbatim from the sibling, before the gates and repository borrow.
    pub async fn workspace_room_command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: erpx_pms_server::public::room_command::PmsRoomCommand,
    ) -> Result<PmsRoomCommandHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        let operation = command.operation().as_str();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsRoomCommandSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let board = pms_actor(current)?;
                        let now = clock.now().get();
                        // Retained `readAssignments2`: the selected owner must be
                        // a current assignment for this company/branch. The read
                        // runs before the PMS repository borrows the connection
                        // and stays inside the same serializable snapshot.
                        let assignee_allowed = match &command.input {
                            PmsRoomCommandInput::TaskAssign { assignee_id, .. } => {
                                let branch = board.branch_id.as_deref().unwrap_or("");
                                sqlx::query_scalar::<_, i32>(
                                    "SELECT 1 FROM assignments \
                                     WHERE user_id=$1 AND company_id=$2 AND revoked_at IS NULL \
                                     AND valid_from<=$3 AND valid_until>$3 \
                                     AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=$4))",
                                )
                                .bind(assignee_id)
                                .bind(&board.company_id)
                                .bind(now)
                                .bind(branch)
                                .fetch_optional(&mut *connection)
                                .await?
                                .is_some()
                            }
                            _ => true,
                        };
                        pms_workspace_branch_gate(&board, current.beta())?;
                        pms_workspace_purchase_gate(connection, &company, operation, now).await?;
                        let actor = PmsRoomCommandActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsRoomCommandRepository::new(connection);
                        let mut scope = PmsRoomAssigneeScope(assignee_allowed);
                        let result = pms_room_command(
                            &actor,
                            &key,
                            &command,
                            &mut repository,
                            &mut scope,
                            now,
                        )
                        .await?;
                        Ok(PmsRoomCommandHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace day-close command (loopback sibling:
    /// `night_audit`). Guard precompute preserved verbatim from the sibling;
    /// `night.step` decodes worker=false and the owner rejects it.
    pub async fn workspace_night_audit(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsNightAuditCommand,
    ) -> Result<PmsNightAuditHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        let operation = command.operation().as_str();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsNightAuditSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let board = pms_actor(current)?;
                        let now = clock.now().get();
                        // Guard facts are read on this connection before the
                        // repository borrows it and stay inside the same
                        // serializable snapshot; a failed precompute leaves
                        // an empty guard that fails closed at the port.
                        let mut guard = precompute_night_guard(connection, &board, &command).await;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        pms_workspace_purchase_gate(connection, &company, operation, now).await?;
                        let actor = PmsNightAuditActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsNightAuditRepository::new(connection);
                        let result = pms_night_audit(
                            &actor,
                            &key,
                            &command,
                            &mut repository,
                            &mut guard,
                            now,
                        )
                        .await?;
                        Ok(PmsNightAuditHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Bare-path `charge.reverse` rejection. Execution stays with the
    /// correction-review flow; after permission, branch and purchase gates
    /// this service always refuses with the TS correction-required conflict.
    /// The TS POS-entry pre-check (`PMS_POS_REVERSAL_REQUIRED`) is not
    /// reproduced (decision D2); the command body is therefore not read.
    pub async fn workspace_charge_reverse(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<PmsHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: "pms.approve".into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsGuestAccountSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission("pms.approve")?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(
                            connection,
                            &company,
                            "charge.reverse",
                            now,
                        )
                        .await?;
                        Err(Error::from(BusinessError::new(
                            FailureKind::Conflict,
                            "PMS_CORRECTION_REQUEST_REQUIRED",
                            "Request a charge correction and have another authorized person review it.",
                        )))
                    })
                },
            )
            .await
    }
    /// Apply one native guest-account/charge command over PMS-owned rows.
    /// Journal posting, cash/card settlement, refunds and invoice issuance stay
    /// with their owner/provider ports and fail closed inside the domain.
    pub async fn guest_account(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        selected_context: PmsGuestAccountHttpContext,
        key: CommandKey,
        command: PmsGuestAccountCommand,
    ) -> Result<PmsGuestAccountHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsGuestAccountSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selected_context = selected_context.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        if selected_context.company_id != workspace.company_id.as_str()
                            || selected_context.branch_slug.as_deref()
                                != workspace.branch_slug.as_deref()
                            || selected_context.department_slug.as_deref()
                                != workspace.department_slug.as_deref()
                            || selected_context.assignment_id != assignment.id.as_str()
                            || selected_context.revision != selected.revision()
                            || selected_context.assignment_version != assignment.version
                        {
                            return Err(Error::from(BusinessError::new(
                                FailureKind::Conflict,
                                "WORK_CONTEXT_CHANGED",
                                "Your selected work context changed. Review the current workspace and role.",
                            )));
                        }
                        let actor = PmsGuestAccountActor {
                            board: pms_actor(current)?,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsGuestAccountRepository::new(connection);
                        let now = clock.now().get();
                        let result =
                            pms_guest_account(&actor, &key, &command, &mut repository, now).await?;
                        Ok(PmsGuestAccountHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one native staff-receipt command (`payment.receive` /
    /// `payment.deposit`) over PMS-owned rows (loopback subpath service).
    /// Journal posting and receipt-document issuance run through
    /// `post_cashier_receipt_effects` on this connection after the
    /// repository is dropped, before commit — a poster failure rolls back
    /// the PMS writes (booking-refund precedent). The production non-cash
    /// guard fires at closure entry, before the permission require (closest
    /// reachable point to the retained order; the authorizer's own
    /// permission check may still run first — lead C4).
    pub async fn cashier(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        selected_context: PmsCashierHttpContext,
        key: CommandKey,
        command: PmsCashierCommand,
    ) -> Result<PmsCashierHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsCashierSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let selected_context = selected_context.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        pms_cashier_production_guard(command.input.method.as_str())?;
                        current.require_permission(permission)?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        if selected_context.company_id != workspace.company_id.as_str()
                            || selected_context.branch_slug.as_deref()
                                != workspace.branch_slug.as_deref()
                            || selected_context.department_slug.as_deref()
                                != workspace.department_slug.as_deref()
                            || selected_context.assignment_id != assignment.id.as_str()
                            || selected_context.revision != selected.revision()
                            || selected_context.assignment_version != assignment.version
                        {
                            return Err(Error::from(BusinessError::new(
                                FailureKind::Conflict,
                                "WORK_CONTEXT_CHANGED",
                                "Your selected work context changed. Review the current workspace and role.",
                            )));
                        }
                        let actor = PmsCashierActor {
                            board: pms_actor(current)?,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsCashierRepository::new(connection);
                        let now = clock.now().get();
                        let outcome =
                            pms_cashier(&actor, &key, &command, &mut repository, now).await?;
                        drop(repository);
                        if let Some(property) = &outcome.property {
                            let finance_actor = FinanceActor {
                                user_id: current.user_id().clone(),
                                holding_id: current.holding_id().clone(),
                                company_id: company.clone(),
                                assignment_id: current.selection().assignment().id.clone(),
                            };
                            post_cashier_receipt_effects(
                                connection,
                                &finance_actor,
                                clock.as_ref(),
                                &actor.board,
                                property,
                                &outcome.effects,
                            )
                            .await?;
                        }
                        Ok(PmsCashierHttpResponse {
                            data: serde_json::to_value(outcome.result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Bare-workspace variant of `cashier` (r65f04 shape): no
    /// `selected_context` cross-check; branch-area and purchase gates run
    /// inside the closure (permission → branch → purchases, retained order
    /// minus TS purchase locks, r65f04 decision D3). The production guard
    /// already fired in dispatch before permission.
    pub async fn workspace_cashier(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsCashierCommand,
    ) -> Result<PmsCashierHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsCashierSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(
                            connection,
                            &company,
                            command.operation().as_str(),
                            now,
                        )
                        .await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsCashierActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsCashierRepository::new(connection);
                        let outcome =
                            pms_cashier(&actor, &key, &command, &mut repository, now).await?;
                        drop(repository);
                        if let Some(property) = &outcome.property {
                            let finance_actor = FinanceActor {
                                user_id: current.user_id().clone(),
                                holding_id: current.holding_id().clone(),
                                company_id: company.clone(),
                                assignment_id: current.selection().assignment().id.clone(),
                            };
                            post_cashier_receipt_effects(
                                connection,
                                &finance_actor,
                                clock.as_ref(),
                                &actor.board,
                                property,
                                &outcome.effects,
                            )
                            .await?;
                        }
                        Ok(PmsCashierHttpResponse {
                            data: serde_json::to_value(outcome.result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace stay-lifecycle command over PMS-owned rows.
    pub async fn workspace_stay_lifecycle(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsStayLifecycleCommand,
    ) -> Result<PmsStayLifecycleHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsStayLifecycleSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(
                            connection,
                            &company,
                            command.operation().as_str(),
                            now,
                        )
                        .await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsStayLifecycleActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsStayLifecycleRepository::new(connection);
                        let mut entitlement = PmsStayLifecycleEntitlementImpl;
                        let result = pms_stay_lifecycle(&actor, &key, &command, &mut repository, &mut entitlement, now).await?;
                        Ok(PmsStayLifecycleHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace guest command over PMS-owned rows.
    pub async fn workspace_guest(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsGuestCommand,
    ) -> Result<PmsGuestHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsGuestSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(
                            connection,
                            &company,
                            command.operation().as_str(),
                            now,
                        )
                        .await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsGuestActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsGuestRepository::new(connection);
                        
                        let result = pms_guest(&actor, &key, &command, &mut repository, now).await?;
                        Ok(PmsGuestHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace inventory configuration command over PMS-owned rows.
    pub async fn workspace_inventory(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsInventoryCommand,
    ) -> Result<PmsInventoryHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsInventorySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(
                            connection,
                            &company,
                            command.operation().as_str(),
                            now,
                        )
                        .await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsInventoryActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsInventoryRepository::new(connection);
                        
                        let result = pms_inventory(&actor, &key, &command, &mut repository, now).await?;
                        Ok(PmsInventoryHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace stock-record command over PMS-owned rows. The stock effect rides the outbox payload; posting to the stock port stays downstream (waiver at family close).
    pub async fn workspace_records(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsRecordsCommand,
    ) -> Result<PmsRecordsHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsRecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(
                            connection,
                            &company,
                            command.operation().as_str(),
                            now,
                        )
                        .await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsRecordsActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                        };
                        let mut repository = PgPmsRecordsRepository::new(connection);
                        
                        let result = pms_records(&actor, &key, &command, &mut repository, now).await?;
                        Ok(PmsRecordsHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    /// Apply one bare-workspace property-configuration command over PMS-owned rows.
    pub async fn workspace_property(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        command: PmsPropertyCommand,
    ) -> Result<PmsPropertyHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let permission = command.operation().permission();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: Some("pms".into()),
                    destination: "pms".into(),
                    api: true,
                },
                PmsPropertySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(Error::from(scope()));
                        }
                        current.require_permission(permission)?;
                        let board = pms_actor(current)?;
                        pms_workspace_branch_gate(&board, current.beta())?;
                        let now = clock.now().get();
                        pms_workspace_purchase_gate(
                            connection,
                            &company,
                            command.operation().as_str(),
                            now,
                        )
                        .await?;
                        let selected = current.selection();
                        let assignment = selected.assignment();
                        let actor = PmsPropertyActor {
                            board,
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            revision: selected.revision(),
                            assignment_version: assignment.version,
                            person_ids: current
                                .command_iam_metadata()
                                .person_user_ids
                                .iter()
                                .map(|id| id.as_str().to_owned())
                                .collect(),
                        };
                        let mut repository = PgPmsPropertyRepository::new(connection);
                        let mut ports = PgPmsPropertyPorts::new();
                        let result = pms_property(&actor, &key, &command, &mut repository, &mut ports, now).await?;
                        Ok(PmsPropertyHttpResponse {
                            data: serde_json::to_value(result)
                                .map_err(|_| Error::from(unavailable()))?,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct PmsBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<PmsService<C>>,
}

impl<C: Clock + Send + Sync + 'static> PmsBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<PmsService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> PmsStayRoomHttpBackend for PmsBackend<C> {
    fn command<'a>(
        &'a self,
        request: PmsStayRoomHttpCommandRequest<'a>,
    ) -> PmsStayRoomHttpFuture<'a, PmsStayRoomHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            selection.expected = Some(ExpectedWorkSelection {
                revision: request.context.revision,
                assignment_id: AssignmentId::new(request.context.assignment_id.clone())
                    .map_err(|_| {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your selected work context changed. Review the current workspace and role.",
                        )
                    })?,
                assignment_version: request.context.assignment_version,
            });
            self.service
                .stay_room(
                    request.host,
                    proof,
                    selection,
                    request.context,
                    request.key,
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PmsRoomCommandHttpBackend for PmsBackend<C> {
    fn command<'a>(
        &'a self,
        request: PmsRoomCommandHttpCommandRequest<'a>,
    ) -> PmsRoomCommandHttpFuture<'a, PmsRoomCommandHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            selection.expected = Some(ExpectedWorkSelection {
                revision: request.context.revision,
                assignment_id: AssignmentId::new(request.context.assignment_id.clone())
                    .map_err(|_| {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your selected work context changed. Review the current workspace and role.",
                        )
                    })?,
                assignment_version: request.context.assignment_version,
            });
            self.service
                .room_command(
                    request.host,
                    proof,
                    selection,
                    request.context,
                    request.key,
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PmsNightAuditHttpBackend for PmsBackend<C> {
    fn command<'a>(
        &'a self,
        request: PmsNightAuditHttpCommandRequest<'a>,
    ) -> PmsNightAuditHttpFuture<'a, PmsNightAuditHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            selection.expected = Some(ExpectedWorkSelection {
                revision: request.context.revision,
                assignment_id: AssignmentId::new(request.context.assignment_id.clone())
                    .map_err(|_| {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your selected work context changed. Review the current workspace and role.",
                        )
                    })?,
                assignment_version: request.context.assignment_version,
            });
            self.service
                .night_audit(
                    request.host,
                    proof,
                    selection,
                    request.context,
                    request.key,
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PmsGuestAccountHttpBackend for PmsBackend<C> {
    fn command<'a>(
        &'a self,
        request: PmsGuestAccountHttpCommandRequest<'a>,
    ) -> PmsGuestAccountHttpFuture<'a, PmsGuestAccountHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            selection.expected = Some(ExpectedWorkSelection {
                revision: request.context.revision,
                assignment_id: AssignmentId::new(request.context.assignment_id.clone())
                    .map_err(|_| {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your selected work context changed. Review the current workspace and role.",
                        )
                    })?,
                assignment_version: request.context.assignment_version,
            });
            self.service
                .guest_account(
                    request.host,
                    proof,
                    selection,
                    request.context,
                    request.key,
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PmsCashierHttpBackend for PmsBackend<C> {
    fn command<'a>(
        &'a self,
        request: PmsCashierHttpCommandRequest<'a>,
    ) -> PmsCashierHttpFuture<'a, PmsCashierHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            selection.expected = Some(ExpectedWorkSelection {
                revision: request.context.revision,
                assignment_id: AssignmentId::new(request.context.assignment_id.clone())
                    .map_err(|_| {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your selected work context changed. Review the current workspace and role.",
                        )
                    })?,
                assignment_version: request.context.assignment_version,
            });
            self.service
                .cashier(
                    request.host,
                    proof,
                    selection,
                    request.context,
                    request.key,
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PmsReservationHttpBackend for PmsBackend<C> {
    fn command<'a>(
        &'a self,
        request: PmsReservationHttpCommandRequest<'a>,
    ) -> PmsReservationHttpFuture<'a, PmsReservationHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            selection.expected = Some(ExpectedWorkSelection {
                revision: request.context.revision,
                assignment_id: AssignmentId::new(request.context.assignment_id.clone())
                    .map_err(|_| {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your selected work context changed. Review the current workspace and role.",
                        )
                    })?,
                assignment_version: request.context.assignment_version,
            });
            self.service
                .reservation_command(
                    request.host,
                    proof,
                    selection,
                    request.context,
                    request.key,
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PmsReportHttpBackend for PmsBackend<C> {
    fn range<'a>(
        &'a self,
        request: PmsReportRangeRequest<'a>,
    ) -> PmsReportHttpFuture<'a, PmsReportHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .report_range(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.selection,
                )
                .await
                .map_err(business)
        })
    }

    fn entries<'a>(
        &'a self,
        request: PmsReportEntriesRequest<'a>,
    ) -> PmsReportHttpFuture<'a, PmsReportHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .report_entries(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.selection,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PmsHttpBackend for PmsBackend<C> {
    fn read<'a>(&'a self, request: PmsHttpReadRequest<'a>) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let board_selection = request.selection.clone();
            self.service
                .read(request.host, proof, move || Ok(selection), board_selection)
                .await
                .map_err(business)
        })
    }

    fn front_desk<'a>(
        &'a self,
        request: PmsHttpFrontDeskRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let desk_selection = request.selection.clone();
            self.service
                .front_desk(request.host, proof, move || Ok(selection), desk_selection)
                .await
                .map_err(business)
        })
    }

    fn workspace<'a>(
        &'a self,
        request: PmsHttpWorkspaceRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let workspace_selection = request.selection.clone();
            self.service
                .workspace(
                    request.host,
                    proof,
                    move || Ok(selection),
                    workspace_selection,
                )
                .await
                .map_err(business)
        })
    }

    fn workspace_command<'a>(
        &'a self,
        request: PmsHttpWorkspaceCommandRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            // TS order step 2 (application/pms.ts pmsCommand): the internal
            // POS charge rejection fires before permission, purchases and
            // branch gates. The bare path never executes ChargeImport.
            if request.operation == "charge.import_pos" {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PMS_INTERNAL_COMMAND",
                    "Restaurant charges must come from a POS transaction",
                ));
            }
            // No claimed native op binds attachments (TS binds them only for
            // task.complete inside the same transaction, which no split
            // native call reproduces — decision D6). Fail closed for every
            // operation carrying attachmentSetIds instead of dropping them.
            if pms_workspace_has_attachments(&request.command) {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PMS_WORKSPACE_COMMAND_UNAVAILABLE",
                    "The native Hotel workspace command is unavailable.",
                ));
            }
            let key = CommandKey::new(request.idempotency_key)?;
            let reply = match request.operation {
                "reservation.create" | "reservation.change" | "reservation.cancel"
                | "reservation.no_show" => {
                    let command =
                        workspace_reservation_command(&request.command, request.operation)?;
                    let reply = self
                        .service
                        .workspace_reservation_command(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "guest_account.create"
                | "guest_account.update"
                | "charge.add"
                | "guest_account.adjustment"
                | "guest_account.transfer" => {
                    let command = decode_guest_account_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    debug_assert!(command.operation() != PmsGuestAccountOperation::ChargeImport);
                    let reply = self
                        .service
                        .workspace_guest_account(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "stay.assign" | "stay.move" => {
                    let command = decode_stay_room_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_stay_room(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "room_type.save" | "room.save" | "room.dnd" | "room.observe" | "task.create"
                | "task.assign" | "task.start" | "task.complete" | "task.inspect"
                | "maintenance.open" | "maintenance.close" | "block.create" | "block.release" => {
                    let command = decode_room_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_room_command(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "night.start" | "night.resume" | "night.step" => {
                    // night.step decodes worker:false; the owner rejects it
                    // with PMS_WORKER_ONLY on the bare path exactly as on the
                    // loopback subpath.
                    let command = decode_night_audit_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_night_audit(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "charge.reverse" => {
                    let reply = self
                        .service
                        .workspace_charge_reverse(request.host, proof, selection)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "payment.receive" | "payment.deposit" => {
                    // TS step 3 (application/pms.ts:1599): production
                    // non-cash receipts need verified bank evidence
                    // before permission. Missing method falls through
                    // to the decoder. Attachment-bearing commands
                    // already failed closed in the dispatch prologue
                    // above (bind HUNK D), before this match.
                    let method = request
                        .command
                        .get("input")
                        .and_then(|input| input.get("method"))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    pms_cashier_production_guard(method)?;
                    let command = decode_cashier_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_cashier(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "credit.request" | "credit.approve" | "credit.reject" | "shift.open" | "shift.close" | "shift.review" | "cash.move" => {
                    let command = decode_cashier_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_cashier(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "stay.cancel" | "stay.no_show" | "stay.guest" | "stay.route_guest_account" | "stay.check_in" | "stay.check_out" | "stay.preview_checkout" => {
                    let command = decode_stay_lifecycle_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_stay_lifecycle(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "guest.save" | "guest.service_request" => {
                    let command = decode_guest_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_guest(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "rate.save" | "rate.calendar" | "item.save" => {
                    let command = decode_inventory_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_inventory(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "minibar.charge" | "supply.consume" | "linen.receive" | "linen.issue" | "linen.return" | "linen.wash" | "linen.clean" | "linen.loss" | "lost.save" | "lost.release" => {
                    let command = decode_records_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_records(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "property.create" | "property.save" | "property.enable" | "accounting.save" | "accounting.bootstrap" | "accounting.approve" | "booking.save" | "booking.retry_email" | "booking_fees.prepare" | "booking_fees.approve" | "online_accounting.prepare" | "online_accounting.approve" => {
                    let command = decode_property_command(workspace_flat_command(
                        &request.command,
                        request.operation,
                    ))?;
                    let reply = self
                        .service
                        .workspace_property(request.host, proof, selection, key, command)
                        .await
                        .map_err(business)?;
                    PmsHttpResponse {
                        data: reply.data,
                        context: reply.context,
                    }
                }
                "stay.replace" | "booking.cancellation_fee" | "payment.stripe"
                | "payment.stripe_deposit" | "payment.stripe_refund"
                | "payment.stripe_deposit_refund" | "payment.refund_reserve"
                | "payment.refund_liability" | "payment.refund_settle" | "payment.unallocated" => {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "PMS_PROVIDER_AUTHORITY",
                        "Provider authority is required for this command.",
                    ));
                }
                _ => {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PMS_WORKSPACE_COMMAND_UNAVAILABLE",
                        "The native Hotel workspace command is unavailable.",
                    ));
                }
            };
            Ok(PmsHttpResponse {
                data: reply.data,
                context: reply.context,
            })
        })
    }

    fn refund_context<'a>(
        &'a self,
        request: PmsHttpRefundContextRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let context_selection = request.selection.clone();
            self.service
                .refund_context(
                    request.host,
                    proof,
                    move || Ok(selection),
                    context_selection,
                )
                .await
                .map_err(business)
        })
    }

    fn refund<'a>(
        &'a self,
        request: PmsHttpRefundRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            self.service
                .refund(
                    request.host,
                    proof,
                    selection,
                    request.action.to_owned(),
                    request.command,
                )
                .await
                .map_err(business)
        })
    }

    fn stripe_refund<'a>(
        &'a self,
        request: PmsHttpStripeRefundRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, mut selection) = self.context(request.headers)?;
            selection.mutation = true;
            // Action dispatch mirrors the retained TS route exactly
            // (request/approve/recover); the transport parser already
            // bounded each action's fields. Only a truly unsupported action
            // keeps the fail-closed `PMS_STRIPE_REFUND_UNAVAILABLE`.
            match request.action {
                "request" => {
                    let amount_minor = request.amount_minor.ok_or_else(|| {
                        BusinessError::invalid(
                            "PMS_STRIPE_REFUND_INVALID",
                            "Use one bounded Stripe refund request.",
                        )
                    })?;
                    self.service
                        .stripe_refund_request(
                            request.host,
                            proof,
                            selection,
                            request.payment_id,
                            amount_minor,
                            request.reason,
                        )
                        .await
                        .map_err(business)
                }
                "approve" => self
                    .service
                    .stripe_refund_approve(request.host, proof, selection, request.payment_id)
                    .await
                    .map_err(business),
                "recover" => self
                    .service
                    .stripe_refund_recover(
                        request.host,
                        proof,
                        selection,
                        request.payment_id,
                        request.reason,
                        request.payer_email,
                    )
                    .await
                    .map_err(business),
                _ => Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PMS_STRIPE_REFUND_UNAVAILABLE",
                    "The native Stripe refund is unavailable.",
                )),
            }
        })
    }

    fn staff_booking_search<'a>(
        &'a self,
        request: PmsHttpStaffBookingSearchRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .staff_booking_search(
                    request.host,
                    proof,
                    selection,
                    request.property_id.clone(),
                    request.action.to_owned(),
                    request.input.clone(),
                )
                .await
                .map_err(business)
        })
    }

    fn staff_booking_change<'a>(
        &'a self,
        request: PmsHttpStaffBookingChangeRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let outcome = self
                .service
                .staff_booking_change(
                    request.host,
                    proof,
                    selection,
                    request.holding_slug.to_owned(),
                    request.action.to_owned(),
                    request.reservation_id.clone(),
                    request.reason.clone(),
                    request.override_flag,
                    request.items.clone(),
                    request.proposal_token.clone(),
                    request.idempotency_key.clone(),
                )
                .await
                .map_err(business)?;
            let data = match outcome {
                StaffBookingChangeOutcome::Quote(quoted) => serde_json::json!({
                    "proposal": quoted.proposal,
                    "token": quoted.token,
                }),
                StaffBookingChangeOutcome::Confirm(confirmed) => booking_response_data(&confirmed),
            };
            Ok(PmsHttpResponse {
                data,
                context: serde_json::json!({}),
            })
        })
    }

    fn public_quote<'a>(
        &'a self,
        request: PmsHttpPublicQuoteRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            // Anonymous public surface: pool-bound issuance (see
            // `PmsService::public_quote_pooled`); the authorizer-bound
            // variant remains for authenticated Holding callers.
            let result = self
                .service
                .public_quote_pooled(request.property_id.to_owned(), request.raw)
                .await?;
            Ok(PmsHttpResponse {
                data: serde_json::json!({
                    "quote": result.quote,
                    "token": result.token,
                }),
                context: serde_json::json!({}),
            })
        })
    }

    fn public_offers<'a>(
        &'a self,
        request: PmsHttpPublicOffersRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            // Anonymous public surface: no Account proof is minted or
            // required (see `PmsService::public_offers`); the HTTP
            // target already resolved host + slug and checked origin.
            let offers = self
                .service
                .public_offers(request.search, request.property_id)
                .await?;
            Ok(PmsHttpResponse {
                data: Value::Array(
                    offers
                        .into_iter()
                        .map(|offer| {
                            serde_json::json!({
                                "hotel": offer.hotel,
                                "offers": offer.offers,
                            })
                        })
                        .collect(),
                ),
                context: serde_json::json!({}),
            })
        })
    }

    fn public_catalog<'a>(
        &'a self,
        _request: PmsHttpPublicCatalogRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            // Anonymous public surface: no Account proof is minted or
            // required (see `PmsService::public_catalog`); the HTTP
            // target already resolved host + slug.
            let catalog = self.service.public_catalog().await?;
            Ok(PmsHttpResponse {
                data: Value::Array(catalog),
                context: serde_json::json!({}),
            })
        })
    }

    fn booking_rate_limit<'a>(
        &'a self,
        request: PmsHttpPublicRateLimitRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            self.service
                .booking_rate_limit(request.key.as_str(), request.limit)
                .await?;
            Ok(PmsHttpResponse {
                data: serde_json::json!({}),
                context: serde_json::json!({}),
            })
        })
    }
    fn public_document<'a>(
        &'a self,
        request: PmsHttpPublicDocumentRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let document = self
                .service
                .public_document(request.token, request.document_id)
                .await?;
            Ok(PmsHttpResponse {
                data: serde_json::to_value(&document).unwrap_or_default(),
                context: serde_json::json!({}),
            })
        })
    }

    fn public_manage<'a>(
        &'a self,
        request: PmsHttpPublicManageRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let managed = self.service.public_manage(request.token).await?;
            Ok(PmsHttpResponse {
                data: serde_json::to_value(&managed).unwrap_or_default(),
                context: serde_json::json!({}),
            })
        })
    }

    fn public_recover<'a>(
        &'a self,
        request: PmsHttpPublicRecoverRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let message = self
                .service
                .public_recover(request.holding_slug, request.number, request.email)
                .await?;
            Ok(PmsHttpResponse {
                data: serde_json::json!({ "message": message }),
                context: serde_json::json!({}),
            })
        })
    }

    fn booking_payment_status<'a>(
        &'a self,
        request: PmsHttpBookingPaymentStatusRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let status = self
                .service
                .booking_payment_status_pooled(request.attempt)
                .await?;
            let mut data = serde_json::to_value(&status.summary)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default();
            data.insert("state".to_owned(), Value::String(status.status));
            data.insert(
                "refundState".to_owned(),
                status
                    .refund_state
                    .map(Value::String)
                    .unwrap_or(Value::Null),
            );
            data.insert(
                "checkoutUrl".to_owned(),
                status
                    .checkout_url
                    .map(Value::String)
                    .unwrap_or(Value::Null),
            );
            data.insert(
                "attemptToken".to_owned(),
                Value::String(status.attempt_token),
            );
            data.insert("expiresAt".to_owned(), serde_json::json!(status.expires_at));
            if let Some(token) = status.management_token {
                data.insert("managementToken".to_owned(), Value::String(token));
            }
            Ok(PmsHttpResponse {
                data: Value::Object(data),
                context: serde_json::json!({}),
            })
        })
    }

    fn reconcile_booking_payment<'a>(
        &'a self,
        request: PmsHttpBookingReconcileRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let outcome = self
                .service
                .reconcile_booking_payment_pooled(request.payment_id)
                .await?;
            Ok(PmsHttpResponse {
                data: serde_json::json!({
                    "status": outcome.status,
                    "paid": outcome.paid,
                }),
                context: serde_json::json!({}),
            })
        })
    }

    fn drain_booking_payments<'a>(
        &'a self,
        _request: PmsHttpBookingDrainRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let report = self.service.drain_booking_payments_pooled().await?;
            Ok(PmsHttpResponse {
                data: serde_json::json!({
                    "reconciled": report.reconciled,
                    "reconcileFailed": report.reconcile_failed,
                    "refundsProcessed": report.refunds_processed,
                    "refundsFailed": report.refunds_failed,
                }),
                context: serde_json::json!({}),
            })
        })
    }

    fn create_reservation<'a>(
        &'a self,
        request: PmsHttpCreateReservationRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let created = self
                .service
                .create_public_reservation(
                    request.holding_slug.to_owned(),
                    request.raw,
                    request.idempotency_key,
                )
                .await?;
            let mut data = serde_json::to_value(&created.summary)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default();
            if let Some(token) = created.management_token {
                data.insert("managementToken".to_owned(), Value::String(token));
            }
            if let Some(attempt_token) = created.attempt_token {
                data.insert("attemptToken".to_owned(), Value::String(attempt_token));
                data.insert(
                    "checkoutUrl".to_owned(),
                    created
                        .checkout_url
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                );
                data.insert(
                    "expiresAt".to_owned(),
                    created.expires_at.map(Value::from).unwrap_or(Value::Null),
                );
            }
            Ok(PmsHttpResponse {
                data: Value::Object(data),
                context: serde_json::json!({}),
            })
        })
    }

    fn public_change_quote<'a>(
        &'a self,
        request: PmsHttpPublicChangeQuoteRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            // Anonymous public surface: pool-bound issuance (see
            // `PmsService::public_change_quote`); the HTTP target
            // already resolved host + slug and checked origin, and the
            // router presented the bounded management token.
            let quoted = self
                .service
                .public_change_quote(request.token.clone(), request.kind.to_owned(), request.raw)
                .await?;
            Ok(PmsHttpResponse {
                data: serde_json::json!({
                    "proposal": quoted.proposal,
                    "token": quoted.token,
                }),
                context: serde_json::json!({}),
            })
        })
    }

    fn public_change_confirm<'a>(
        &'a self,
        request: PmsHttpPublicChangeConfirmRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let confirmed = self
                .service
                .confirm_booking_change(
                    request.holding_slug.to_owned(),
                    request.token,
                    request.proposal_token,
                    request.idempotency_key,
                    request.kind.to_owned(),
                )
                .await?;
            Ok(PmsHttpResponse {
                data: booking_response_data(&confirmed),
                context: serde_json::json!({}),
            })
        })
    }

    fn public_cancel<'a>(
        &'a self,
        request: PmsHttpPublicCancelRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async move {
            let cancelled = self
                .service
                .cancel_public_reservation(request.holding_slug.to_owned(), request.token)
                .await?;
            Ok(PmsHttpResponse {
                data: booking_response_data(&cancelled),
                context: serde_json::json!({}),
            })
        })
    }
}

/// Render one public-booking response exactly as the reservation
/// creation backend renders it: the summary object plus the optional
/// management/attempt/checkout fields only when present.
fn booking_response_data(response: &PublicBookingResponse) -> Value {
    let mut data = serde_json::to_value(&response.summary)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    if let Some(token) = &response.management_token {
        data.insert("managementToken".to_owned(), Value::String(token.clone()));
    }
    if let Some(attempt_token) = &response.attempt_token {
        data.insert(
            "attemptToken".to_owned(),
            Value::String(attempt_token.clone()),
        );
        data.insert(
            "checkoutUrl".to_owned(),
            response
                .checkout_url
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        );
        data.insert(
            "expiresAt".to_owned(),
            response.expires_at.map(Value::from).unwrap_or(Value::Null),
        );
    }
    Value::Object(data)
}

/// Decode one bare-workspace `reservation.create` command (`{operation,
/// propertyId, expectedVersion, input}`) onto the staff reservation port
/// input. Field shapes mirror the retained TS engine input; presence and
/// bounds are re-validated by the domain command before execution.
fn workspace_reservation_command(
    command: &Value,
    operation_text: &str,
) -> Result<PmsReservationCommand, BusinessError> {
    fn req_str(
        object: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<String, BusinessError> {
        object
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(reservation_invalid)
    }
    fn opt_string(
        object: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<Option<String>, BusinessError> {
        match object.get(key) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.clone())),
            Some(_) => Err(reservation_invalid()),
        }
    }
    fn opt_text(
        object: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<String, BusinessError> {
        Ok(opt_string(object, key)?.unwrap_or_default())
    }
    fn req_int(object: &serde_json::Map<String, Value>, key: &str) -> Result<i64, BusinessError> {
        object
            .get(key)
            .and_then(Value::as_i64)
            .ok_or_else(reservation_invalid)
    }
    fn opt_int(
        object: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<Option<i64>, BusinessError> {
        match object.get(key) {
            None => Ok(None),
            Some(value) => value.as_i64().map(Some).ok_or_else(reservation_invalid),
        }
    }
    fn reservation_lines(
        input: &serde_json::Map<String, Value>,
    ) -> Result<Vec<PmsReservationLine>, BusinessError> {
        let room_values = input
            .get("rooms")
            .and_then(Value::as_array)
            .ok_or_else(reservation_invalid)?;
        let mut rooms = Vec::with_capacity(room_values.len());
        for value in room_values {
            let room = value.as_object().ok_or_else(reservation_invalid)?;
            let child_ages = match room.get("childAges") {
                None => Vec::new(),
                Some(Value::Array(ages)) => {
                    let mut parsed = Vec::with_capacity(ages.len());
                    for age in ages {
                        parsed.push(age.as_i64().ok_or_else(reservation_invalid)?);
                    }
                    parsed
                }
                Some(_) => return Err(reservation_invalid()),
            };
            let quantity = match room.get("quantity") {
                None => 1,
                Some(value) => value.as_i64().ok_or_else(reservation_invalid)?,
            };
            rooms.push(PmsReservationLine {
                type_id: req_str(room, "typeId")?,
                rate_id: req_str(room, "rateId")?,
                arrival: req_str(room, "arrival")?,
                departure: req_str(room, "departure")?,
                adults: req_int(room, "adults")?,
                child_ages,
                quantity,
            });
        }
        Ok(rooms)
    }
    let root = command.as_object().ok_or_else(reservation_invalid)?;
    if root.get("operation").and_then(Value::as_str) != Some(operation_text) {
        return Err(reservation_invalid());
    }
    let input = root
        .get("input")
        .and_then(Value::as_object)
        .ok_or_else(reservation_invalid)?;
    let operation =
        PmsReservationOperation::parse(operation_text).ok_or_else(reservation_invalid)?;
    let input_value = match operation {
        PmsReservationOperation::Create => {
            let guest = match input.get("guest") {
                None => None,
                Some(value) => {
                    let guest = value.as_object().ok_or_else(reservation_invalid)?;
                    Some(PmsReservationGuestInput {
                        name: req_str(guest, "name")?,
                        email: req_str(guest, "email")?,
                        phone: req_str(guest, "phone")?,
                    })
                }
            };
            PmsReservationCommandInput::Create(PmsReservationCreateInput {
                guest_id: opt_string(input, "guestId")?,
                guest,
                source: req_str(input, "source")?,
                campaign_code: opt_text(input, "campaignCode")?,
                external_ref: opt_text(input, "externalRef")?,
                group_name: opt_text(input, "groupName")?,
                notes: opt_text(input, "notes")?,
                block_id: opt_text(input, "blockId")?,
                quote: opt_string(input, "quote")?,
                payment_pending: match input.get("paymentPending") {
                    None => false,
                    Some(Value::Bool(value)) => *value,
                    Some(_) => return Err(reservation_invalid()),
                },
                currency: opt_string(input, "currency")?,
                rooms: reservation_lines(input)?,
            })
        }
        PmsReservationOperation::Change => {
            PmsReservationCommandInput::Change(PmsReservationChangeInput {
                reservation_id: req_str(input, "reservationId")
                    .or_else(|_| req_str(input, "id"))?,
                expected_reservation_version: opt_int(input, "expectedReservationVersion")?,
                reason: opt_text(input, "reason")?,
                notes: opt_string(input, "notes")?,
                group_name: opt_string(input, "groupName")?,
                campaign_code: opt_string(input, "campaignCode")?,
                rooms: reservation_lines(input)?,
            })
        }
        PmsReservationOperation::Cancel => {
            PmsReservationCommandInput::Cancel(PmsReservationCancelInput {
                reservation_id: req_str(input, "id")
                    .or_else(|_| req_str(input, "reservationId"))?,
                expected_reservation_version: opt_int(input, "expectedReservationVersion")?,
                reason: opt_text(input, "reason")?,
                // TS engine defaults fee to 0 and posts a fee charge for
                // fee != 0; the owner refuses fee > 0 (decision D1).
                fee: opt_int(input, "fee")?.unwrap_or(0),
            })
        }
        PmsReservationOperation::NoShow => {
            PmsReservationCommandInput::NoShow(PmsReservationCancelInput {
                reservation_id: req_str(input, "id")
                    .or_else(|_| req_str(input, "reservationId"))?,
                expected_reservation_version: opt_int(input, "expectedReservationVersion")?,
                reason: opt_text(input, "reason")?,
                // Same fee refusal as cancel (decision N2 inherits D1):
                // the owner never posts a no-show fee charge.
                fee: opt_int(input, "fee")?.unwrap_or(0),
            })
        }
    };
    let mut command = PmsReservationCommand {
        operation,
        property_id: req_str(root, "propertyId")?,
        expected_version: req_int(root, "expectedVersion")?,
        input: input_value,
    };
    command.normalize();
    command.validate()?;
    Ok(command)
}

/// Flatten one bare workspace command ({operation,propertyId,expectedVersion,
/// input}) into the flat body its loopback subpath decoder expects (TS
/// precedent nativePmsGuestAccountBody). Engine inputs name their target
/// `id`; flat bodies name it per family, and every flat body is
/// deny_unknown_fields without an `id` field — so a consumed `id` alias is
/// removed, never copied. Aliases (engine schema -> flat field):
/// stay.assign/move id->stayId; room_type.save id->typeId;
/// room.save/room.dnd/room.observe id->roomId;
/// task.assign/start/complete/inspect id->taskId;
/// maintenance.close/block.release id->blockId;
/// guest_account.transfer id->entryId. night.resume/step keep `id` (their
/// flat bodies name it `id`). Non-object input flattens to {} so the family
/// decoder emits its own invalid code for missing required fields.
fn workspace_flat_command(command: &Value, operation: &str) -> Value {
    let root = command.as_object();
    let input = root
        .and_then(|object| object.get("input"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut flat = input;
    let alias = match operation {
        "stay.assign" | "stay.move" => Some("stayId"),
        "room_type.save" => Some("typeId"),
        "room.save" | "room.dnd" | "room.observe" => Some("roomId"),
        "task.assign" | "task.start" | "task.complete" | "task.inspect" => Some("taskId"),
        "maintenance.close" | "block.release" => Some("blockId"),
        "guest_account.transfer" => Some("entryId"),
        _ => None,
    };
    if let Some(field) = alias {
        if !flat.contains_key(field) {
            if let Some(id) = flat.get("id").cloned() {
                flat.insert(field.to_owned(), id);
            }
        }
        flat.remove("id");
    }
    if let Some(root) = root {
        if let Some(value) = root.get("propertyId") {
            flat.insert("propertyId".to_owned(), value.clone());
        }
        if let Some(value) = root.get("expectedVersion") {
            flat.insert("expectedVersion".to_owned(), value.clone());
        }
    }
    flat.insert("operation".to_owned(), Value::String(operation.to_owned()));
    Value::Object(flat)
}

pub struct PmsPaymentStatusBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<PmsService<C>>,
}

impl<C: Clock + Send + Sync + 'static> PmsPaymentStatusBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<PmsService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> PmsPaymentStatusHttpBackend for PmsPaymentStatusBackend<C> {
    fn status<'a>(
        &'a self,
        request: PmsPaymentStatusRequest<'a>,
    ) -> PmsPaymentStatusFuture<'a, PmsPaymentStatusView, BusinessError> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .payment_status(request.host, proof, selection, request.facts.id)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> PmsPaymentStatusHttpBackend for PmsBackend<C> {
    fn status<'a>(
        &'a self,
        request: PmsPaymentStatusRequest<'a>,
    ) -> PmsPaymentStatusFuture<'a, PmsPaymentStatusView, BusinessError> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .payment_status(request.host, proof, selection, request.facts.id)
                .await
                .map_err(business)
        })
    }
}
