//! Native PMS room-board and front-desk HTTP ingress.
//!
//! Transport facts only: registered Host/Holding target, one bounded read
//! selection and business-error mapping. Normal Account session resolution,
//! selected Company/branch scope, the serializable unit, the People staff port
//! and the Commercial package entitlement remain composition responsibilities
//! behind [`PmsHttpBackend`].
use crate::domain::front_desk::PmsFrontDeskSelection;
use crate::domain::pms_workspace::{
    PmsWorkspaceChoicesKind, PmsWorkspaceListSection, PmsWorkspaceSelection, PmsWorkspaceView,
    invalid as workspace_invalid, valid_id_field,
};
use crate::domain::refund::{MAX_MONEY, MAX_REFUND_PARTS, PmsRefundContextSelection, valid_reason};
use crate::domain::room_board::{PmsBoardSection, PmsBoardSelection, cp_len, ecma_trim};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 4 * 1024;

pub type PmsHttpFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct PmsHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub selection: PmsBoardSelection,
}

pub struct PmsHttpFrontDeskRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub selection: PmsFrontDeskSelection,
}

/// One bare workspace read on the exact `/pms` path. Transport facts only:
/// the registered Holding target and the bounded workspace selection
/// (property, day-controls flag, view). Composition resolves the Account
/// session, Company scope, actor, package purchases and assembles the
/// retained workspace payload; this owner mints none of them.
pub struct PmsHttpWorkspaceRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub selection: PmsWorkspaceSelection,
}

/// One bare workspace command on the exact `/pms` path. Transport facts
/// only: the registered Holding target, the bounded `operation` name, the
/// bounded idempotency key already enforced at ingress and the JSON command
/// forwarded untouched. Composition claims operations per slice: the
/// guest-account family also served by `/pms/guest-account`, the internal
/// `charge.import_pos` rejection, and `reservation.create`.
pub struct PmsHttpWorkspaceCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub operation: &'a str,
    pub idempotency_key: String,
    pub command: serde_json::Value,
}

pub struct PmsHttpRefundContextRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub selection: PmsRefundContextSelection,
}

/// One native booking-refund command. Transport facts only: the registered
/// Holding target, the validated action name and the bounded JSON command.
/// Composition resolves the Account session, Company scope, actor, purchase
/// guard, verified provider transport, mail queue and Finance journal/document
/// effect port; this owner mints none of them. The action allow-list here is a
/// transport guard, not an authority decision.
pub struct PmsHttpRefundRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub action: &'a str,
    pub command: serde_json::Value,
}

/// One unauthenticated public-booking quote request. Transport facts only:
/// the registered Holding target, the bounded `propertyId` and the `rooms`
/// value forwarded untouched for the backend pricing owner. The router checks
/// the browser origin; no Account session or staff permission is minted here.
pub struct PmsHttpPublicQuoteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub property_id: &'a str,
    pub raw: serde_json::Value,
}

/// One unauthenticated public-booking offers request. Transport facts
/// only: the registered Holding target, the bounded `search` value
/// forwarded untouched for the backend pricing owner and the optional
/// bounded `propertyId` selector.
pub struct PmsHttpPublicOffersRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub search: serde_json::Value,
    pub property_id: Option<String>,
}

/// One unauthenticated public-booking catalog read. Transport facts
/// only: the registered Holding target; the GET ingress carries no
/// body, token or query field for the backend owner.
pub struct PmsHttpPublicCatalogRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// One unauthenticated public-booking rate-limit check. Transport facts
/// only: the registered Holding target, the caller's bounded bucket `key`
/// (existing route keying such as `public:catalog:<ip>`; hashed by the
/// backend owner, never stored raw) and the explicit `limit` the retained
/// route passed to the TS limiter.
pub struct PmsHttpPublicRateLimitRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: String,
    pub limit: i64,
}
/// One unauthenticated public-booking access recovery. Transport
/// facts only: the registered Holding target and the trimmed, bounded
/// booking `number` and guest `email` (already capped at the retained
/// 100/254-scalar limits at ingress; the backend owner re-validates
/// them, applies the history guard and queues the access mail). No
/// token is presented on this action.
pub struct PmsHttpPublicRecoverRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub number: String,
    pub email: String,
}

/// One unauthenticated public-booking payment-status poll. Transport
/// facts only: the registered Holding target and the bounded attempt
/// token (already capped at the native 200-char limit at ingress).
pub struct PmsHttpBookingPaymentStatusRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub attempt: String,
}

/// One booking-payment reconcile command (POS Stripe drain caller).
/// Transport facts only: the registered Holding target and the bounded
/// `paymentId` (already capped at the native 128-char limit at ingress).
pub struct PmsHttpBookingReconcileRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub payment_id: String,
}

/// One booking-payment drain command (Holding jobs caller). Transport
/// facts only: the registered Holding target; the command consumes no
/// field beyond the bounded empty body.
pub struct PmsHttpBookingDrainRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// One unauthenticated public reservation creation. Transport facts
/// only: the registered Holding target, the bounded `Idempotency-Key`
/// header and the JSON body forwarded untouched for the backend owner
/// (its request schema still gates every field).
pub struct PmsHttpCreateReservationRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub raw: serde_json::Value,
    pub idempotency_key: String,
}

/// One unauthenticated guest change/cancel quote. Transport facts only:
/// the registered Holding target, the presented management token
/// (already collapsed to empty by the ingress when oversized or
/// whitespace-bearing, exactly as the public route presents it), the
/// proposal kind and the JSON body forwarded untouched for the backend
/// owner (its item schema still gates every field).
pub struct PmsHttpPublicChangeQuoteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub token: String,
    pub raw: serde_json::Value,
}

/// One unauthenticated guest change/cancel confirm. Transport facts
/// only: the presented token, the bounded signed proposal token and
/// the bounded `Idempotency-Key` header.
pub struct PmsHttpPublicChangeConfirmRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub token: String,
    pub proposal_token: String,
    pub idempotency_key: String,
}

/// One unauthenticated guest whole-booking cancel (the retained
/// composite over the cancel quote/confirm producers).
pub struct PmsHttpPublicCancelRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub token: String,
}

/// One unauthenticated guest booking manage read. Transport facts
/// only: the registered Holding target and the presented management
/// token (already collapsed to empty by the ingress when oversized or
/// whitespace-bearing, exactly as the public route presents it).
pub struct PmsHttpPublicManageRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub token: String,
}

/// One guest booking document read. Transport facts only: the
/// registered Holding target, the presented management token
/// (already collapsed to empty by the ingress when oversized or
/// whitespace-bearing, exactly as the public route presents it) and
/// the bounded document id (1..128 scalars at ingress).
pub struct PmsHttpPublicDocumentRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub token: String,
    pub document_id: String,
}

/// One staff booking search (`availability` or `quote`). Transport facts
/// only: the registered Holding target, the validated action name, the
/// bounded `propertyId` and the `input` value forwarded untouched for the
/// backend pricing owner (its search/room schemas still gate every field).
/// The router mirrors the retained `[action]` route: a present mismatched
/// Origin is refused, a missing Origin is not, and any other action is a
/// 404 before the body is parsed.
pub struct PmsHttpStaffBookingSearchRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub action: &'a str,
    pub property_id: String,
    pub input: serde_json::Value,
}

/// One staff booking-change composite (`change-quote`, `cancel-quote`,
/// `change-confirm`, `cancel-confirm`). Transport facts only: the
/// validated action, reservation id, trimmed reason, override flag, the
/// untouched `items` value (quote actions) and proposal token (confirm
/// actions), plus the `Idempotency-Key` header collapsed to empty when
/// absent exactly as the retained route presents it. Authority stays
/// composition-owned; the quote/confirm effects run through the owner
/// `staff_booking_change` dispatch behind the proven staff authority.
pub struct PmsHttpStaffBookingChangeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub action: &'a str,
    pub reservation_id: String,
    pub reason: String,
    pub override_flag: bool,
    pub items: Option<serde_json::Value>,
    pub proposal_token: Option<String>,
    pub idempotency_key: String,
}

/// One staff counter-Stripe payment creation. Transport facts only: the
/// bounded payment input (property, canonical guest account, kind,
/// amount, optional payer email) and the required `Idempotency-Key`. The
/// cashier permission, purchase guard, snapshot scope and provider QR
/// call stay composition-owned.
pub struct PmsHttpCreateStripePaymentRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub property_id: String,
    pub guest_account_id: String,
    pub kind: String,
    pub amount_minor: i64,
    pub payer_email: String,
    pub idempotency_key: String,
}

/// One staff counter-Stripe refund command (`request`, `approve`,
/// `recover` or `finance`). Transport facts only: the validated action
/// and payment id (empty for `finance`, the company list) plus the
/// per-action fields the retained route forwards. Permissions, purchase
/// guard, provider calls and accounting stay composition-owned.
pub struct PmsHttpStripeRefundRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub action: &'a str,
    pub payment_id: String,
    pub amount_minor: Option<i64>,
    pub reason: String,
    pub payer_email: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PmsHttpResponse {
    /// Owner read data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}
impl PmsHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or staff label.
pub trait PmsHttpBackend: Send + Sync {
    fn read<'a>(&'a self, request: PmsHttpReadRequest<'a>) -> PmsHttpFuture<'a, PmsHttpResponse>;
    /// Front-desk reads are added without forcing an existing room-board
    /// backend to serve a queue it does not implement. Composition must opt in
    /// explicitly; the default fails closed.
    fn front_desk<'a>(
        &'a self,
        _request: PmsHttpFrontDeskRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_FRONT_DESK_UNAVAILABLE",
                "The native hotel front desk is unavailable.",
            ))
        })
    }
    /// Bare workspace reads (complete/dashboard/setup/report/choices/
    /// calendar/detail and the non-native list sections) on the exact
    /// `/pms` path. Rooms/housekeeping/front-desk list views never reach
    /// this method: the ingress refuses them and the native subpaths own
    /// them. Composition must opt in explicitly; the default fails closed.
    /// The owner port now assembles every selection view: the
    /// `pms_workspace` use case over `PgPmsWorkspaceRead`, entered through
    /// `read_pms_workspace` on the caller's authorizer-bound unit. The
    /// request carries no Account proof, Company scope or actor
    /// (composition's authorizer owns that execution and binds the
    /// cross-owner, staff-directory and entitlement ports), so serving
    /// stays composition's opt-in flip.
    fn workspace<'a>(
        &'a self,
        _request: PmsHttpWorkspaceRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_WORKSPACE_UNAVAILABLE",
                "The native Hotel workspace is unavailable.",
            ))
        })
    }
    /// Bare workspace commands on the exact `/pms` path. The default fails
    /// closed for every operation. Composition may opt in only for branches
    /// it can mirror exactly, dispatched by the owner registry in
    /// `domain::pms_workspace_command` (`classify`): the guest-account,
    /// reservation, stay-room, room-command and night-audit families are
    /// native on their exact subpaths, `charge.import_pos`, direct
    /// `charge.reverse` and non-worker `night.step` are exact rejections,
    /// and every other retained operation stays fail-closed until its
    /// owner use case exists. Attachment-bearing variants beyond the
    /// guest-account rejection and the beta-area refusal stay rejected
    /// on this path exactly as the retained handler rejects them.
    fn workspace_command<'a>(
        &'a self,
        _request: PmsHttpWorkspaceCommandRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_WORKSPACE_COMMAND_UNAVAILABLE",
                "The native Hotel workspace command is unavailable.",
            ))
        })
    }
    /// Refund request-context reads are added without forcing an existing
    /// room-board backend to serve a queue it does not implement.
    /// Composition must opt in explicitly; the default fails closed.
    fn refund_context<'a>(
        &'a self,
        _request: PmsHttpRefundContextRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_REFUND_CONTEXT_UNAVAILABLE",
                "The native refund request context is unavailable.",
            ))
        })
    }
    /// Booking-refund commands (request/approve/settle/retry/recover/finance)
    /// run the native refund orchestration. Composition posts the returned
    /// declarative Finance postings and refund documents after the owner unit
    /// commits. For `approve` and `retry`, composition passes the actor's IAM
    /// linked-person snapshot (`command_iam_metadata().person_user_ids`) to
    /// the owner so the independent-approval gate matches the retained TS
    /// `samePerson` rule. The default fails closed until a backend opts in
    /// explicitly.
    fn refund<'a>(
        &'a self,
        _request: PmsHttpRefundRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_REFUND_UNAVAILABLE",
                "The native booking refund is unavailable.",
            ))
        })
    }
    /// Public-booking quote issuance. Composition opts in explicitly by
    /// binding the owner unit and the booking-mail config; the default fails
    /// closed until a backend does so.
    fn public_quote<'a>(
        &'a self,
        _request: PmsHttpPublicQuoteRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_QUOTE_UNAVAILABLE",
                "The native public booking quote is unavailable.",
            ))
        })
    }
    /// Public-booking offers (availability). Composition opts in
    /// explicitly; the default fails closed until a backend does so.
    fn public_offers<'a>(
        &'a self,
        _request: PmsHttpPublicOffersRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_OFFERS_UNAVAILABLE",
                "The native public booking offers are unavailable.",
            ))
        })
    }
    /// Public-booking catalog read. Composition opts in explicitly;
    /// the default fails closed until a backend does so.
    fn public_catalog<'a>(
        &'a self,
        _request: PmsHttpPublicCatalogRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_CATALOG_UNAVAILABLE",
                "The native public booking catalog is unavailable.",
            ))
        })
    }
    /// Public-booking rate-limit check. Composition opts in explicitly;
    /// the default fails closed until a backend does so.
    fn booking_rate_limit<'a>(
        &'a self,
        _request: PmsHttpPublicRateLimitRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_BOOKING_RATE_LIMIT_UNAVAILABLE",
                "The native public booking rate limit is unavailable.",
            ))
        })
    }
    /// Public-booking access recovery. Composition opts in explicitly
    /// by binding the owner unit, the booking-mail config and cipher;
    /// the default fails closed until a backend does so.
    fn public_recover<'a>(
        &'a self,
        _request: PmsHttpPublicRecoverRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_RECOVER_UNAVAILABLE",
                "The native public booking recover is unavailable.",
            ))
        })
    }
    /// Public-booking payment-status poll (settlement reconcile plus
    /// status read). Composition opts in explicitly; the default fails
    /// closed until a backend does so.
    fn booking_payment_status<'a>(
        &'a self,
        _request: PmsHttpBookingPaymentStatusRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_BOOKING_PAYMENT_STATUS_UNAVAILABLE",
                "The native booking payment status is unavailable.",
            ))
        })
    }
    /// Booking-payment reconcile by payment id (POS Stripe drain
    /// caller; settlement outcome `{status, paid}`). Composition opts
    /// in explicitly; the default fails closed until a backend does so.
    fn reconcile_booking_payment<'a>(
        &'a self,
        _request: PmsHttpBookingReconcileRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_BOOKING_RECONCILE_UNAVAILABLE",
                "The native booking payment reconcile is unavailable.",
            ))
        })
    }
    /// Booking-payment drain turn (Holding jobs caller; outcome
    /// `{reconciled, reconcileFailed, refundsProcessed, refundsFailed}`).
    /// Composition opts in explicitly; the default fails closed until a
    /// backend does so.
    fn drain_booking_payments<'a>(
        &'a self,
        _request: PmsHttpBookingDrainRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_BOOKING_DRAIN_UNAVAILABLE",
                "The native booking payment drain is unavailable.",
            ))
        })
    }
    /// Public reservation creation. Composition opts in explicitly;
    /// the default fails closed until a backend does so.
    fn create_reservation<'a>(
        &'a self,
        _request: PmsHttpCreateReservationRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_RESERVATION_UNAVAILABLE",
                "The native public reservation creation is unavailable.",
            ))
        })
    }
    /// Guest change/cancel quote issuance. Composition opts in
    /// explicitly; the default fails closed until a backend does so.
    fn public_change_quote<'a>(
        &'a self,
        _request: PmsHttpPublicChangeQuoteRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_CHANGE_QUOTE_UNAVAILABLE",
                "The native public booking change quote is unavailable.",
            ))
        })
    }
    /// Guest change/cancel confirm. Composition opts in explicitly;
    /// the default fails closed until a backend does so.
    fn public_change_confirm<'a>(
        &'a self,
        _request: PmsHttpPublicChangeConfirmRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_CHANGE_CONFIRM_UNAVAILABLE",
                "The native public booking change confirm is unavailable.",
            ))
        })
    }
    /// Guest whole-booking cancel composite. Composition opts in
    /// explicitly; the default fails closed until a backend does so.
    fn public_cancel<'a>(
        &'a self,
        _request: PmsHttpPublicCancelRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_CANCEL_UNAVAILABLE",
                "The native public booking cancel is unavailable.",
            ))
        })
    }
    /// Guest booking manage read. Composition opts in explicitly;
    /// the default fails closed until a backend does so.
    fn public_manage<'a>(
        &'a self,
        _request: PmsHttpPublicManageRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_MANAGE_UNAVAILABLE",
                "The native public booking manage is unavailable.",
            ))
        })
    }
    /// Guest booking document read. Composition opts in explicitly;
    /// the default fails closed until a backend does so.
    fn public_document<'a>(
        &'a self,
        _request: PmsHttpPublicDocumentRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_PUBLIC_DOCUMENT_UNAVAILABLE",
                "The native public booking document is unavailable.",
            ))
        })
    }
    /// Staff booking availability/quote search. Composition opts in
    /// explicitly behind its authorizer-bound unit (the retained
    /// `pms.reservations` permission, workspace scope and purchase guard
    /// stay there); the default fails closed until a backend does so.
    fn staff_booking_search<'a>(
        &'a self,
        _request: PmsHttpStaffBookingSearchRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_STAFF_BOOKING_SEARCH_UNAVAILABLE",
                "The native staff booking search is unavailable.",
            ))
        })
    }
    /// Staff booking-change composite (quote, then signed confirm).
    /// Composition opts in explicitly; the default fails closed until a
    /// backend does so.
    fn staff_booking_change<'a>(
        &'a self,
        _request: PmsHttpStaffBookingChangeRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_STAFF_BOOKING_CHANGE_UNAVAILABLE",
                "The native staff booking change is unavailable.",
            ))
        })
    }
    /// Staff counter-Stripe payment creation. Composition opts in
    /// explicitly; the default fails closed until a backend does so.
    fn create_stripe_payment<'a>(
        &'a self,
        _request: PmsHttpCreateStripePaymentRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_STRIPE_PAYMENT_UNAVAILABLE",
                "The native Stripe payment creation is unavailable.",
            ))
        })
    }
    /// Staff counter-Stripe refund command (request/approve/recover/finance).
    /// Composition opts in explicitly; the default fails closed until a
    /// backend does so.
    fn stripe_refund<'a>(
        &'a self,
        _request: PmsHttpStripeRefundRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_STRIPE_REFUND_UNAVAILABLE",
                "The native Stripe refund is unavailable.",
            ))
        })
    }
}

pub type PmsPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct PmsPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub sql: &'a str,
    pub values: &'a [serde_json::Value],
    pub lock: bool,
}

pub trait PmsPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: PmsPlanExecuteRequest<'a>,
    ) -> PmsPlanExecuteFuture<'a>;
}

pub struct PmsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PmsHttpBackend>,
}

struct PmsHttpState {
    targets: BTreeMap<(String, String), PmsHttpTarget>,
    plan_executor: Option<Arc<dyn PmsPlanExecutePort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_BOARD_REQUEST_INVALID",
        "Use one bounded room board selection.",
    )
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}
fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}
fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
fn error_response(error: BusinessError) -> Response {
    (
        if error.code == "PMS_RATE_LIMIT" {
            StatusCode::TOO_MANY_REQUESTS
        } else {
            status(error.kind)
        },
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}
fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}
fn target<'a>(
    state: &'a PmsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PmsHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}
fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed());
            };
            out.push(high * 16 + low);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

fn id(value: &str, code: &'static str) -> Result<String, BusinessError> {
    // Retained `idField` measures Unicode scalars (Zod 4.6.7), matching
    // the domain `cp_len` rule. `RecordId` is byte-capped and would reject
    // non-ASCII ids the domain accepts.
    if value.is_empty() || cp_len(value) > 200 || value.chars().any(char::is_control) {
        return Err(BusinessError::invalid(
            code,
            "Use a valid bounded identifier.",
        ));
    }
    Ok(value.to_owned())
}

fn selection(request: &Request) -> Result<PmsBoardSelection, BusinessError> {
    let Some(query) = request.uri().query() else {
        return Ok(PmsBoardSelection::default());
    };
    if query.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut parsed = PmsBoardSelection::default();
    let mut seen = std::collections::BTreeSet::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        if !seen.insert(name.clone()) {
            return Err(malformed());
        }
        match name.as_str() {
            "property" => parsed.property_id = Some(id(&value, "PMS_BOARD_REQUEST_INVALID")?),
            "section" => {
                parsed.section = PmsBoardSection::parse(&value).ok_or_else(malformed)?;
            }
            "status" => parsed.status = value,
            "q" => parsed.q = value,
            "building" => parsed.building = value,
            "floor" => parsed.floor = value,
            "typeId" => {
                parsed.type_id = if value.is_empty() { None } else { Some(value) };
            }
            "page" => {
                parsed.page = value.parse::<u32>().map_err(|_| malformed())?;
            }
            "selectedId" => {
                parsed.selected_id = Some(id(&value, "PMS_BOARD_REQUEST_INVALID")?);
            }
            "from" => {
                parsed.from = if value.is_empty() { None } else { Some(value) };
            }
            "to" => {
                parsed.to = if value.is_empty() { None } else { Some(value) };
            }
            _ => return Err(malformed()),
        }
    }
    parsed.normalize();
    parsed.validate()?;
    Ok(parsed)
}

fn front_desk_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_FRONT_DESK_REQUEST_INVALID",
        "Use one bounded front-desk selection.",
    )
}

fn refund_context_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_REFUND_CONTEXT_REQUEST_INVALID",
        "Use one bounded refund request selection.",
    )
}

fn refund_context_selection(request: &Request) -> Result<PmsRefundContextSelection, BusinessError> {
    let Some(query) = request.uri().query() else {
        return Err(refund_context_malformed());
    };
    if query.chars().count() > QUERY_LIMIT {
        return Err(refund_context_malformed());
    }
    let mut parsed = PmsRefundContextSelection::default();
    let mut seen = std::collections::BTreeSet::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name).map_err(|_| refund_context_malformed())?;
        let value = percent_decode(value).map_err(|_| refund_context_malformed())?;
        if !seen.insert(name.clone()) {
            return Err(refund_context_malformed());
        }
        match name.as_str() {
            "request" => {
                parsed.request_id = id(&value, "PMS_REFUND_CONTEXT_REQUEST_INVALID")?;
            }
            _ => return Err(refund_context_malformed()),
        }
    }
    parsed.validate().map_err(|_| refund_context_malformed())?;
    Ok(parsed)
}

const BODY_LIMIT: usize = 256 * 1024;
/// Actions accepted by the native refund command ingress. This is a transport
/// allow-list; the actor's permission and Company scope are composition-owned.
pub const REFUND_ACTIONS: &[&str] = &[
    "request",
    "approve",
    "settle",
    "retry",
    "recover-receipt",
    "finance",
];

fn refund_command_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_REFUND_COMMAND_INVALID",
        "Use one bounded booking refund command.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn cmd_id(value: &serde_json::Value, key: &str) -> Result<(), BusinessError> {
    let raw = value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(refund_command_malformed)?;
    id(raw, "PMS_REFUND_COMMAND_INVALID")?;
    Ok(())
}

fn cmd_reason(value: &serde_json::Value, recovery: bool) -> Result<(), BusinessError> {
    let raw = value
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(refund_command_malformed)?;
    if !valid_reason(raw) || (recovery && cp_len(ecma_trim(raw)) < 3) {
        return Err(refund_command_malformed());
    }
    Ok(())
}

/// Recovery-note bound for `retry` / `recover-receipt`, with the retained
/// TS entry-point codes (the TS client and the domain layer emit the same
/// codes, so a direct gateway caller gets the action-specific 422 instead
/// of the generic command shape error).
fn cmd_recovery_reason(value: &serde_json::Value, action: &str) -> Result<(), BusinessError> {
    let (code, message) = if action == "retry" {
        (
            "PMS_REFUND_RETRY_INPUT",
            "Use PMS and enter a recovery reason",
        )
    } else {
        (
            "PMS_RECEIPT_RECOVERY_INPUT",
            "Use company Finance and enter a recovery reason",
        )
    };
    let malformed = || BusinessError::invalid(code, message);
    let raw = value
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(malformed)?;
    if !valid_reason(raw) || cp_len(ecma_trim(raw)) < 3 {
        return Err(malformed());
    }
    Ok(())
}

fn cmd_now(value: &serde_json::Value) -> Result<(), BusinessError> {
    if let Some(now) = value.get("now") {
        match now.as_i64() {
            Some(now) if now >= 0 => {}
            _ => return Err(refund_command_malformed()),
        }
    }
    Ok(())
}

/// Per-action transport bounds, mirroring the retained TS booking-refund
/// entry points (and the domain rules behind them) so a malformed command is
/// rejected at ingress instead of reaching the composition backend. Unknown
/// fields are forwarded untouched for the backend; authority, Company scope
/// and provider facts remain composition/domain-owned.
fn validate_refund_command(action: &str, value: &serde_json::Value) -> Result<(), BusinessError> {
    if value.as_object().is_none() {
        return Err(refund_command_malformed());
    }
    match action {
        "request" => {
            cmd_id(value, "paymentId")?;
            cmd_id(value, "propertyId")?;
            // `requestedBy` is session-derived in composition (the actor,
            // never the command), so ingress does not require it; a caller
            // still sending the retained TS entry-point shape must send one
            // bounded id, forwarded untouched for the backend to ignore.
            if value.get("requestedBy").is_some() {
                cmd_id(value, "requestedBy")?;
            }
            if value.get("requestId").is_some() {
                cmd_id(value, "requestId")?;
            }
            cmd_reason(value, false)?;
            cmd_now(value)?;
            let wanted = value
                .get("wanted")
                .and_then(serde_json::Value::as_array)
                .ok_or_else(refund_command_malformed)?;
            if wanted.is_empty() || wanted.len() > MAX_REFUND_PARTS {
                return Err(refund_command_malformed());
            }
            for part in wanted {
                if part.as_object().is_none() {
                    return Err(refund_command_malformed());
                }
                cmd_id(part, "stayId")?;
                match part.get("amount").and_then(serde_json::Value::as_i64) {
                    Some(amount) if (1..=MAX_MONEY).contains(&amount) => {}
                    _ => return Err(refund_command_malformed()),
                }
            }
        }
        "approve" => {
            cmd_id(value, "id")?;
            cmd_now(value)?;
        }
        "settle" => {
            cmd_id(value, "id")?;
            cmd_now(value)?;
        }
        "retry" => {
            cmd_id(value, "id")?;
            cmd_recovery_reason(value, action)?;
            cmd_now(value)?;
        }
        "recover-receipt" => {
            cmd_id(value, "id")?;
            cmd_recovery_reason(value, action)?;
            cmd_now(value)?;
        }
        "finance" => cmd_now(value)?,
        _ => return Err(refund_command_malformed()),
    }
    Ok(())
}

/// Bounded transport parser for the native booking-refund command ingress.
/// Enforces the body limit, JSON shape, the six-action allow-list and the
/// per-action field bounds before a [`PmsHttpRefundRequest`] is handed to the
/// composition-owned backend. The action allow-list is a transport guard, not
/// an authority decision. A command without `action` but with a bounded `id`
/// is the retained approve request shape (the TS route and both approve
/// callers send `{id}`), so it defaults to `approve` exactly as before.
pub fn parse_refund_command(bytes: &[u8]) -> Result<(String, serde_json::Value), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(refund_command_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| refund_command_malformed())?;
    let action = match value.get("action") {
        Some(raw) => raw
            .as_str()
            .filter(|action| REFUND_ACTIONS.contains(action))
            .ok_or_else(refund_command_malformed)?,
        None => {
            cmd_id(&value, "id")?;
            "approve"
        }
    };
    validate_refund_command(action, &value)?;
    Ok((action.to_owned(), value))
}

fn public_quote_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_QUOTE_REQUEST_INVALID",
        "Use one bounded public quote request.",
    )
}

/// Bounded transport parser for the public-booking quote ingress, mirroring
/// the retained `{propertyId, rooms}` shape: `propertyId` is capped at 128
/// scalars and `rooms` must be an array of 1..=10 entries (the owner pricing
/// rules still gate each entry). Authority and pricing stay backend-owned.
pub fn parse_public_quote_command(
    bytes: &[u8],
) -> Result<(String, serde_json::Value), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(public_quote_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| public_quote_malformed())?;
    let property_id = value
        .get("propertyId")
        .and_then(serde_json::Value::as_str)
        .filter(|property_id| !property_id.is_empty() && cp_len(property_id) <= 128)
        .ok_or_else(public_quote_malformed)?;
    let rooms = value
        .get("rooms")
        .cloned()
        .ok_or_else(public_quote_malformed)?;
    match rooms.as_array() {
        Some(rooms) if (1..=10).contains(&rooms.len()) => {}
        _ => return Err(public_quote_malformed()),
    }
    Ok((property_id.to_owned(), rooms))
}

fn public_offers_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_OFFERS_REQUEST_INVALID",
        "Use one bounded public offers request.",
    )
}

fn booking_rate_limit_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_BOOKING_RATE_LIMIT_REQUEST_INVALID",
        "Use one bounded public booking rate-limit request.",
    )
}

/// Bounded transport parser for the public-booking rate-limit ingress,
/// mirroring the retained `{key, limit}` call shape: `key` is capped at
/// 512 scalars and `limit` must be an integer in `1..=100000` (the route
/// sends 5/60/100/1000; the retained explicit-0 refusal is unreachable
/// from the route and stays rejected here).
pub fn parse_booking_rate_limit_command(bytes: &[u8]) -> Result<(String, i64), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(booking_rate_limit_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| booking_rate_limit_malformed())?;
    let key = value
        .get("key")
        .and_then(|raw| raw.as_str())
        .filter(|key| !key.is_empty() && cp_len(key) <= 512)
        .ok_or_else(booking_rate_limit_malformed)?
        .to_owned();
    let limit = value
        .get("limit")
        .and_then(|raw| raw.as_i64())
        .filter(|limit| (1..=100_000).contains(limit))
        .ok_or_else(booking_rate_limit_malformed)?;
    Ok((key, limit))
}
/// Bounded transport parser for the public-booking offers ingress,
/// mirroring the retained `{search, propertyId?}` shape: `search` is
/// forwarded untouched for the backend search schema and `propertyId`
/// is capped at 128 scalars when present.
pub fn parse_public_offers_command(
    bytes: &[u8],
) -> Result<(serde_json::Value, Option<String>), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(public_offers_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| public_offers_malformed())?;
    let search = value
        .get("search")
        .cloned()
        .ok_or_else(public_offers_malformed)?;
    let property_id = match value.get("propertyId") {
        None => None,
        Some(raw) => Some(
            raw.as_str()
                .filter(|property_id| !property_id.is_empty() && cp_len(property_id) <= 128)
                .ok_or_else(public_offers_malformed)?
                .to_owned(),
        ),
    };
    Ok((search, property_id))
}

fn booking_payment_status_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_BOOKING_PAYMENT_STATUS_REQUEST_INVALID",
        "Use one bounded booking payment-status poll.",
    )
}

fn public_catalog_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_CATALOG_REQUEST_INVALID",
        "Use one bounded public booking catalog request.",
    )
}

fn public_recover_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_RECOVER_REQUEST_INVALID",
        "Use one bounded public booking recover request.",
    )
}

/// Bounded transport parser for the public-booking access recovery:
/// one object with `number`/`email` strings, ECMAScript-trimmed and
/// capped at the retained scalar limits (`number` 1..100, `email`
/// 1..254) the retained zod schema enforces. Unknown fields are
/// stripped by the retained non-strict object schema and ignored
/// here. The backend owner re-validates the trimmed fields (byte
/// bounds, email shape), applies the history guard and queues the
/// access mail; every outcome keeps the anti-enumeration message.
pub fn parse_public_recover_command(bytes: &[u8]) -> Result<(String, String), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(public_recover_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| public_recover_malformed())?;
    if value.as_object().is_none() {
        return Err(public_recover_malformed());
    }
    let number = value
        .get("number")
        .and_then(serde_json::Value::as_str)
        .map(ecma_trim)
        .filter(|number| !number.is_empty() && cp_len(number) <= 100)
        .ok_or_else(public_recover_malformed)?;
    let email = value
        .get("email")
        .and_then(serde_json::Value::as_str)
        .map(ecma_trim)
        .filter(|email| !email.is_empty() && cp_len(email) <= 254)
        .ok_or_else(public_recover_malformed)?;
    Ok((number.to_owned(), email.to_owned()))
}

/// Bounded transport parser for the payment-status poll query: exactly
/// one non-empty `attempt` value, capped at the native 200-char token
/// limit with no whitespace or control characters (mirroring the
/// retained public route poll guard).
pub fn parse_booking_payment_status_attempt(query: Option<&str>) -> Result<String, BusinessError> {
    let query = query.ok_or_else(booking_payment_status_malformed)?;
    if query.chars().count() > QUERY_LIMIT {
        return Err(booking_payment_status_malformed());
    }
    let mut attempt: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name).map_err(|_| booking_payment_status_malformed())?;
        if name != "attempt" || attempt.is_some() {
            return Err(booking_payment_status_malformed());
        }
        let value = percent_decode(value).map_err(|_| booking_payment_status_malformed())?;
        attempt = Some(value);
    }
    let attempt = attempt.ok_or_else(booking_payment_status_malformed)?;
    if attempt.is_empty()
        || attempt.chars().count() > 200
        || attempt
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(booking_payment_status_malformed());
    }
    Ok(attempt)
}

fn booking_reconcile_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_BOOKING_RECONCILE_REQUEST_INVALID",
        "Use one bounded booking payment reconcile request.",
    )
}

/// Bounded transport parser for the booking-payment reconcile command:
/// one object with one bounded `paymentId` (the native 128-char cap,
/// no whitespace or control characters, mirroring the payment-status
/// poll guard) for the POS Stripe drain caller.
pub fn parse_booking_reconcile_command(bytes: &[u8]) -> Result<String, BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(booking_reconcile_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| booking_reconcile_malformed())?;
    let payment_id = value
        .get("paymentId")
        .and_then(serde_json::Value::as_str)
        .filter(|payment_id| {
            !payment_id.is_empty()
                && cp_len(payment_id) <= 128
                && !payment_id
                    .chars()
                    .any(|ch| ch.is_whitespace() || ch.is_control())
        })
        .ok_or_else(booking_reconcile_malformed)?;
    Ok(payment_id.to_owned())
}

fn booking_drain_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_BOOKING_DRAIN_REQUEST_INVALID",
        "Use one bounded booking payment drain request.",
    )
}

/// Bounded transport parser for the booking-payment drain command: one
/// empty JSON object and nothing else, mirroring the reconcile parser's
/// exact-shape rule for the Holding jobs caller.
pub fn parse_booking_drain_command(bytes: &[u8]) -> Result<(), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(booking_drain_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| booking_drain_malformed())?;
    match value.as_object() {
        Some(object) if object.is_empty() => Ok(()),
        _ => Err(booking_drain_malformed()),
    }
}

fn create_reservation_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_RESERVATION_REQUEST_INVALID",
        "Use one bounded public reservation request.",
    )
}

/// Bounded transport parser for reservation creation: the JSON body
/// must be one object (the backend request schema gates its fields)
/// and the idempotency key must be present and bounded (the backend
/// UUID rule still gates its shape).
pub fn parse_create_reservation_command(
    bytes: &[u8],
    idempotency_key: Option<&str>,
) -> Result<(serde_json::Value, String), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(create_reservation_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| create_reservation_malformed())?;
    if value.as_object().is_none() {
        return Err(create_reservation_malformed());
    }
    let key = idempotency_key
        .filter(|key| !key.is_empty() && key.chars().count() <= 200)
        .ok_or_else(create_reservation_malformed)?;
    Ok((value, key.to_owned()))
}

fn public_change_quote_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_CHANGE_QUOTE_REQUEST_INVALID",
        "Use one bounded public booking change quote request.",
    )
}

/// Bounded transport parser for guest change/cancel quotes: the JSON
/// body must be one object (the backend item schema gates its fields).
pub fn parse_public_change_quote_command(bytes: &[u8]) -> Result<serde_json::Value, BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(public_change_quote_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| public_change_quote_malformed())?;
    if value.as_object().is_none() {
        return Err(public_change_quote_malformed());
    }
    Ok(value)
}

fn public_change_confirm_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_CHANGE_CONFIRM_REQUEST_INVALID",
        "Use one bounded public booking change confirm request.",
    )
}

/// Bounded transport parser for guest change/cancel confirms: one
/// object with one bounded signed `proposalToken` (the retained route
/// zod bound) and a present bounded idempotency key (the backend UUID
/// rule still gates its shape).
pub fn parse_public_change_confirm_command(
    bytes: &[u8],
    idempotency_key: Option<&str>,
) -> Result<(String, String), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(public_change_confirm_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| public_change_confirm_malformed())?;
    let proposal_token = value
        .get("proposalToken")
        .and_then(serde_json::Value::as_str)
        .filter(|token| !token.is_empty() && token.chars().count() <= 100_000)
        .ok_or_else(public_change_confirm_malformed)?;
    let key = idempotency_key
        .filter(|key| !key.is_empty() && key.chars().count() <= 200)
        .ok_or_else(public_change_confirm_malformed)?;
    Ok((proposal_token.to_owned(), key.to_owned()))
}

fn public_cancel_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_CANCEL_REQUEST_INVALID",
        "Use one bounded public booking cancel request.",
    )
}

/// Bounded transport parser for the whole-booking cancel: the retained
/// route parses (and bounds) the JSON body but the action consumes no
/// field, so any one JSON value — or an empty body — passes untouched.
pub fn parse_public_cancel_command(bytes: &[u8]) -> Result<(), BusinessError> {
    if bytes.len() > BODY_LIMIT {
        return Err(public_cancel_malformed());
    }
    if bytes.is_empty() {
        return Ok(());
    }
    serde_json::from_slice::<serde_json::Value>(bytes).map_err(|_| public_cancel_malformed())?;
    Ok(())
}

fn public_manage_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_MANAGE_REQUEST_INVALID",
        "Use one bounded public booking manage request.",
    )
}

/// Bounded transport parser for the guest booking manage read: the
/// retained route parses (and bounds) the JSON body but the action
/// consumes no field, so any one JSON value — or an empty body —
/// passes untouched.
pub fn parse_public_manage_command(bytes: &[u8]) -> Result<(), BusinessError> {
    if bytes.len() > BODY_LIMIT {
        return Err(public_manage_malformed());
    }
    if bytes.is_empty() {
        return Ok(());
    }
    serde_json::from_slice::<serde_json::Value>(bytes).map_err(|_| public_manage_malformed())?;
    Ok(())
}

fn public_document_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_DOCUMENT_REQUEST_INVALID",
        "Use one bounded public booking document request.",
    )
}

/// Bounded transport parser for the guest booking document read:
/// one object with exactly one `id` string of 1..128 scalars and no
/// extra keys, mirroring the retained strict zod shape. The backend
/// still authorizes the presented token and scopes the read to the
/// authorized booking.
pub fn parse_public_document_command(bytes: &[u8]) -> Result<String, BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(public_document_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| public_document_malformed())?;
    let object = value.as_object().ok_or_else(public_document_malformed)?;
    if object.len() != 1 {
        return Err(public_document_malformed());
    }
    let document_id = object
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|document_id| !document_id.is_empty() && cp_len(document_id) <= 128)
        .ok_or_else(public_document_malformed)?;
    Ok(document_id.to_owned())
}

fn staff_search_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_STAFF_SEARCH_REQUEST_INVALID",
        "Use one bounded staff booking search request.",
    )
}

/// Bounded transport parser for the staff `[action]` search ingress,
/// mirroring the retained `{propertyId, input}` shape: `propertyId` is a
/// bounded identifier and `input` is forwarded untouched for the backend
/// search/room schemas. The action allow-list is enforced by the handler
/// before this parser runs, exactly as the retained route refuses any
/// other action with a 404 first.
pub fn parse_staff_booking_search_command(
    bytes: &[u8],
) -> Result<(String, serde_json::Value), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(staff_search_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| staff_search_malformed())?;
    let property_id = value
        .get("propertyId")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(staff_search_malformed)?;
    let property_id = id(property_id, "PMS_STAFF_SEARCH_REQUEST_INVALID")
        .map_err(|_| staff_search_malformed())?;
    let input = value
        .get("input")
        .cloned()
        .ok_or_else(staff_search_malformed)?;
    Ok((property_id, input))
}

/// Actions accepted by the native staff booking-change ingress. This is a
/// transport allow-list; the actor's authority and Company scope remain
/// composition-owned.
pub const STAFF_BOOKING_CHANGE_ACTIONS: &[&str] = &[
    "change-quote",
    "cancel-quote",
    "change-confirm",
    "cancel-confirm",
];

fn staff_booking_change_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_STAFF_BOOKING_CHANGE_INVALID",
        "Use one bounded staff booking change request.",
    )
}

/// Validated staff booking-change command (see
/// [`PmsHttpStaffBookingChangeRequest`]).
#[derive(Clone, Debug)]
pub struct PmsStaffBookingChangeCommand {
    pub action: String,
    pub reservation_id: String,
    pub reason: String,
    pub override_flag: bool,
    pub items: Option<serde_json::Value>,
    pub proposal_token: Option<String>,
    pub idempotency_key: String,
}

/// Bounded transport parser for the staff booking-change composite,
/// mirroring the retained strict schema: only `action`, `reservationId`,
/// `reason`, `override`, `items` and `proposalToken` may appear;
/// `reservationId` is 1..=128 scalars, `reason` is trimmed to 3..=2000
/// scalars (the trimmed value is forwarded, as the retained schema
/// transforms it), `override` defaults to false, and confirm actions
/// require a non-empty proposal token capped at 100000 bytes. A missing
/// idempotency key collapses to empty exactly as the retained route
/// presents it; the backend key rule still gates its shape.
pub fn parse_staff_booking_change_command(
    bytes: &[u8],
    idempotency_key: Option<&str>,
) -> Result<PmsStaffBookingChangeCommand, BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(staff_booking_change_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| staff_booking_change_malformed())?;
    let object = value
        .as_object()
        .ok_or_else(staff_booking_change_malformed)?;
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "action" | "reservationId" | "reason" | "override" | "items" | "proposalToken"
        )
    }) {
        return Err(staff_booking_change_malformed());
    }
    let action = value
        .get("action")
        .and_then(serde_json::Value::as_str)
        .filter(|action| STAFF_BOOKING_CHANGE_ACTIONS.contains(action))
        .ok_or_else(staff_booking_change_malformed)?;
    let reservation_id = value
        .get("reservationId")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty() && cp_len(id) <= 128)
        .ok_or_else(staff_booking_change_malformed)?;
    let reason = value
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(staff_booking_change_malformed)?;
    let reason = ecma_trim(reason);
    if !(3..=2000).contains(&cp_len(reason)) {
        return Err(staff_booking_change_malformed());
    }
    let override_flag = match value.get("override") {
        None => false,
        Some(raw) => raw.as_bool().ok_or_else(staff_booking_change_malformed)?,
    };
    let proposal_token = match value.get("proposalToken") {
        None => None,
        Some(raw) => Some(
            raw.as_str()
                .filter(|token| token.chars().count() <= 100_000)
                .ok_or_else(staff_booking_change_malformed)?
                .to_owned(),
        ),
    };
    if action.ends_with("-confirm")
        && proposal_token
            .as_deref()
            .is_none_or(|token| token.is_empty())
    {
        return Err(staff_booking_change_malformed());
    }
    let key = match idempotency_key {
        None => String::new(),
        Some(key) if key.chars().count() <= 200 => key.to_owned(),
        Some(_) => return Err(staff_booking_change_malformed()),
    };
    Ok(PmsStaffBookingChangeCommand {
        action: action.to_owned(),
        reservation_id: reservation_id.to_owned(),
        reason: reason.to_owned(),
        override_flag,
        items: value.get("items").cloned(),
        proposal_token,
        idempotency_key: key,
    })
}

fn stripe_payment_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_STRIPE_PAYMENT_REQUEST_INVALID",
        "Use one bounded Stripe payment request.",
    )
}

/// Validated counter-Stripe payment creation (see
/// [`PmsHttpCreateStripePaymentRequest`]).
#[derive(Clone, Debug)]
pub struct PmsCreateStripePaymentCommand {
    pub property_id: String,
    pub guest_account_id: String,
    pub kind: String,
    pub amount_minor: i64,
    pub payer_email: String,
    pub idempotency_key: String,
}

/// The bounded payment input for the owner create facade, field for
/// field from the validated transport command (the idempotency key
/// travels separately, exactly as the retained facade takes it).
impl From<PmsCreateStripePaymentCommand> for crate::domain::stripe_payment::CounterCreateInput {
    fn from(command: PmsCreateStripePaymentCommand) -> Self {
        Self {
            property_id: command.property_id,
            guest_account_id: command.guest_account_id,
            kind: command.kind,
            amount_minor: command.amount_minor,
            payer_email: command.payer_email,
        }
    }
}

/// Bounded transport parser for counter-Stripe payment creation,
/// mirroring the retained input schema: bounded `propertyId`, the
/// canonical `guestAccountId` (the legacy `folioId` spelling is accepted
/// as the retained canonicalization presents it, and conflicting
/// spellings are refused), `kind` in (`receipt`, `deposit`), a positive
/// `amountMinor` at the domain money ceiling, and an optional
/// `payerEmail` defaulting to empty. A missing or empty
/// `Idempotency-Key` is the retained 422 `IDEMPOTENCY_KEY_REQUIRED`; the
/// backend UUID rule still gates its shape. Unknown fields are stripped
/// by the retained schema and ignored here.
pub fn parse_create_stripe_payment_command(
    bytes: &[u8],
    idempotency_key: Option<&str>,
) -> Result<PmsCreateStripePaymentCommand, BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(stripe_payment_malformed());
    }
    let key = idempotency_key
        .filter(|key| !key.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Provide a payment request key")
        })?;
    if key.chars().count() > 200 {
        return Err(stripe_payment_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| stripe_payment_malformed())?;
    if value.as_object().is_none() {
        return Err(stripe_payment_malformed());
    }
    let property_id = value
        .get("propertyId")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(stripe_payment_malformed)?;
    let property_id = id(property_id, "PMS_STRIPE_PAYMENT_REQUEST_INVALID")
        .map_err(|_| stripe_payment_malformed())?;
    let canonical = value.get("guestAccountId");
    let legacy = value.get("folioId");
    let legacy_snake = value.get("folio_id");
    if canonical.is_some() && legacy.is_some() && canonical != legacy {
        return Err(stripe_payment_malformed());
    }
    if canonical.is_some() && legacy_snake.is_some() && canonical != legacy_snake {
        return Err(stripe_payment_malformed());
    }
    if legacy.is_some() && legacy_snake.is_some() && legacy != legacy_snake {
        return Err(stripe_payment_malformed());
    }
    let guest_account_id = canonical
        .or(legacy)
        .or(legacy_snake)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(stripe_payment_malformed)?;
    let guest_account_id = id(guest_account_id, "PMS_STRIPE_PAYMENT_REQUEST_INVALID")
        .map_err(|_| stripe_payment_malformed())?;
    let kind = value
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .filter(|kind| matches!(*kind, "receipt" | "deposit"))
        .ok_or_else(stripe_payment_malformed)?;
    let amount_minor = match value.get("amountMinor").and_then(serde_json::Value::as_i64) {
        Some(amount) if (1..=MAX_MONEY).contains(&amount) => amount,
        _ => return Err(stripe_payment_malformed()),
    };
    let payer_email = match value.get("payerEmail") {
        None => String::new(),
        Some(raw) => raw
            .as_str()
            .filter(|email| {
                cp_len(email) <= 254
                    && !email
                        .chars()
                        .any(|ch| ch.is_whitespace() || ch.is_control())
            })
            .ok_or_else(stripe_payment_malformed)?
            .to_owned(),
    };
    Ok(PmsCreateStripePaymentCommand {
        property_id,
        guest_account_id,
        kind: kind.to_owned(),
        amount_minor,
        payer_email,
        idempotency_key: key.to_owned(),
    })
}

/// Actions accepted by the native counter-Stripe refund ingress. This is
/// a transport allow-list mirroring the retained route dispatch plus the
/// company Finance list; any other action is the retained 422
/// `PMS_REFUND_ACTION`.
pub const STRIPE_REFUND_ACTIONS: &[&str] = &["request", "approve", "recover", "finance"];

fn stripe_refund_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_STRIPE_REFUND_INVALID",
        "Use one bounded Stripe refund request.",
    )
}

/// Validated counter-Stripe refund command (see
/// [`PmsHttpStripeRefundRequest`]).
#[derive(Clone, Debug)]
pub struct PmsStripeRefundCommand {
    pub action: String,
    pub payment_id: String,
    pub amount_minor: Option<i64>,
    pub reason: String,
    pub payer_email: Option<String>,
}

/// Bounded transport parser for counter-Stripe refunds, mirroring the
/// retained route exactly: `finance` is the company Finance list and needs
/// no `id` (mirroring the booking-refund `finance` action), otherwise a
/// missing or non-string `id` is the retained 422 `PMS_REFUND_ID_REQUIRED`
/// (checked before the action), an unknown or missing `action` is the
/// retained 422 `PMS_REFUND_ACTION`, `request`
/// requires a positive bounded `amountMinor` and a reason trimming to at
/// least 3 scalars, `recover` collapses a non-string `reason` to empty
/// as the route presents it and forwards an optional bounded
/// `payerEmail`, and `approve` forwards only the payment id.
pub fn parse_stripe_refund_command(bytes: &[u8]) -> Result<PmsStripeRefundCommand, BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(stripe_refund_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| stripe_refund_malformed())?;
    if value.get("action").and_then(serde_json::Value::as_str) == Some("finance") {
        return Ok(PmsStripeRefundCommand {
            action: "finance".to_owned(),
            payment_id: String::new(),
            amount_minor: None,
            reason: String::new(),
            payer_email: None,
        });
    }
    let payment_id = value
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| BusinessError::invalid("PMS_REFUND_ID_REQUIRED", "Select a payment"))?;
    if cp_len(payment_id) > 200 {
        return Err(stripe_refund_malformed());
    }
    let action = value
        .get("action")
        .and_then(serde_json::Value::as_str)
        .filter(|action| STRIPE_REFUND_ACTIONS.contains(action))
        .ok_or_else(|| BusinessError::invalid("PMS_REFUND_ACTION", "Select a refund action"))?;
    let (amount_minor, reason, payer_email) = match action {
        "request" => {
            let amount = match value.get("amountMinor").and_then(serde_json::Value::as_i64) {
                Some(amount) if (1..=MAX_MONEY).contains(&amount) => amount,
                _ => return Err(stripe_refund_malformed()),
            };
            let reason = value
                .get("reason")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(stripe_refund_malformed)?;
            let reason = ecma_trim(reason);
            if cp_len(reason) < 3 {
                return Err(stripe_refund_malformed());
            }
            (Some(amount), reason.to_owned(), None)
        }
        "recover" => {
            let reason = value
                .get("reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let payer_email = match value.get("payerEmail") {
                None => None,
                Some(raw) => Some(
                    raw.as_str()
                        .filter(|email| {
                            !email.is_empty()
                                && cp_len(email) <= 254
                                && !email
                                    .chars()
                                    .any(|ch| ch.is_whitespace() || ch.is_control())
                        })
                        .ok_or_else(stripe_refund_malformed)?
                        .to_owned(),
                ),
            };
            (None, reason, payer_email)
        }
        _ => (None, String::new(), None),
    };
    Ok(PmsStripeRefundCommand {
        action: action.to_owned(),
        payment_id: payment_id.to_owned(),
        amount_minor,
        reason,
        payer_email,
    })
}

/// Presented management token from the `Authorization` header, mirroring
/// the public route exactly: the RFC 6750 scheme is case-insensitive,
/// anything else stays an empty token, and a value over the native
/// 200-char cap or bearing whitespace/control characters collapses to
/// that same empty token (the owner then refuses it as expired).
fn bearer_token(headers: &HeaderMap) -> Result<String, BusinessError> {
    let Some(raw) = unique_header(headers, header::AUTHORIZATION)? else {
        return Ok(String::new());
    };
    let presented = match raw.split_once([' ', '\t']) {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("bearer") => rest.trim(),
        _ => "",
    };
    if presented.chars().count() > 200
        || presented
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Ok(String::new());
    }
    Ok(presented.to_owned())
}

fn front_desk_selection(request: &Request) -> Result<PmsFrontDeskSelection, BusinessError> {
    let Some(query) = request.uri().query() else {
        return Ok(PmsFrontDeskSelection::default());
    };
    if query.chars().count() > QUERY_LIMIT {
        return Err(front_desk_malformed());
    }
    let mut parsed = PmsFrontDeskSelection::default();
    let mut seen = std::collections::BTreeSet::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        if !seen.insert(name.clone()) {
            return Err(front_desk_malformed());
        }
        match name.as_str() {
            "property" => parsed.property_id = Some(id(&value, "PMS_FRONT_DESK_REQUEST_INVALID")?),
            "status" => parsed.status = value,
            "q" => parsed.q = value,
            "page" => {
                parsed.page = value.parse::<u32>().map_err(|_| front_desk_malformed())?;
            }
            "selectedId" => {
                parsed.selected_id = Some(id(&value, "PMS_FRONT_DESK_REQUEST_INVALID")?)
            }
            "from" => {
                parsed.from = if value.is_empty() { None } else { Some(value) };
            }
            "to" => {
                parsed.to = if value.is_empty() { None } else { Some(value) };
            }
            _ => return Err(front_desk_malformed()),
        }
    }
    parsed.normalize();
    parsed.validate()?;
    Ok(parsed)
}

fn workspace_command_malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_WORKSPACE_COMMAND_INVALID",
        "Use one bounded PMS workspace command.",
    )
}

/// Bounded transport parser for the bare workspace selection, mirroring the
/// retained route exactly: no `view` is the complete payload; `property`
/// and `dayControls=1` are route-level params; the view object follows
/// `pmsReadSelectionSchema` (via `pmsReadSelectionFromSearch`). Known keys
/// irrelevant to the chosen view are ignored (the retained schema strips
/// them); unknown or duplicate keys are refused. List views for `rooms`,
/// `housekeeping` and `front-desk` are refused here because the native
/// `/pms/rooms` and `/pms/front-desk` subpaths own them.
pub fn parse_workspace_query(query: Option<&str>) -> Result<PmsWorkspaceSelection, BusinessError> {
    let Some(query) = query else {
        return Ok(PmsWorkspaceSelection::default());
    };
    if query.chars().count() > QUERY_LIMIT {
        return Err(workspace_invalid());
    }
    let mut property: Option<String> = None;
    let mut day_controls = false;
    let mut view_name: Option<String> = None;
    let mut section: Option<String> = None;
    let mut kind: Option<String> = None;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut detail_id: Option<String> = None;
    let mut page_raw: Option<String> = None;
    let mut q = String::new();
    let mut status = String::new();
    let mut building = String::new();
    let mut floor = String::new();
    let mut type_id_raw: Option<String> = None;
    let mut selected_id: Option<String> = None;
    let mut seen = std::collections::BTreeSet::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name).map_err(|_| workspace_invalid())?;
        let value = percent_decode(value).map_err(|_| workspace_invalid())?;
        if !seen.insert(name.clone()) {
            return Err(workspace_invalid());
        }
        match name.as_str() {
            "property" => {
                if cp_len(&value) > 200 {
                    return Err(workspace_invalid());
                }
                property = Some(value);
            }
            "dayControls" => day_controls = value == "1",
            "view" => view_name = Some(value),
            "section" => section = Some(value),
            "kind" => kind = Some(value),
            "from" => from = Some(value),
            "to" => to = Some(value),
            "id" => detail_id = Some(value),
            "page" => page_raw = Some(value),
            "q" => q = value,
            "status" => status = value,
            "building" => building = value,
            "floor" => floor = value,
            "typeId" => type_id_raw = Some(value),
            "selectedId" => selected_id = Some(value),
            _ => return Err(workspace_invalid()),
        }
    }
    let optional_id = |raw: Option<String>| -> Result<Option<String>, BusinessError> {
        match raw {
            None => Ok(None),
            Some(value) if valid_id_field(&value) => Ok(Some(value)),
            Some(_) => Err(workspace_invalid()),
        }
    };
    let view = match view_name.as_deref() {
        None => PmsWorkspaceView::Complete,
        Some("dashboard") => PmsWorkspaceView::Dashboard,
        Some("setup") => PmsWorkspaceView::Setup,
        Some("report") => PmsWorkspaceView::Report,
        Some("choices") => {
            let kind = kind
                .as_deref()
                .and_then(PmsWorkspaceChoicesKind::parse)
                .ok_or_else(workspace_invalid)?;
            PmsWorkspaceView::Choices {
                kind,
                q,
                selected_id: optional_id(selected_id)?,
            }
        }
        Some("calendar") => {
            let from = from.ok_or_else(workspace_invalid)?;
            let to = to.ok_or_else(workspace_invalid)?;
            PmsWorkspaceView::Calendar { from, to }
        }
        Some("detail") => {
            let id = detail_id
                .filter(|value| valid_id_field(value))
                .ok_or_else(workspace_invalid)?;
            PmsWorkspaceView::Detail { id }
        }
        Some("list") => {
            let section_name = section.ok_or_else(workspace_invalid)?;
            if PmsWorkspaceListSection::is_native_elsewhere(&section_name) {
                return Err(workspace_invalid());
            }
            let section =
                PmsWorkspaceListSection::parse(&section_name).ok_or_else(workspace_invalid)?;
            let page = match page_raw.as_deref() {
                None | Some("") => 0,
                Some(raw) => raw.parse::<u32>().map_err(|_| workspace_invalid())?,
            };
            PmsWorkspaceView::List {
                section,
                from,
                to,
                page,
                q,
                status,
                building,
                floor,
                type_id: match type_id_raw {
                    None => None,
                    Some(value) if value.is_empty() => None,
                    Some(value) if valid_id_field(&value) => Some(value),
                    Some(_) => return Err(workspace_invalid()),
                },
                selected_id: optional_id(selected_id)?,
            }
        }
        Some(_) => return Err(workspace_invalid()),
    };
    let mut selection = PmsWorkspaceSelection {
        property_id: property,
        day_controls,
        view,
    };
    selection.normalize();
    selection.validate()?;
    Ok(selection)
}

fn workspace_selection(request: &Request) -> Result<PmsWorkspaceSelection, BusinessError> {
    parse_workspace_query(request.uri().query())
}

/// Bounded transport parser for a bare workspace command: one JSON object
/// with one bounded string `operation` and a present bounded idempotency
/// key. The remaining fields are forwarded untouched for the backend; the
/// operation allow-list and every effect stay composition-owned (see the
/// `workspace_command` backend contract for the retained blockers).
pub fn parse_workspace_command(
    bytes: &[u8],
    idempotency_key: Option<&str>,
) -> Result<(String, serde_json::Value), BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(workspace_command_malformed());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| workspace_command_malformed())?;
    if value.as_object().is_none() {
        return Err(workspace_command_malformed());
    }
    let operation = value
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .filter(|operation| !operation.is_empty() && cp_len(operation) <= 120)
        .ok_or_else(workspace_command_malformed)?;
    let _key = idempotency_key
        .filter(|key| !key.is_empty() && key.chars().count() <= 200)
        .ok_or_else(workspace_command_malformed)?;
    Ok((operation.to_owned(), value))
}

/// Bounded transport parser for a caller-unit read plan request. The kind is
/// resolved against the owner read registry; no SQL is accepted from the wire.
/// Zero positional binds are allowed for fixed zero-argument reads; the
/// registry's `bind_count` still gates arity.
#[derive(serde::Deserialize)]
struct NativeReadCommand {
    kind: String,
    values: Vec<serde_json::Value>,
    #[serde(default)]
    operation: Option<String>,
}

fn plan_read_command(bytes: &[u8]) -> Result<NativeReadCommand, BusinessError> {
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(malformed());
    }
    let command: NativeReadCommand = serde_json::from_slice(bytes).map_err(|_| malformed())?;
    if command.kind.is_empty() || command.kind.chars().count() > 120 || command.values.len() > 64 {
        return Err(malformed());
    }
    Ok(command)
}

/// Browser-facing caller-unit read/guard plan. The kind is resolved against the
/// owner's native read, guard and write registries; the exact SQL (or assertion insert
/// built from a fixed guard condition) is returned for the caller to prepare and
/// run on its own already-open unit. No SQL is accepted from the wire, no write
/// ledger is touched and nothing is executed here.
async fn plan_read(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let command = plan_read_command(&bytes)?;
        let (sql, values) =
            if let Some(guard) = crate::adapters::native_read_sql::guard_statement(&command.kind) {
                let operation = command.operation.as_deref().ok_or_else(malformed)?;
                if operation.is_empty() || operation.chars().count() > 120 {
                    return Err(malformed());
                }
                if command.values.len() != guard.bind_count {
                    return Err(malformed());
                }
                let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
                    .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                    .ok_or_else(malformed)?;
                let mut values = vec![serde_json::json!(key), serde_json::json!(operation)];
                values.extend(command.values.iter().cloned());
                (
                    format!("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)", guard.condition),
                    values,
                )
            } else if let Some(statement) =
                crate::adapters::native_read_sql::write_statement(&command.kind)
            {
                if command.values.len() != statement.bind_count {
                    return Err(malformed());
                }
                (statement.sql.to_owned(), command.values)
            } else if let Some(statement) =
                crate::adapters::native_read_sql::read_statement(&command.kind)
            {
                if command.values.len() != statement.bind_count {
                    return Err(malformed());
                }
                (statement.sql.to_owned(), command.values)
            } else if let Some(plan) = crate::adapters::native_read_dynamic::plan_dynamic_read(
                &command.kind,
                &command.values,
            ) {
                (plan.sql, plan.values)
            } else {
                return Err(malformed());
            };
        let executed = match &state.plan_executor {
            Some(executor) => Some(
                executor
                    .execute_plan(PmsPlanExecuteRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        kind: &command.kind,
                        sql: &sql,
                        values: &values,
                        lock: false,
                    })
                    .await?,
            ),
            None => None,
        };
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        });
        if let (Some(object), Some(serde_json::Value::Object(extra))) =
            (data.as_object_mut(), executed)
        {
            object.extend(extra);
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

/// Fixed caller-unit lock plan. The kind resolves to one owner lock statement;
/// the caller prepares and runs it on its own already-open unit so the lock
/// order and transaction scope stay with the caller. No SQL is accepted.
async fn plan_lock(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let command = plan_read_command(&bytes)?;
        if !command.kind.starts_with("pms_lock_") {
            return Err(malformed());
        }
        let lock = crate::adapters::native_read_sql::lock_statement(&command.kind)
            .ok_or_else(malformed)?;
        if command.values.len() != lock.bind_count {
            return Err(malformed());
        }
        let sql = lock.sql.to_owned();
        let values = command.values;
        let executed = match &state.plan_executor {
            Some(executor) => Some(
                executor
                    .execute_plan(PmsPlanExecuteRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        kind: &command.kind,
                        sql: &sql,
                        values: &values,
                        lock: true,
                    })
                    .await?,
            ),
            None => None,
        };
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        });
        if let (Some(object), Some(serde_json::Value::Object(extra))) =
            (data.as_object_mut(), executed)
        {
            object.extend(extra);
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

pub fn pms_http_router(targets: Vec<PmsHttpTarget>) -> Result<Router, BusinessError> {
    pms_http_router_with_plan_executor(targets, None)
}

pub fn pms_http_router_with_plan_executor(
    targets: Vec<PmsHttpTarget>,
    plan_executor: Option<Arc<dyn PmsPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PMS_BOARD_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pms",
            get(read_workspace).post(workspace_command),
        )
        .route("/api/v1/holdings/{holding_slug}/pms/rooms", get(read_rooms))
        .route(
            "/api/v1/holdings/{holding_slug}/pms/front-desk",
            get(read_front_desk),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/booking-refunds/context",
            get(read_refund_context),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/booking-refunds",
            post(refund_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/quote",
            post(public_quote_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/offers",
            post(public_offers_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/reservations",
            post(create_reservation_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/change-quote",
            post(change_quote_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/cancel-quote",
            post(cancel_quote_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/change-confirm",
            post(change_confirm_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/cancel-confirm",
            post(cancel_confirm_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/cancel",
            post(public_cancel_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/manage",
            post(public_manage_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/payment-status",
            get(booking_payment_status_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/catalog",
            get(public_catalog_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/rate-limit",
            post(booking_rate_limit_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/document",
            post(public_document_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/recover",
            post(public_recover_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/reconcile",
            post(booking_reconcile_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/public-booking/drain",
            post(booking_drain_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/lock-plan",
            post(plan_lock),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/booking-changes",
            post(staff_booking_change_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/stripe-payments",
            post(create_stripe_payment_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/stripe-refunds",
            post(stripe_refund_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/{action}",
            post(staff_booking_search_command),
        )
        .with_state(Arc::new(PmsHttpState {
            targets: configured,
            plan_executor,
        })))
}

/// Exact-path native list views, mirroring the retained TS `GET /pms`
/// handler: only `view=list` with `section` in
/// `rooms|housekeeping|front-desk` leaves the workspace selection for the
/// native board/front-desk backends on this same path. Every other view
/// (including non-native list sections) keeps the workspace selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ExactListKind {
    Rooms,
    Housekeeping,
    FrontDesk,
}

fn exact_list_kind(query: Option<&str>) -> Option<ExactListKind> {
    let query = query?;
    if query.chars().count() > QUERY_LIMIT {
        return None;
    }
    let (mut view, mut section) = (None, None);
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match percent_decode(name).ok()?.as_str() {
            "view" if view.is_none() => view = Some(percent_decode(value).ok()?),
            "section" if section.is_none() => section = Some(percent_decode(value).ok()?),
            "view" | "section" => return None,
            _ => {}
        }
    }
    if view.as_deref() != Some("list") {
        return None;
    }
    match section.as_deref() {
        Some("rooms") => Some(ExactListKind::Rooms),
        Some("housekeeping") => Some(ExactListKind::Housekeeping),
        Some("front-desk") => Some(ExactListKind::FrontDesk),
        _ => None,
    }
}

fn exact_query_pairs(
    query: Option<&str>,
    invalid: fn() -> BusinessError,
) -> Result<BTreeMap<String, String>, BusinessError> {
    let mut pairs = BTreeMap::new();
    let Some(query) = query else {
        return Ok(pairs);
    };
    if query.chars().count() > QUERY_LIMIT {
        return Err(invalid());
    }
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        if pairs.insert(name, value).is_some() {
            return Err(invalid());
        }
    }
    Ok(pairs)
}

/// Board selection for one exact-path native list view, with the retained
/// route's `selectedId` fallbacks (`record`, then `detailId`).
fn exact_list_board_selection(
    query: Option<&str>,
    kind: ExactListKind,
) -> Result<PmsBoardSelection, BusinessError> {
    let pairs = exact_query_pairs(query, malformed)?;
    let section = match kind {
        ExactListKind::Rooms => PmsBoardSection::Rooms,
        ExactListKind::Housekeeping => PmsBoardSection::Housekeeping,
        ExactListKind::FrontDesk => return Err(malformed()),
    };
    let mut parsed = PmsBoardSelection {
        section,
        ..Default::default()
    };
    for (name, value) in &pairs {
        match name.as_str() {
            "view" | "section" | "selectedId" | "record" | "detailId" => {}
            "property" => parsed.property_id = Some(id(value, "PMS_BOARD_REQUEST_INVALID")?),
            "status" => parsed.status = value.clone(),
            "q" => parsed.q = value.clone(),
            "building" => parsed.building = value.clone(),
            "floor" => parsed.floor = value.clone(),
            "typeId" => {
                parsed.type_id = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            "page" => parsed.page = value.parse::<u32>().map_err(|_| malformed())?,
            "from" => {
                parsed.from = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            "to" => {
                parsed.to = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            _ => return Err(malformed()),
        }
    }
    if let Some(selected) = pairs
        .get("selectedId")
        .or_else(|| pairs.get("record"))
        .or_else(|| pairs.get("detailId"))
    {
        parsed.selected_id = Some(id(selected, "PMS_BOARD_REQUEST_INVALID")?);
    }
    parsed.normalize();
    parsed.validate()?;
    Ok(parsed)
}

/// Front-desk selection for the exact-path native list view, with the
/// retained route's `queue` status fallback and `selectedId` fallbacks
/// (`record`, then `detailId`, then `guestAccount`).
fn exact_list_front_desk_selection(
    query: Option<&str>,
) -> Result<PmsFrontDeskSelection, BusinessError> {
    let pairs = exact_query_pairs(query, front_desk_malformed)?;
    let mut parsed = PmsFrontDeskSelection::default();
    for (name, value) in &pairs {
        match name.as_str() {
            "view" | "section" | "selectedId" | "record" | "detailId" | "guestAccount"
            | "queue" => {}
            "property" => parsed.property_id = Some(id(value, "PMS_FRONT_DESK_REQUEST_INVALID")?),
            "status" => parsed.status = value.clone(),
            "q" => parsed.q = value.clone(),
            "page" => parsed.page = value.parse::<u32>().map_err(|_| front_desk_malformed())?,
            "from" => {
                parsed.from = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            "to" => {
                parsed.to = if value.is_empty() {
                    None
                } else {
                    Some(value.clone())
                }
            }
            _ => return Err(front_desk_malformed()),
        }
    }
    if let Some(status) = pairs.get("status").or_else(|| pairs.get("queue")) {
        parsed.status = status.clone();
    }
    if let Some(selected) = pairs
        .get("selectedId")
        .or_else(|| pairs.get("record"))
        .or_else(|| pairs.get("detailId"))
        .or_else(|| pairs.get("guestAccount"))
    {
        parsed.selected_id = Some(id(selected, "PMS_FRONT_DESK_REQUEST_INVALID")?);
    }
    parsed.normalize();
    parsed.validate()?;
    Ok(parsed)
}

/// Retained bare-handler command rejections, enforced at ingress from the
/// owner registry (`domain::pms_workspace_command::classify`) with the
/// retained TS `pmsCommand` status, code and message. Every other
/// operation (native families and not-yet-native alike) forwards to the
/// composition backend untouched.
pub fn exact_workspace_command_rejection(operation: &str) -> Option<BusinessError> {
    use crate::domain::pms_workspace_command::PmsWorkspaceCommandDisposition;
    let command = crate::domain::pms_workspace_command::classify(operation)?;
    let PmsWorkspaceCommandDisposition::ExactRejection(code) = command.disposition else {
        return None;
    };
    Some(match code {
        "PMS_INTERNAL_COMMAND" => BusinessError::new(
            FailureKind::Forbidden,
            code,
            "Restaurant charges must come from a POS transaction",
        ),
        "PMS_WORKER_ONLY" => BusinessError::new(
            FailureKind::Forbidden,
            code,
            "This command is only used by day-close work",
        ),
        "PMS_CORRECTION_REQUEST_REQUIRED" => BusinessError::new(
            FailureKind::Conflict,
            code,
            "Request a charge correction and have another authorized person review it.",
        ),
        _ => BusinessError::new(
            FailureKind::Forbidden,
            code,
            "This Hotel command is unavailable.",
        ),
    })
}

async fn read_workspace(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let kind = exact_list_kind(request.uri().query());
        let query = request.uri().query().map(str::to_owned);
        let workspace = match kind {
            None => Some(workspace_selection(&request)?),
            Some(_) => None,
        };
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| workspace_invalid())?;
        match kind {
            Some(ExactListKind::FrontDesk) => {
                let selection = exact_list_front_desk_selection(query.as_deref())?;
                target
                    .backend
                    .front_desk(PmsHttpFrontDeskRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        selection,
                    })
                    .await
            }
            Some(board) => {
                let selection = exact_list_board_selection(query.as_deref(), board)?;
                target
                    .backend
                    .read(PmsHttpReadRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        selection,
                    })
                    .await
            }
            None => {
                target
                    .backend
                    .workspace(PmsHttpWorkspaceRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        selection: workspace.expect("non-list view parsed above"),
                    })
                    .await
            }
        }
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn workspace_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if unique_header(request.headers(), header::ORIGIN)? != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(workspace_command_malformed());
        }
        if request.uri().query().is_some() {
            return Err(workspace_command_malformed());
        }
        let key = unique_header(
            request.headers(),
            HeaderName::from_static("idempotency-key"),
        )?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "An Idempotency-Key is required.",
            )
        })?
        .to_owned();
        if key.chars().count() > 200 {
            return Err(workspace_command_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| workspace_command_malformed())?;
        let (operation, command) = parse_workspace_command(&bytes, Some(&key))?;
        if let Some(rejection) = exact_workspace_command_rejection(&operation) {
            return Err(rejection);
        }
        target
            .backend
            .workspace_command(PmsHttpWorkspaceCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                operation: &operation,
                idempotency_key: key,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_rooms(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let selection = selection(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read(PmsHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                selection,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_front_desk(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let selection = front_desk_selection(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| front_desk_malformed())?;
        target
            .backend
            .front_desk(PmsHttpFrontDeskRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                selection,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_refund_context(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let selection = refund_context_selection(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| refund_context_malformed())?;
        target
            .backend
            .refund_context(PmsHttpRefundContextRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                selection,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn refund_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if unique_header(request.headers(), header::ORIGIN)? != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(refund_command_malformed());
        }
        if request.uri().query().is_some() {
            return Err(refund_command_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| refund_command_malformed())?;
        let (action, command) = parse_refund_command(&bytes)?;
        target
            .backend
            .refund(PmsHttpRefundRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                action: &action,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn public_quote_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if unique_header(request.headers(), header::ORIGIN)? != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(public_quote_malformed());
        }
        if request.uri().query().is_some() {
            return Err(public_quote_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| public_quote_malformed())?;
        let (property_id, raw) = parse_public_quote_command(&bytes)?;
        target
            .backend
            .public_quote(PmsHttpPublicQuoteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                property_id: &property_id,
                raw,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

fn public_booking_json_origin(
    headers: &HeaderMap,
    target: &PmsHttpTarget,
    malformed: fn() -> BusinessError,
) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    if !unique_header(headers, header::CONTENT_TYPE)?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(malformed());
    }
    Ok(())
}

async fn public_offers_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, public_offers_malformed)?;
        if request.uri().query().is_some() {
            return Err(public_offers_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| public_offers_malformed())?;
        let (search, property_id) = parse_public_offers_command(&bytes)?;
        target
            .backend
            .public_offers(PmsHttpPublicOffersRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                search,
                property_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn booking_rate_limit_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, booking_rate_limit_malformed)?;
        if request.uri().query().is_some() {
            return Err(booking_rate_limit_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| booking_rate_limit_malformed())?;
        let (key, limit) = parse_booking_rate_limit_command(&bytes)?;
        target
            .backend
            .booking_rate_limit(PmsHttpPublicRateLimitRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key,
                limit,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}
async fn create_reservation_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, create_reservation_malformed)?;
        if request.uri().query().is_some() {
            return Err(create_reservation_malformed());
        }
        let headers = request.headers().clone();
        let idempotency_key =
            unique_header(&headers, HeaderName::from_static("idempotency-key"))?.map(str::to_owned);
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| create_reservation_malformed())?;
        let (raw, idempotency_key) =
            parse_create_reservation_command(&bytes, idempotency_key.as_deref())?;
        target
            .backend
            .create_reservation(PmsHttpCreateReservationRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                raw,
                idempotency_key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn public_change_quote_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
    kind: &'static str,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, public_change_quote_malformed)?;
        if request.uri().query().is_some() {
            return Err(public_change_quote_malformed());
        }
        let headers = request.headers().clone();
        let token = bearer_token(&headers)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| public_change_quote_malformed())?;
        let raw = parse_public_change_quote_command(&bytes)?;
        target
            .backend
            .public_change_quote(PmsHttpPublicChangeQuoteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
                token,
                raw,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn public_change_confirm_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
    kind: &'static str,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, public_change_confirm_malformed)?;
        if request.uri().query().is_some() {
            return Err(public_change_confirm_malformed());
        }
        let headers = request.headers().clone();
        let token = bearer_token(&headers)?;
        let idempotency_key =
            unique_header(&headers, HeaderName::from_static("idempotency-key"))?.map(str::to_owned);
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| public_change_confirm_malformed())?;
        let (proposal_token, idempotency_key) =
            parse_public_change_confirm_command(&bytes, idempotency_key.as_deref())?;
        target
            .backend
            .public_change_confirm(PmsHttpPublicChangeConfirmRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
                token,
                proposal_token,
                idempotency_key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn public_cancel_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, public_cancel_malformed)?;
        if request.uri().query().is_some() {
            return Err(public_cancel_malformed());
        }
        let headers = request.headers().clone();
        let token = bearer_token(&headers)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| public_cancel_malformed())?;
        parse_public_cancel_command(&bytes)?;
        target
            .backend
            .public_cancel(PmsHttpPublicCancelRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                token,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn public_manage_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, public_manage_malformed)?;
        if request.uri().query().is_some() {
            return Err(public_manage_malformed());
        }
        let headers = request.headers().clone();
        let token = bearer_token(&headers)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| public_manage_malformed())?;
        parse_public_manage_command(&bytes)?;
        target
            .backend
            .public_manage(PmsHttpPublicManageRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                token,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn public_document_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, public_document_malformed)?;
        if request.uri().query().is_some() {
            return Err(public_document_malformed());
        }
        let headers = request.headers().clone();
        let token = bearer_token(&headers)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| public_document_malformed())?;
        let document_id = parse_public_document_command(&bytes)?;
        target
            .backend
            .public_document(PmsHttpPublicDocumentRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                token,
                document_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn change_quote_command(
    state: State<Arc<PmsHttpState>>,
    slug: Path<String>,
    request: Request,
) -> Response {
    public_change_quote_command(state, slug, request, "change").await
}

async fn cancel_quote_command(
    state: State<Arc<PmsHttpState>>,
    slug: Path<String>,
    request: Request,
) -> Response {
    public_change_quote_command(state, slug, request, "cancel").await
}

async fn change_confirm_command(
    state: State<Arc<PmsHttpState>>,
    slug: Path<String>,
    request: Request,
) -> Response {
    public_change_confirm_command(state, slug, request, "change").await
}

async fn cancel_confirm_command(
    state: State<Arc<PmsHttpState>>,
    slug: Path<String>,
    request: Request,
) -> Response {
    public_change_confirm_command(state, slug, request, "cancel").await
}

async fn booking_payment_status_read(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let attempt = parse_booking_payment_status_attempt(request.uri().query())?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| booking_payment_status_malformed())?;
        target
            .backend
            .booking_payment_status(PmsHttpBookingPaymentStatusRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                attempt,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

/// Public-booking catalog read: target resolution plus the empty-body
/// drain, mirroring the payment-status poll. No Origin check (GET) and
/// no query parsing: the retained TS catalog read ignores any query
/// string, so the ingress accepts and ignores it.
async fn public_catalog_read(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| public_catalog_malformed())?;
        target
            .backend
            .public_catalog(PmsHttpPublicCatalogRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

/// Public-booking access recovery: exact-Origin JSON ingress with the
/// bounded recover parser, mirroring the offers command. No Bearer
/// token is read on this action; the backend owner applies the
/// history guard and queues the access mail on a credential match.
async fn public_recover_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, public_recover_malformed)?;
        if request.uri().query().is_some() {
            return Err(public_recover_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| public_recover_malformed())?;
        let (number, email) = parse_public_recover_command(&bytes)?;
        target
            .backend
            .public_recover(PmsHttpPublicRecoverRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                number,
                email,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn booking_reconcile_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, booking_reconcile_malformed)?;
        if request.uri().query().is_some() {
            return Err(booking_reconcile_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| booking_reconcile_malformed())?;
        let payment_id = parse_booking_reconcile_command(&bytes)?;
        target
            .backend
            .reconcile_booking_payment(PmsHttpBookingReconcileRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                payment_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn booking_drain_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, booking_drain_malformed)?;
        if request.uri().query().is_some() {
            return Err(booking_drain_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| booking_drain_malformed())?;
        parse_booking_drain_command(&bytes)?;
        target
            .backend
            .drain_booking_payments(PmsHttpBookingDrainRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn staff_booking_search_command(
    State(state): State<Arc<PmsHttpState>>,
    Path((slug, action)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        // The retained `[action]` route refuses only a present mismatched
        // Origin; a missing Origin reaches the backend (the session check
        // there still gates the call), unlike the sibling staff routes.
        if let Some(origin) = unique_header(request.headers(), header::ORIGIN)?
            && origin != target.origin.as_str()
        {
            return Err(origin_forbidden());
        }
        if action != "availability" && action != "quote" {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found",
            ));
        }
        if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(staff_search_malformed());
        }
        if request.uri().query().is_some() {
            return Err(staff_search_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| staff_search_malformed())?;
        let (property_id, input) = parse_staff_booking_search_command(&bytes)?;
        target
            .backend
            .staff_booking_search(PmsHttpStaffBookingSearchRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                action: &action,
                property_id,
                input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn staff_booking_change_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, staff_booking_change_malformed)?;
        if request.uri().query().is_some() {
            return Err(staff_booking_change_malformed());
        }
        let headers = request.headers().clone();
        let idempotency_key =
            unique_header(&headers, HeaderName::from_static("idempotency-key"))?.map(str::to_owned);
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| staff_booking_change_malformed())?;
        let command = parse_staff_booking_change_command(&bytes, idempotency_key.as_deref())?;
        target
            .backend
            .staff_booking_change(PmsHttpStaffBookingChangeRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                action: &command.action,
                reservation_id: command.reservation_id,
                reason: command.reason,
                override_flag: command.override_flag,
                items: command.items,
                proposal_token: command.proposal_token,
                idempotency_key: command.idempotency_key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn create_stripe_payment_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, stripe_payment_malformed)?;
        if request.uri().query().is_some() {
            return Err(stripe_payment_malformed());
        }
        let headers = request.headers().clone();
        let idempotency_key =
            unique_header(&headers, HeaderName::from_static("idempotency-key"))?.map(str::to_owned);
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| stripe_payment_malformed())?;
        let command = parse_create_stripe_payment_command(&bytes, idempotency_key.as_deref())?;
        target
            .backend
            .create_stripe_payment(PmsHttpCreateStripePaymentRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                property_id: command.property_id,
                guest_account_id: command.guest_account_id,
                kind: command.kind,
                amount_minor: command.amount_minor,
                payer_email: command.payer_email,
                idempotency_key: command.idempotency_key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn stripe_refund_command(
    State(state): State<Arc<PmsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        public_booking_json_origin(request.headers(), target, stripe_refund_malformed)?;
        if request.uri().query().is_some() {
            return Err(stripe_refund_malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| stripe_refund_malformed())?;
        let command = parse_stripe_refund_command(&bytes)?;
        target
            .backend
            .stripe_refund(PmsHttpStripeRefundRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                action: &command.action,
                payment_id: command.payment_id,
                amount_minor: command.amount_minor,
                reason: command.reason,
                payer_email: command.payer_email,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        parse_booking_drain_command, parse_booking_payment_status_attempt,
        parse_booking_reconcile_command, parse_create_reservation_command,
        parse_create_stripe_payment_command, parse_public_cancel_command,
        parse_public_change_confirm_command, parse_public_change_quote_command,
        parse_public_document_command, parse_public_manage_command, parse_public_offers_command,
        parse_public_recover_command, parse_refund_command, parse_staff_booking_change_command,
        parse_staff_booking_search_command, parse_stripe_refund_command, parse_workspace_command,
        parse_workspace_query, plan_read_command,
    };
    use crate::domain::pms_workspace::{
        PmsWorkspaceListSection, PmsWorkspaceSelection, PmsWorkspaceView,
    };

    #[test]
    fn read_plan_accepts_zero_bind_kinds() {
        let command =
            plan_read_command(br#"{"kind":"pms_rd_booking_payment_refunds","values":[]}"#)
                .expect("zero-bind read plan");
        assert_eq!(command.kind, "pms_rd_booking_payment_refunds");
        assert!(command.values.is_empty());
    }

    #[test]
    fn read_plan_rejects_unbounded_values() {
        let values = (0..65).map(|_| "1").collect::<Vec<_>>().join(",");
        let body = format!(r#"{{"kind":"pms_rd_documents","values":[{values}]}}"#);
        assert!(plan_read_command(body.as_bytes()).is_err());
    }

    fn refund_err(body: &[u8]) -> String {
        parse_refund_command(body)
            .expect_err("malformed refund command must be rejected at ingress")
            .code
            .to_owned()
    }

    #[test]
    fn refund_request_command_requires_bounded_parts_and_amounts() {
        let head = r#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"user-1","reason":"Guest asked","wanted":"#;
        for wanted in [
            "[]",
            r#"[{"stayId":"stay-1","amount":0}]"#,
            r#"[{"stayId":"stay-1","amount":-5}]"#,
            r#"[{"stayId":"stay-1","amount":100000000000}]"#,
            "[5]",
            r#"[{"amount":100}]"#,
        ] {
            let body = format!("{head}{wanted}}}");
            assert_eq!(
                refund_err(body.as_bytes()),
                "PMS_REFUND_COMMAND_INVALID",
                "{body}"
            );
        }
        let parts = (0..21)
            .map(|n| format!(r#"{{"stayId":"stay-{n}","amount":1}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let body = format!("{head}[{parts}]}}");
        assert_eq!(refund_err(body.as_bytes()), "PMS_REFUND_COMMAND_INVALID");
        // The retained TS request entry point has no reason of its own; the
        // bounded ingress still refuses a blank reason before the backend.
        let body = r#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"user-1","reason":"  ","wanted":[{"stayId":"stay-1","amount":100}]}"#;
        assert_eq!(refund_err(body.as_bytes()), "PMS_REFUND_COMMAND_INVALID");
        let body = r#"{"action":"request","propertyId":"prop-1","requestedBy":"user-1","reason":"Guest asked","wanted":[{"stayId":"stay-1","amount":100}]}"#;
        assert_eq!(refund_err(body.as_bytes()), "PMS_REFUND_COMMAND_INVALID");
        // The money ceiling itself is accepted.
        let body = r#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"user-1","reason":"Guest asked","wanted":[{"stayId":"stay-1","amount":99999999999}]}"#;
        let (action, _) = parse_refund_command(body.as_bytes()).expect("bounded request");
        assert_eq!(action, "request");
        // `requestedBy` is session-derived in composition, so a command
        // without it is accepted; a present one must still be bounded.
        let body = r#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","reason":"Guest asked","wanted":[{"stayId":"stay-1","amount":100}]}"#;
        let (action, _) = parse_refund_command(body.as_bytes()).expect("no requestedBy");
        assert_eq!(action, "request");
        let body = format!(
            r#"{{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"{}","reason":"Guest asked","wanted":[{{"stayId":"stay-1","amount":100}}]}}"#,
            "x".repeat(201)
        );
        assert_eq!(
            refund_err(body.as_bytes()),
            "PMS_REFUND_COMMAND_INVALID",
            "{body}"
        );
    }

    #[test]
    fn refund_command_clock_and_recovery_reason_bounds() {
        for body in [
            r#"{"action":"settle","id":"req-1","now":-1}"#,
            r#"{"action":"settle","id":"req-1","now":1.5}"#,
            r#"{"action":"finance","now":"soon"}"#,
            r#"{"action":"approve","id":""}"#,
        ] {
            assert_eq!(
                refund_err(body.as_bytes()),
                "PMS_REFUND_COMMAND_INVALID",
                "{body}"
            );
        }
        // Recovery notes carry the retained TS entry-point codes, not the
        // generic command shape (missing, blank and too-short alike).
        for (body, code) in [
            (
                r#"{"action":"recover-receipt","id":"req-1","reason":"ab"}"#,
                "PMS_RECEIPT_RECOVERY_INPUT",
            ),
            (
                r#"{"action":"recover-receipt","id":"req-1"}"#,
                "PMS_RECEIPT_RECOVERY_INPUT",
            ),
            (
                r#"{"action":"retry","id":"req-1","reason":" x "}"#,
                "PMS_REFUND_RETRY_INPUT",
            ),
            (
                r#"{"action":"retry","id":"req-1"}"#,
                "PMS_REFUND_RETRY_INPUT",
            ),
        ] {
            assert_eq!(refund_err(body.as_bytes()), code, "{body}");
        }
        // Approve carries no reason in the retained TS route; an extra field
        // is forwarded untouched for the backend to ignore.
        let (action, _) =
            parse_refund_command(br#"{"action":"approve","id":"req-1","reason":"x"}"#)
                .expect("approve shape");
        assert_eq!(action, "approve");
        let (action, _) = parse_refund_command(br#"{"action":"finance"}"#).expect("finance shape");
        assert_eq!(action, "finance");
    }

    #[test]
    fn public_offers_parser_bounds_property_and_requires_search() {
        let (search, property_id) =
            parse_public_offers_command(br#"{"search":{"arrival":"2026-01-01"}}"#)
                .expect("search only");
        assert_eq!(search["arrival"], "2026-01-01");
        assert_eq!(property_id, None);
        let (_, property_id) =
            parse_public_offers_command(br#"{"search":{},"propertyId":"hotel-1"}"#)
                .expect("with property");
        assert_eq!(property_id.as_deref(), Some("hotel-1"));
        for body in [
            br#"{"propertyId":"hotel-1"}"#.as_slice(),
            br#"{"search":{},"propertyId":""}"#.as_slice(),
            br#"{"search":{},"propertyId":7}"#.as_slice(),
            br#"[]"#.as_slice(),
        ] {
            assert_eq!(
                parse_public_offers_command(body)
                    .expect_err("malformed offers")
                    .code,
                "PMS_PUBLIC_OFFERS_REQUEST_INVALID"
            );
        }
        let long = format!(r#"{{"search":{{}},"propertyId":"{}"}}"#, "x".repeat(129));
        assert_eq!(
            parse_public_offers_command(long.as_bytes())
                .expect_err("oversized property")
                .code,
            "PMS_PUBLIC_OFFERS_REQUEST_INVALID"
        );
    }

    #[test]
    fn payment_status_attempt_parser_requires_one_bounded_token() {
        assert_eq!(
            parse_booking_payment_status_attempt(Some("attempt=abc.def")).expect("one attempt"),
            "abc.def"
        );
        for query in [
            None,
            Some(""),
            Some("attempt="),
            Some("attempt=a&attempt=b"),
            Some("other=a"),
            Some("attempt=a%20b"),
        ] {
            assert_eq!(
                parse_booking_payment_status_attempt(query)
                    .expect_err("malformed poll")
                    .code,
                "PMS_BOOKING_PAYMENT_STATUS_REQUEST_INVALID",
                "{query:?}"
            );
        }
        let long = format!("attempt={}", "x".repeat(201));
        assert_eq!(
            parse_booking_payment_status_attempt(Some(&long))
                .expect_err("oversized attempt")
                .code,
            "PMS_BOOKING_PAYMENT_STATUS_REQUEST_INVALID"
        );
    }

    #[test]
    fn booking_reconcile_parser_requires_one_bounded_payment_id() {
        assert_eq!(
            parse_booking_reconcile_command(br#"{"paymentId":"pay-1"}"#).expect("one payment id"),
            "pay-1"
        );
        for body in [
            br#"{}"#.as_slice(),
            br#"{"paymentId":""}"#.as_slice(),
            br#"{"paymentId":7}"#.as_slice(),
            br#"{"paymentId":"has space"}"#.as_slice(),
            br#"[]"#.as_slice(),
            "".as_bytes(),
        ] {
            assert_eq!(
                parse_booking_reconcile_command(body)
                    .expect_err("malformed reconcile")
                    .code,
                "PMS_BOOKING_RECONCILE_REQUEST_INVALID",
                "{body:?}"
            );
        }
        let long = format!(r#"{{"paymentId":"{}"}}"#, "x".repeat(129));
        assert_eq!(
            parse_booking_reconcile_command(long.as_bytes())
                .expect_err("oversized payment id")
                .code,
            "PMS_BOOKING_RECONCILE_REQUEST_INVALID"
        );
    }

    #[test]
    fn booking_drain_parser_requires_one_empty_object() {
        parse_booking_drain_command(br#"{}"#).expect("empty drain object");
        for body in [
            br#"{"paymentId":"pay-1"}"#.as_slice(),
            br#"[]"#.as_slice(),
            br#"null"#.as_slice(),
            "".as_bytes(),
        ] {
            assert_eq!(
                parse_booking_drain_command(body)
                    .expect_err("malformed drain")
                    .code,
                "PMS_BOOKING_DRAIN_REQUEST_INVALID",
                "{body:?}"
            );
        }
    }

    #[test]
    fn create_reservation_parser_requires_object_and_key() {
        let (raw, key) = parse_create_reservation_command(br#"{"propertyId":"h1"}"#, Some("k1"))
            .expect("object and key");
        assert_eq!(raw["propertyId"], "h1");
        assert_eq!(key, "k1");
        for (body, key) in [
            (br#"[]"#.as_slice(), Some("k1")),
            (br#"{"propertyId":"h1"}"#.as_slice(), None),
            (br#"{"propertyId":"h1"}"#.as_slice(), Some("")),
        ] {
            assert_eq!(
                parse_create_reservation_command(body, key)
                    .expect_err("malformed create")
                    .code,
                "PMS_PUBLIC_RESERVATION_REQUEST_INVALID"
            );
        }
    }

    #[test]
    fn change_parsers_require_object_bounded_proposal_and_key() {
        let raw = parse_public_change_quote_command(br#"{"items":[{"stayId":"s1"}]}"#)
            .expect("object body");
        assert_eq!(raw["items"][0]["stayId"], "s1");
        for body in [br#"[]"#.as_slice(), br#""#.as_slice()] {
            assert_eq!(
                parse_public_change_quote_command(body)
                    .expect_err("malformed change quote")
                    .code,
                "PMS_PUBLIC_CHANGE_QUOTE_REQUEST_INVALID"
            );
        }
        let (proposal, key) =
            parse_public_change_confirm_command(br#"{"proposalToken":"tok"}"#, Some("k1"))
                .expect("object and key");
        assert_eq!(proposal, "tok");
        assert_eq!(key, "k1");
        for (body, key) in [
            (br#"{"proposalToken":""}"#.as_slice(), Some("k1")),
            (br#"{}"#.as_slice(), Some("k1")),
            (br#"{"proposalToken":"tok"}"#.as_slice(), None),
            (br#"{"proposalToken":"tok"}"#.as_slice(), Some("")),
        ] {
            assert_eq!(
                parse_public_change_confirm_command(body, key)
                    .expect_err("malformed change confirm")
                    .code,
                "PMS_PUBLIC_CHANGE_CONFIRM_REQUEST_INVALID"
            );
        }
        assert!(parse_public_cancel_command(b"").is_ok());
        assert!(parse_public_cancel_command(br#"{}"#).is_ok());
        assert_eq!(
            parse_public_cancel_command(b"not json")
                .expect_err("malformed cancel")
                .code,
            "PMS_PUBLIC_CANCEL_REQUEST_INVALID"
        );
    }

    fn workspace_err(query: Option<&str>) -> String {
        parse_workspace_query(query)
            .expect_err("malformed workspace selection must be rejected at ingress")
            .code
            .to_owned()
    }

    #[test]
    fn workspace_query_complete_and_route_params() {
        assert_eq!(
            parse_workspace_query(None).expect("no query is complete"),
            PmsWorkspaceSelection::default()
        );
        let selection =
            parse_workspace_query(Some("property=hotel-1&dayControls=1")).expect("route params");
        assert_eq!(selection.property_id.as_deref(), Some("hotel-1"));
        assert!(selection.day_controls);
        assert!(selection.day_controls_requested());
        // Only the exact retained value `1` opts in; anything else is off.
        let selection =
            parse_workspace_query(Some("property=hotel-1&dayControls=true")).expect("flag off");
        assert!(!selection.day_controls);
        // Bare views carry no selection fields.
        for (query, view) in [
            ("view=dashboard", PmsWorkspaceView::Dashboard),
            ("view=setup", PmsWorkspaceView::Setup),
            ("view=report", PmsWorkspaceView::Report),
        ] {
            let selection = parse_workspace_query(Some(query)).expect("bare view");
            assert_eq!(selection.view, view, "{query}");
        }
    }

    #[test]
    fn workspace_query_views_mirror_retained_schema() {
        let selection =
            parse_workspace_query(Some("view=choices&kind=guest&q=%20ann%20")).expect("choices");
        assert_eq!(
            selection.view,
            PmsWorkspaceView::Choices {
                kind: crate::domain::pms_workspace::PmsWorkspaceChoicesKind::Guest,
                q: "ann".to_owned(),
                selected_id: None,
            }
        );
        let selection = parse_workspace_query(Some(
            "view=list&section=night-audit&status=running&page=2&from=2026-01-01&to=2026-01-31&selectedId=stay-1",
        ))
        .expect("night-audit list");
        match selection.view {
            PmsWorkspaceView::List {
                section,
                page,
                status,
                from,
                to,
                selected_id,
                ..
            } => {
                assert_eq!(section, PmsWorkspaceListSection::NightAudit);
                assert_eq!(page, 2);
                assert_eq!(status, "running");
                assert_eq!(from.as_deref(), Some("2026-01-01"));
                assert_eq!(to.as_deref(), Some("2026-01-31"));
                assert_eq!(selected_id.as_deref(), Some("stay-1"));
            }
            other => panic!("expected list view, got {other:?}"),
        }
        // Retained coercion: an empty page is 0; single-sided list ranges pass.
        let selection =
            parse_workspace_query(Some("view=list&section=guests&page=&from=2026-01-01"))
                .expect("coerced page and one-sided range");
        assert!(matches!(
            selection.view,
            PmsWorkspaceView::List { page: 0, .. }
        ));
    }

    #[test]
    fn workspace_query_refuses_native_sections_and_malformed_views() {
        for query in [
            "view=list&section=rooms",
            "view=list&section=housekeeping",
            "view=list&section=front-desk",
            "view=list&section=settings",
            "view=list",
            "view=unknown",
            "view=detail",
            "view=detail&id=",
            "view=calendar&from=2026-01-01",
            "view=choices",
            "view=choices&kind=room",
            "view=setup&bogus=1",
            "view=setup&view=report",
            "view=list&section=cashier&status=bogus",
            "view=list&section=cashier&page=10001",
            "view=list&section=cashier&page=-1",
            "view=list&section=cashier&selectedId=",
        ] {
            assert_eq!(
                workspace_err(Some(query)),
                "PMS_WORKSPACE_REQUEST_INVALID",
                "{query}"
            );
        }
        // Calendar order is the retained range error, not the generic invalid.
        assert_eq!(
            workspace_err(Some("view=calendar&from=2026-01-02&to=2026-01-01")),
            "PMS_WORKSPACE_RANGE_INVALID"
        );
        assert_eq!(
            workspace_err(Some(
                "view=list&section=cashier&from=2026-02-30&to=2026-03-01"
            )),
            "PMS_WORKSPACE_RANGE_INVALID"
        );
        // Known keys irrelevant to the view are stripped by the retained
        // schema, so they stay accepted here too.
        assert_eq!(
            parse_workspace_query(Some("view=setup&section=cashier&q=x"))
                .expect("irrelevant known keys stripped")
                .view,
            PmsWorkspaceView::Setup
        );
    }

    #[test]
    fn workspace_command_parser_requires_operation_and_key() {
        let (operation, value) =
            parse_workspace_command(br#"{"operation":"night.start","input":{}}"#, Some("k1"))
                .expect("bounded command");
        assert_eq!(operation, "night.start");
        assert_eq!(value["operation"], "night.start");
        for (body, key) in [
            (br#"{"input":{}}"#.as_slice(), Some("k1")),
            (br#"{"operation":""}"#.as_slice(), Some("k1")),
            (br#"{"operation":7}"#.as_slice(), Some("k1")),
            (br#"[]"#.as_slice(), Some("k1")),
            (br#"{"operation":"night.start"}"#.as_slice(), None),
            (br#"{"operation":"night.start"}"#.as_slice(), Some("")),
        ] {
            assert_eq!(
                parse_workspace_command(body, key)
                    .expect_err("malformed workspace command")
                    .code,
                "PMS_WORKSPACE_COMMAND_INVALID",
                "{body:?}"
            );
        }
        let long = format!(r#"{{"operation":"{}"}}"#, "x".repeat(121));
        assert_eq!(
            parse_workspace_command(long.as_bytes(), Some("k1"))
                .expect_err("oversized operation")
                .code,
            "PMS_WORKSPACE_COMMAND_INVALID"
        );
    }

    /// Backend that opts into nothing beyond the required room-board
    /// read. The workspace defaults must fail closed for every view
    /// until composition owns the authorizer-bound execution.
    struct ReadOnlyBackend;

    impl super::PmsHttpBackend for ReadOnlyBackend {
        fn read<'a>(
            &'a self,
            _request: super::PmsHttpReadRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            Box::pin(async {
                Err(super::BusinessError::new(
                    super::FailureKind::Unavailable,
                    "TEST_READ_ONLY",
                    "read not used",
                ))
            })
        }
    }

    #[tokio::test]
    async fn workspace_default_fails_closed_for_every_view() {
        use super::PmsHttpBackend as _;
        use crate::domain::pms_workspace::PmsWorkspaceChoicesKind;
        let backend = ReadOnlyBackend;
        let headers = super::HeaderMap::new();
        let mut views = vec![
            PmsWorkspaceView::Complete,
            PmsWorkspaceView::Dashboard,
            PmsWorkspaceView::Setup,
            PmsWorkspaceView::Report,
            PmsWorkspaceView::Choices {
                kind: PmsWorkspaceChoicesKind::Guest,
                q: String::new(),
                selected_id: None,
            },
            PmsWorkspaceView::Choices {
                kind: PmsWorkspaceChoicesKind::Block,
                q: "ann".to_owned(),
                selected_id: Some("g-1".to_owned()),
            },
            PmsWorkspaceView::Calendar {
                from: "2026-01-01".to_owned(),
                to: "2026-01-31".to_owned(),
            },
            PmsWorkspaceView::Detail {
                id: "rec-1".to_owned(),
            },
        ];
        for section in [
            PmsWorkspaceListSection::Reservations,
            PmsWorkspaceListSection::GuestAccounts,
            PmsWorkspaceListSection::Cashier,
            PmsWorkspaceListSection::Inventory,
            PmsWorkspaceListSection::Guests,
            PmsWorkspaceListSection::NightAudit,
        ] {
            views.push(PmsWorkspaceView::List {
                section,
                from: None,
                to: None,
                page: 0,
                q: String::new(),
                status: String::new(),
                building: String::new(),
                floor: String::new(),
                type_id: None,
                selected_id: None,
            });
        }
        for view in views {
            let selection = PmsWorkspaceSelection {
                view,
                ..Default::default()
            };
            let error = backend
                .workspace(super::PmsHttpWorkspaceRequest {
                    host: "acme.example",
                    holding_slug: "acme",
                    headers: &headers,
                    selection,
                })
                .await
                .expect_err("unimplemented workspace must fail closed");
            assert_eq!(error.code, "PMS_WORKSPACE_UNAVAILABLE");
            assert_eq!(error.kind, super::FailureKind::Unavailable);
        }
        let error = backend
            .workspace_command(super::PmsHttpWorkspaceCommandRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
                operation: "night.start",
                idempotency_key: "k1".to_owned(),
                command: serde_json::json!({}),
            })
            .await
            .expect_err("unimplemented workspace command must fail closed");
        assert_eq!(error.code, "PMS_WORKSPACE_COMMAND_UNAVAILABLE");
        assert_eq!(error.kind, super::FailureKind::Unavailable);
    }

    #[test]
    fn staff_booking_search_parser_bounds_property_and_requires_input() {
        let (property_id, input) = parse_staff_booking_search_command(
            br#"{"propertyId":"prop-1","input":{"arrival":"2026-01-01"}}"#,
        )
        .expect("bounded search");
        assert_eq!(property_id, "prop-1");
        assert_eq!(input["arrival"], "2026-01-01");
        // Input may be any JSON value; the backend schema gates its shape.
        let (_, input) = parse_staff_booking_search_command(br#"{"propertyId":"p","input":null}"#)
            .expect("null input forwarded");
        assert!(input.is_null());
        for body in [
            br#"{"input":{}}"#.as_slice(),
            br#"{"propertyId":"","input":{}}"#.as_slice(),
            br#"{"propertyId":7,"input":{}}"#.as_slice(),
            br#"{"propertyId":"prop-1"}"#.as_slice(),
            br#"[]"#.as_slice(),
        ] {
            assert_eq!(
                parse_staff_booking_search_command(body)
                    .expect_err("malformed staff search")
                    .code,
                "PMS_STAFF_SEARCH_REQUEST_INVALID",
                "{body:?}"
            );
        }
    }

    #[test]
    fn staff_booking_change_parser_mirrors_strict_schema() {
        let command = parse_staff_booking_change_command(
            br#"{"action":"change-quote","reservationId":"res-1","reason":"  Guest asked  ","items":[{"typeId":"t1"}]}"#,
            None,
        )
        .expect("quote shape");
        assert_eq!(command.action, "change-quote");
        assert_eq!(command.reason, "Guest asked");
        assert!(!command.override_flag);
        assert_eq!(command.items.expect("items forwarded")[0]["typeId"], "t1");
        assert_eq!(command.idempotency_key, "");
        assert!(command.proposal_token.is_none());
        let command = parse_staff_booking_change_command(
            br#"{"action":"cancel-confirm","reservationId":"res-1","reason":"Guest asked","override":true,"proposalToken":"tok"}"#,
            Some("k1"),
        )
        .expect("confirm shape");
        assert!(command.override_flag);
        assert_eq!(command.proposal_token.as_deref(), Some("tok"));
        assert_eq!(command.idempotency_key, "k1");
        for body in [
            br#"{"action":"change-quote","reservationId":"res-1","reason":"Guest asked","extra":1}"#.as_slice(),
            br#"{"action":"delete","reservationId":"res-1","reason":"Guest asked"}"#.as_slice(),
            br#"{"action":"change-quote","reservationId":"","reason":"Guest asked"}"#.as_slice(),
            br#"{"action":"change-quote","reservationId":"res-1","reason":"  ab  "}"#.as_slice(),
            br#"{"action":"change-quote","reservationId":"res-1","reason":"Guest asked","override":"yes"}"#.as_slice(),
            br#"{"action":"change-confirm","reservationId":"res-1","reason":"Guest asked"}"#.as_slice(),
            br#"{"action":"cancel-confirm","reservationId":"res-1","reason":"Guest asked","proposalToken":""}"#.as_slice(),
        ] {
            assert_eq!(
                parse_staff_booking_change_command(body, None)
                    .expect_err("malformed staff booking change")
                    .code,
                "PMS_STAFF_BOOKING_CHANGE_INVALID",
                "{body:?}"
            );
        }
        let long = format!(
            r#"{{"action":"change-quote","reservationId":"{}","reason":"Guest asked"}}"#,
            "x".repeat(129)
        );
        assert_eq!(
            parse_staff_booking_change_command(long.as_bytes(), None)
                .expect_err("oversized reservation")
                .code,
            "PMS_STAFF_BOOKING_CHANGE_INVALID"
        );
    }

    #[test]
    fn create_stripe_payment_parser_mirrors_input_schema() {
        let command = parse_create_stripe_payment_command(
            br#"{"propertyId":"prop-1","folioId":"guest-1","kind":"deposit","amountMinor":500}"#,
            Some("key-1"),
        )
        .expect("legacy folio spelling canonicalized");
        assert_eq!(command.guest_account_id, "guest-1");
        assert_eq!(command.payer_email, "");
        assert_eq!(command.amount_minor, 500);
        let input = crate::domain::stripe_payment::CounterCreateInput::from(command);
        assert_eq!(input.property_id, "prop-1");
        assert_eq!(input.guest_account_id, "guest-1");
        assert_eq!(input.kind, "deposit");
        assert_eq!(input.amount_minor, 500);
        assert_eq!(input.payer_email, "");
        let command = parse_create_stripe_payment_command(
            br#"{"propertyId":"prop-1","folio_id":"guest-2","kind":"receipt","amountMinor":700}"#,
            Some("key-1"),
        )
        .expect("snake folio spelling canonicalized");
        assert_eq!(command.guest_account_id, "guest-2");
        let command = parse_create_stripe_payment_command(
            br#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":99999999999,"payerEmail":"a@b.co"}"#,
            Some("key-1"),
        )
        .expect("money ceiling accepted");
        assert_eq!(command.payer_email, "a@b.co");
        for (body, key) in [
            (br#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":500}"#.as_slice(), None),
            (br#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":500}"#.as_slice(), Some("")),
            (br#"{"propertyId":"prop-1","guestAccountId":"guest-1","folioId":"guest-2","kind":"receipt","amountMinor":500}"#.as_slice(), Some("k")),
            (br#"{"propertyId":"prop-1","kind":"receipt","amountMinor":500}"#.as_slice(), Some("k")),
            (br#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"charge","amountMinor":500}"#.as_slice(), Some("k")),
            (br#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":0}"#.as_slice(), Some("k")),
            (br#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":100000000000}"#.as_slice(), Some("k")),
            (br#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":500,"payerEmail":"a b@c.co"}"#.as_slice(), Some("k")),
        ] {
            let error = parse_create_stripe_payment_command(body, key)
                .expect_err("malformed stripe payment creation");
            if key.is_none_or(|value| value.is_empty()) {
                assert_eq!(error.code, "IDEMPOTENCY_KEY_REQUIRED", "{body:?}");
            } else {
                assert_eq!(error.code, "PMS_STRIPE_PAYMENT_REQUEST_INVALID", "{body:?}");
            }
        }
    }

    #[test]
    fn stripe_refund_parser_mirrors_route_dispatch() {
        let command = parse_stripe_refund_command(
            br#"{"action":"request","id":"pay-1","amountMinor":100,"reason":"  Guest asked  "}"#,
        )
        .expect("request shape");
        assert_eq!(command.action, "request");
        assert_eq!(command.amount_minor, Some(100));
        assert_eq!(command.reason, "Guest asked");
        let command = parse_stripe_refund_command(br#"{"action":"approve","id":"pay-1"}"#)
            .expect("approve shape");
        assert_eq!(command.amount_minor, None);
        let command = parse_stripe_refund_command(
            br#"{"action":"recover","id":"pay-1","reason":7,"payerEmail":"a@b.co"}"#,
        )
        .expect("recover collapses non-string reason");
        assert_eq!(command.reason, "");
        assert_eq!(command.payer_email.as_deref(), Some("a@b.co"));
        let command = parse_stripe_refund_command(br#"{"action":"finance"}"#)
            .expect("finance list needs no payment id");
        assert_eq!(command.action, "finance");
        assert_eq!(command.payment_id, "");
        assert_eq!(command.amount_minor, None);
        assert_eq!(command.reason, "");
        assert_eq!(command.payer_email, None);
        let command = parse_stripe_refund_command(
            br#"{"action":"finance","id":"pay-1","amountMinor":100}"#,
        )
        .expect("finance ignores payment fields");
        assert_eq!(command.action, "finance");
        assert_eq!(command.payment_id, "");
        for (body, code) in [
            (
                br#"{"action":"request","amountMinor":100,"reason":"Guest asked"}"#.as_slice(),
                "PMS_REFUND_ID_REQUIRED",
            ),
            (
                br#"{"action":"request","id":7,"amountMinor":100,"reason":"Guest asked"}"#
                    .as_slice(),
                "PMS_REFUND_ID_REQUIRED",
            ),
            (br#"[]"#.as_slice(), "PMS_REFUND_ID_REQUIRED"),
            (br#"{"id":"pay-1"}"#.as_slice(), "PMS_REFUND_ACTION"),
            (
                br#"{"action":"settle","id":"pay-1"}"#.as_slice(),
                "PMS_REFUND_ACTION",
            ),
            (
                br#"{"action":"request","id":"pay-1","amountMinor":0,"reason":"Guest asked"}"#
                    .as_slice(),
                "PMS_STRIPE_REFUND_INVALID",
            ),
            (
                br#"{"action":"request","id":"pay-1","amountMinor":100,"reason":" ab "}"#
                    .as_slice(),
                "PMS_STRIPE_REFUND_INVALID",
            ),
            (
                br#"{"action":"recover","id":"pay-1","payerEmail":7}"#.as_slice(),
                "PMS_STRIPE_REFUND_INVALID",
            ),
        ] {
            assert_eq!(
                parse_stripe_refund_command(body)
                    .expect_err("malformed stripe refund")
                    .code,
                code,
                "{body:?}"
            );
        }
    }

    /// Backend that echoes the validated staff fields, so handler tests
    /// pin exactly what ingress forwards.
    struct StaffEchoBackend;

    impl super::PmsHttpBackend for StaffEchoBackend {
        fn read<'a>(
            &'a self,
            _request: super::PmsHttpReadRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            Box::pin(async {
                Err(super::BusinessError::new(
                    super::FailureKind::Unavailable,
                    "TEST_READ_ONLY",
                    "read not used",
                ))
            })
        }

        fn staff_booking_search<'a>(
            &'a self,
            request: super::PmsHttpStaffBookingSearchRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            let data = serde_json::json!({
                "action": request.action,
                "propertyId": request.property_id,
                "input": request.input,
            });
            Box::pin(async move {
                Ok(super::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn staff_booking_change<'a>(
            &'a self,
            request: super::PmsHttpStaffBookingChangeRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            let data = serde_json::json!({
                "action": request.action,
                "reservationId": request.reservation_id,
                "reason": request.reason,
                "idempotencyKey": request.idempotency_key,
            });
            Box::pin(async move {
                Ok(super::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn create_stripe_payment<'a>(
            &'a self,
            request: super::PmsHttpCreateStripePaymentRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            let data = serde_json::json!({
                "propertyId": request.property_id,
                "guestAccountId": request.guest_account_id,
                "kind": request.kind,
                "amountMinor": request.amount_minor,
                "idempotencyKey": request.idempotency_key,
            });
            Box::pin(async move {
                Ok(super::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn stripe_refund<'a>(
            &'a self,
            request: super::PmsHttpStripeRefundRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            let data = serde_json::json!({
                "action": request.action,
                "id": request.payment_id,
            });
            Box::pin(async move {
                Ok(super::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn public_catalog<'a>(
            &'a self,
            request: super::PmsHttpPublicCatalogRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            let data = serde_json::json!([{
                "id": "hotel-1",
                "holdingSlug": request.holding_slug,
            }]);
            Box::pin(async move {
                Ok(super::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn public_document<'a>(
            &'a self,
            request: super::PmsHttpPublicDocumentRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            let data = serde_json::json!({
                "holdingSlug": request.holding_slug,
                "token": request.token,
                "documentId": request.document_id,
            });
            Box::pin(async move {
                Ok(super::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn public_recover<'a>(
            &'a self,
            request: super::PmsHttpPublicRecoverRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            let data = serde_json::json!({
                "holdingSlug": request.holding_slug,
                "number": request.number,
                "email": request.email,
            });
            Box::pin(async move {
                Ok(super::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn public_manage<'a>(
            &'a self,
            request: super::PmsHttpPublicManageRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            let data = serde_json::json!({
                "holdingSlug": request.holding_slug,
                "token": request.token,
            });
            Box::pin(async move {
                Ok(super::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }
    }

    fn staff_state() -> std::sync::Arc<super::PmsHttpState> {
        std::sync::Arc::new(super::PmsHttpState {
            targets: std::collections::BTreeMap::from([(
                ("acme.example".to_owned(), "acme".to_owned()),
                super::PmsHttpTarget {
                    host: "acme.example".to_owned(),
                    holding_slug: "acme".to_owned(),
                    origin: "https://acme.example".to_owned(),
                    backend: std::sync::Arc::new(StaffEchoBackend),
                },
            )]),
            plan_executor: None,
        })
    }

    fn staff_request(
        uri: &str,
        origin: Option<&str>,
        key: Option<&str>,
        body: &str,
    ) -> super::Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = super::Request::builder()
            .header(super::header::HOST, "acme.example")
            .header(super::header::CONTENT_TYPE, "application/json")
            .uri(uri);
        if let Some(origin) = origin {
            builder = builder.header(super::header::ORIGIN, origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn response_json(response: super::Response) -> (super::StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            16 * 1024,
        )
        .await
        .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn staff_router_builds_with_action_and_static_routes() {
        let router = super::pms_http_router(vec![super::PmsHttpTarget {
            host: "acme.example".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example".to_owned(),
            backend: std::sync::Arc::new(StaffEchoBackend),
        }]);
        assert!(router.is_ok());
    }

    #[tokio::test]
    async fn public_catalog_default_fails_closed() {
        use super::PmsHttpBackend as _;
        let backend = ReadOnlyBackend;
        let headers = super::HeaderMap::new();
        let error = backend
            .public_catalog(super::PmsHttpPublicCatalogRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
            })
            .await
            .expect_err("unimplemented catalog must fail closed");
        assert_eq!(error.code, "PMS_PUBLIC_CATALOG_UNAVAILABLE");
        assert_eq!(error.kind, super::FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn public_catalog_handler_empty_body_target_and_query() {
        // Empty-body GET reaches the backend; no Origin is required.
        let response = super::public_catalog_read(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/public-booking/catalog",
                None,
                None,
                "",
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"][0]["id"], "hotel-1");
        assert_eq!(value["data"][0]["holdingSlug"], "acme");
        assert_eq!(value["context"], serde_json::json!({}));
        // Any query string is accepted and ignored (retained TS parity).
        let response = super::public_catalog_read(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/public-booking/catalog?ignored=1",
                None,
                None,
                "",
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"][0]["id"], "hotel-1");
        // A non-empty body is refused at ingress before the backend.
        let response = super::public_catalog_read(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/public-booking/catalog",
                None,
                None,
                "{}",
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "PMS_PUBLIC_CATALOG_REQUEST_INVALID");
        // Unknown Holding slug is the target 404.
        let response = super::public_catalog_read(
            super::State(staff_state()),
            super::Path("bogus".to_owned()),
            staff_request(
                "/api/v1/holdings/bogus/pms/public-booking/catalog",
                None,
                None,
                "",
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
    }

    #[test]
    fn public_manage_parser_empty_or_any_json_value() {
        assert!(parse_public_manage_command(b"").is_ok());
        assert!(parse_public_manage_command(br#"{}"#).is_ok());
        assert!(parse_public_manage_command(br#"{"ignored":1}"#).is_ok());
        assert_eq!(
            parse_public_manage_command(b"not json")
                .expect_err("malformed manage")
                .code,
            "PMS_PUBLIC_MANAGE_REQUEST_INVALID"
        );
    }

    #[tokio::test]
    async fn public_manage_default_fails_closed() {
        use super::PmsHttpBackend as _;
        let backend = ReadOnlyBackend;
        let headers = super::HeaderMap::new();
        let error = backend
            .public_manage(super::PmsHttpPublicManageRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
                token: "tok-1".to_owned(),
            })
            .await
            .expect_err("unimplemented manage must fail closed");
        assert_eq!(error.code, "PMS_PUBLIC_MANAGE_UNAVAILABLE");
        assert_eq!(error.kind, super::FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn public_manage_handler_origin_token_query_and_parser() {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let manage_request = |uri: &str, authorization: Option<&str>, body: &str, origin: bool| {
            let mut builder = super::Request::builder()
                .header(super::header::HOST, "acme.example")
                .header(super::header::CONTENT_TYPE, "application/json")
                .uri(uri.to_owned());
            if origin {
                builder = builder.header(super::header::ORIGIN, "https://acme.example");
            }
            if let Some(authorization) = authorization {
                builder = builder.header(super::header::AUTHORIZATION, authorization);
            }
            builder.body(Body::from(body.to_owned())).unwrap()
        };
        // Exact Origin plus the presented Bearer token reach the backend.
        let response = super::public_manage_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            manage_request(
                "/api/v1/holdings/acme/pms/public-booking/manage",
                Some("Bearer tok-1"),
                "{}",
                true,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["holdingSlug"], "acme");
        assert_eq!(value["data"]["token"], "tok-1");
        assert_eq!(value["context"], serde_json::json!({}));
        // Missing Origin is refused before the backend.
        let response = super::public_manage_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            manage_request(
                "/api/v1/holdings/acme/pms/public-booking/manage",
                Some("Bearer tok-1"),
                "{}",
                false,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        // A query string is refused by the handler.
        let response = super::public_manage_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            manage_request(
                "/api/v1/holdings/acme/pms/public-booking/manage?ignored=1",
                Some("Bearer tok-1"),
                "{}",
                true,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "PMS_PUBLIC_MANAGE_REQUEST_INVALID");
        // A non-JSON body is refused by the parser.
        let response = super::public_manage_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            manage_request(
                "/api/v1/holdings/acme/pms/public-booking/manage",
                Some("Bearer tok-1"),
                "not json",
                true,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "PMS_PUBLIC_MANAGE_REQUEST_INVALID");
        // Unknown Holding slug is the target 404.
        let response = super::public_manage_command(
            super::State(staff_state()),
            super::Path("bogus".to_owned()),
            manage_request(
                "/api/v1/holdings/bogus/pms/public-booking/manage",
                Some("Bearer tok-1"),
                "{}",
                true,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
    }

    #[test]
    fn public_document_parser_strict_id() {
        assert_eq!(
            parse_public_document_command(br#"{"id":"doc-1"}"#).expect("bounded document id"),
            "doc-1"
        );
        for body in [
            br#"{"extra":1}"#.as_slice(),
            br#"{"id":""}"#.as_slice(),
            br#"{"id":7}"#.as_slice(),
            br#"{"id":"doc-1","extra":1}"#.as_slice(),
            br#"[]"#.as_slice(),
            b"".as_slice(),
        ] {
            assert_eq!(
                parse_public_document_command(body)
                    .expect_err("malformed public document")
                    .code,
                "PMS_PUBLIC_DOCUMENT_REQUEST_INVALID",
                "{body:?}"
            );
        }
        let oversized = format!(r#"{{"id":"{}"}}"#, "x".repeat(129));
        assert_eq!(
            parse_public_document_command(oversized.as_bytes())
                .expect_err("oversized document id")
                .code,
            "PMS_PUBLIC_DOCUMENT_REQUEST_INVALID"
        );
    }

    #[tokio::test]
    async fn public_document_default_fails_closed() {
        use super::PmsHttpBackend as _;
        let backend = ReadOnlyBackend;
        let headers = super::HeaderMap::new();
        let error = backend
            .public_document(super::PmsHttpPublicDocumentRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
                token: "tok-1".to_owned(),
                document_id: "doc-1".to_owned(),
            })
            .await
            .expect_err("unimplemented document must fail closed");
        assert_eq!(error.code, "PMS_PUBLIC_DOCUMENT_UNAVAILABLE");
        assert_eq!(error.kind, super::FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn public_document_handler_origin_token_and_parser() {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let document_request = |authorization: Option<&str>, body: &str| {
            let mut builder = super::Request::builder()
                .header(super::header::HOST, "acme.example")
                .header(super::header::CONTENT_TYPE, "application/json")
                .header(super::header::ORIGIN, "https://acme.example")
                .uri("/api/v1/holdings/acme/pms/public-booking/document");
            if let Some(authorization) = authorization {
                builder = builder.header(super::header::AUTHORIZATION, authorization);
            }
            builder.body(Body::from(body.to_owned())).unwrap()
        };
        // Exact Origin plus the presented Bearer token reach the backend.
        let response = super::public_document_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            document_request(Some("Bearer tok-1"), r#"{"id":"doc-1"}"#),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["holdingSlug"], "acme");
        assert_eq!(value["data"]["token"], "tok-1");
        assert_eq!(value["data"]["documentId"], "doc-1");
        assert_eq!(value["context"], serde_json::json!({}));
        // An oversized presented token collapses to empty at ingress.
        let response = super::public_document_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            document_request(
                Some(&format!("Bearer {}", "x".repeat(201))),
                r#"{"id":"doc-1"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["token"], "");
        // Missing Origin is refused before the backend.
        let response = super::public_document_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/public-booking/document",
                None,
                None,
                r#"{"id":"doc-1"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        // Extra keys are refused by the strict parser.
        let response = super::public_document_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            document_request(Some("Bearer tok-1"), r#"{"id":"doc-1","extra":1}"#),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value["error"]["code"],
            "PMS_PUBLIC_DOCUMENT_REQUEST_INVALID"
        );
        // Unknown Holding slug is the target 404.
        let response = super::public_document_command(
            super::State(staff_state()),
            super::Path("bogus".to_owned()),
            staff_request(
                "/api/v1/holdings/bogus/pms/public-booking/document",
                Some("https://acme.example"),
                None,
                r#"{"id":"doc-1"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
    }

    #[test]
    fn public_recover_parser_bounds_number_and_email() {
        let (number, email) =
            parse_public_recover_command(br#"{"number":" BK-1 ","email":" ADA@example.com "}"#)
                .expect("trimmed bounded credentials");
        assert_eq!(number, "BK-1");
        // Case is preserved at ingress; the owner lower-cases the match key.
        assert_eq!(email, "ADA@example.com");
        // Unknown fields are stripped by the retained non-strict schema.
        assert!(
            parse_public_recover_command(
                br#"{"number":"BK-1","email":"ada@example.com","extra":1}"#
            )
            .is_ok()
        );
        for body in [
            br#"[]"#.as_slice(),
            br#""x""#.as_slice(),
            br#"{}"#.as_slice(),
            br#"{"number":"BK-1"}"#.as_slice(),
            br#"{"email":"ada@example.com"}"#.as_slice(),
            br#"{"number":7,"email":"ada@example.com"}"#.as_slice(),
            br#"{"number":"BK-1","email":7}"#.as_slice(),
            br#"{"number":"","email":"ada@example.com"}"#.as_slice(),
            br#"{"number":"BK-1","email":""}"#.as_slice(),
            br#"{"number":"   ","email":"ada@example.com"}"#.as_slice(),
            br#"{"number":"BK-1","email":"  "}"#.as_slice(),
            b"".as_slice(),
        ] {
            assert_eq!(
                parse_public_recover_command(body)
                    .expect_err("malformed public recover")
                    .code,
                "PMS_PUBLIC_RECOVER_REQUEST_INVALID",
                "{body:?}"
            );
        }
        let oversized_number = format!(
            r#"{{"number":"{}","email":"ada@example.com"}}"#,
            "x".repeat(101)
        );
        assert_eq!(
            parse_public_recover_command(oversized_number.as_bytes())
                .expect_err("oversized number")
                .code,
            "PMS_PUBLIC_RECOVER_REQUEST_INVALID"
        );
        let oversized_email = format!(
            r#"{{"number":"BK-1","email":"{}@example.com"}}"#,
            "a".repeat(243)
        );
        assert_eq!(
            parse_public_recover_command(oversized_email.as_bytes())
                .expect_err("oversized email")
                .code,
            "PMS_PUBLIC_RECOVER_REQUEST_INVALID"
        );
    }

    #[tokio::test]
    async fn public_recover_default_fails_closed() {
        use super::PmsHttpBackend as _;
        let backend = ReadOnlyBackend;
        let headers = super::HeaderMap::new();
        let error = backend
            .public_recover(super::PmsHttpPublicRecoverRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
                number: "BK-1".to_owned(),
                email: "ada@example.com".to_owned(),
            })
            .await
            .expect_err("unimplemented recover must fail closed");
        assert_eq!(error.code, "PMS_PUBLIC_RECOVER_UNAVAILABLE");
        assert_eq!(error.kind, super::FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn public_recover_handler_origin_fields_and_parser() {
        // Exact Origin reaches the backend with the trimmed fields.
        let response = super::public_recover_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/public-booking/recover",
                Some("https://acme.example"),
                None,
                r#"{"number":" BK-1 ","email":" ADA@example.com "}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["holdingSlug"], "acme");
        assert_eq!(value["data"]["number"], "BK-1");
        assert_eq!(value["data"]["email"], "ADA@example.com");
        assert_eq!(value["context"], serde_json::json!({}));
        // Missing Origin is refused before the backend.
        let response = super::public_recover_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/public-booking/recover",
                None,
                None,
                r#"{"number":"BK-1","email":"ada@example.com"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        // A non-object body is refused by the parser.
        let response = super::public_recover_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/public-booking/recover",
                Some("https://acme.example"),
                None,
                "[]",
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "PMS_PUBLIC_RECOVER_REQUEST_INVALID");
        // Unknown Holding slug is the target 404.
        let response = super::public_recover_command(
            super::State(staff_state()),
            super::Path("bogus".to_owned()),
            staff_request(
                "/api/v1/holdings/bogus/pms/public-booking/recover",
                Some("https://acme.example"),
                None,
                r#"{"number":"BK-1","email":"ada@example.com"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn staff_search_handler_action_origin_and_envelope() {
        // Missing Origin is allowed by the retained `[action]` route.
        let response = super::staff_booking_search_command(
            super::State(staff_state()),
            super::Path(("acme".to_owned(), "availability".to_owned())),
            staff_request(
                "/api/v1/holdings/acme/pms/availability",
                None,
                None,
                r#"{"propertyId":"prop-1","input":{"arrival":"2026-01-01"}}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["action"], "availability");
        assert_eq!(value["data"]["propertyId"], "prop-1");
        // Unknown action is the retained 404, before body parsing.
        let response = super::staff_booking_search_command(
            super::State(staff_state()),
            super::Path(("acme".to_owned(), "bogus".to_owned())),
            staff_request(
                "/api/v1/holdings/acme/pms/bogus",
                Some("https://acme.example"),
                None,
                "{}",
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        // A present mismatched Origin is refused.
        let response = super::staff_booking_search_command(
            super::State(staff_state()),
            super::Path(("acme".to_owned(), "quote".to_owned())),
            staff_request(
                "/api/v1/holdings/acme/pms/quote",
                Some("https://attacker.example"),
                None,
                r#"{"propertyId":"prop-1","input":{}}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    }

    #[tokio::test]
    async fn staff_handlers_require_exact_origin_and_forward_fields() {
        // Booking-changes: missing Origin refused (exact-origin route).
        let response = super::staff_booking_change_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/booking-changes",
                None,
                None,
                r#"{"action":"change-quote","reservationId":"res-1","reason":"Guest asked"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        let response = super::staff_booking_change_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/booking-changes",
                Some("https://acme.example"),
                Some("key-1"),
                r#"{"action":"change-quote","reservationId":"res-1","reason":"Guest asked"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["action"], "change-quote");
        assert_eq!(value["data"]["idempotencyKey"], "key-1");
        // Stripe-payments create: the idempotency key is route-required.
        let response = super::create_stripe_payment_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-payments",
                Some("https://acme.example"),
                None,
                r#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":500}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
        let response = super::create_stripe_payment_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-payments",
                Some("https://acme.example"),
                Some("key-1"),
                r#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":500}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["amountMinor"], 500);
        // Stripe-refunds: missing id is checked before the action.
        let response = super::stripe_refund_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-refunds",
                Some("https://acme.example"),
                None,
                r#"{"action":"approve"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "PMS_REFUND_ID_REQUIRED");
        let response = super::stripe_refund_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-refunds",
                Some("https://acme.example"),
                None,
                r#"{"action":"approve","id":"pay-1"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["id"], "pay-1");
        let response = super::stripe_refund_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-refunds",
                Some("https://acme.example"),
                None,
                r#"{"action":"finance"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["action"], "finance");
        assert_eq!(value["data"]["id"], "");
    }

    fn staff_request_host(
        host: &str,
        uri: &str,
        origin: Option<&str>,
        key: Option<&str>,
        body: &str,
    ) -> super::Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = super::Request::builder()
            .header(super::header::HOST, host)
            .header(super::header::CONTENT_TYPE, "application/json")
            .uri(uri);
        if let Some(origin) = origin {
            builder = builder.header(super::header::ORIGIN, origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    /// Backend whose Stripe creation always surfaces the retained
    /// provider-mismatch conflict (the W61 application guard outcome).
    struct StripeMismatchBackend;

    impl super::PmsHttpBackend for StripeMismatchBackend {
        fn read<'a>(
            &'a self,
            _request: super::PmsHttpReadRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            Box::pin(async {
                Err(super::BusinessError::new(
                    super::FailureKind::Unavailable,
                    "TEST_READ_ONLY",
                    "read not used",
                ))
            })
        }

        fn create_stripe_payment<'a>(
            &'a self,
            _request: super::PmsHttpCreateStripePaymentRequest<'a>,
        ) -> super::PmsHttpFuture<'a, super::PmsHttpResponse> {
            Box::pin(async {
                Err(super::BusinessError::new(
                    super::FailureKind::Conflict,
                    "PMS_PROVIDER_PAYMENT_MISMATCH",
                    "Provider payment needs review",
                ))
            })
        }
    }

    #[tokio::test]
    async fn stripe_payment_http_gates_origin_idempotency_unknown_host() {
        let create_body = r#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":500}"#;
        // Missing Origin: the retained route exact-origin gate refuses.
        let response = super::create_stripe_payment_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-payments",
                None,
                Some("key-1"),
                create_body,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        // Mismatched Origin is refused on the create route.
        let response = super::create_stripe_payment_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-payments",
                Some("https://attacker.example"),
                Some("key-1"),
                create_body,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        // Missing Origin is refused on the refund route too.
        let response = super::stripe_refund_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-refunds",
                None,
                None,
                r#"{"action":"approve","id":"pay-1"}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        // Unknown registered Host: 404 before origin, key or body checks.
        let response = super::create_stripe_payment_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request_host(
                "other.example",
                "/api/v1/holdings/acme/pms/stripe-payments",
                Some("https://acme.example"),
                Some("key-1"),
                create_body,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        // Unknown Holding slug on a known Host: the same 404.
        let response = super::create_stripe_payment_command(
            super::State(staff_state()),
            super::Path("nope".to_owned()),
            staff_request(
                "/api/v1/holdings/nope/pms/stripe-payments",
                Some("https://acme.example"),
                Some("key-1"),
                create_body,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        // Idempotency fail: missing key is the retained 422.
        let response = super::create_stripe_payment_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-payments",
                Some("https://acme.example"),
                None,
                create_body,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
        // Success: validated fields reach the backend untouched.
        let response = super::create_stripe_payment_command(
            super::State(staff_state()),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-payments",
                Some("https://acme.example"),
                Some("key-1"),
                create_body,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::OK);
        assert_eq!(value["data"]["amountMinor"], 500);
        assert_eq!(value["data"]["idempotencyKey"], "key-1");
    }

    #[tokio::test]
    async fn stripe_payment_http_provider_mismatch_surfaces_conflict() {
        let state = std::sync::Arc::new(super::PmsHttpState {
            targets: std::collections::BTreeMap::from([(
                ("acme.example".to_owned(), "acme".to_owned()),
                super::PmsHttpTarget {
                    host: "acme.example".to_owned(),
                    holding_slug: "acme".to_owned(),
                    origin: "https://acme.example".to_owned(),
                    backend: std::sync::Arc::new(StripeMismatchBackend),
                },
            )]),
            plan_executor: None,
        });
        let response = super::create_stripe_payment_command(
            super::State(state),
            super::Path("acme".to_owned()),
            staff_request(
                "/api/v1/holdings/acme/pms/stripe-payments",
                Some("https://acme.example"),
                Some("key-1"),
                r#"{"propertyId":"prop-1","guestAccountId":"guest-1","kind":"receipt","amountMinor":500}"#,
            ),
        )
        .await;
        let (status, value) = response_json(response).await;
        assert_eq!(status, super::StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "PMS_PROVIDER_PAYMENT_MISMATCH");
    }

    #[tokio::test]
    async fn staff_and_stripe_defaults_fail_closed() {
        use super::PmsHttpBackend as _;
        let backend = ReadOnlyBackend;
        let headers = super::HeaderMap::new();
        let error = backend
            .staff_booking_search(super::PmsHttpStaffBookingSearchRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
                action: "quote",
                property_id: "prop-1".to_owned(),
                input: serde_json::json!({}),
            })
            .await
            .expect_err("unimplemented staff search must fail closed");
        assert_eq!(error.code, "PMS_STAFF_BOOKING_SEARCH_UNAVAILABLE");
        let error = backend
            .staff_booking_change(super::PmsHttpStaffBookingChangeRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
                action: "change-quote",
                reservation_id: "res-1".to_owned(),
                reason: "Guest asked".to_owned(),
                override_flag: false,
                items: None,
                proposal_token: None,
                idempotency_key: String::new(),
            })
            .await
            .expect_err("unimplemented staff change must fail closed");
        assert_eq!(error.code, "PMS_STAFF_BOOKING_CHANGE_UNAVAILABLE");
        let error = backend
            .create_stripe_payment(super::PmsHttpCreateStripePaymentRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
                property_id: "prop-1".to_owned(),
                guest_account_id: "guest-1".to_owned(),
                kind: "receipt".to_owned(),
                amount_minor: 500,
                payer_email: String::new(),
                idempotency_key: "key-1".to_owned(),
            })
            .await
            .expect_err("unimplemented stripe creation must fail closed");
        assert_eq!(error.code, "PMS_STRIPE_PAYMENT_UNAVAILABLE");
        let error = backend
            .stripe_refund(super::PmsHttpStripeRefundRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
                action: "approve",
                payment_id: "pay-1".to_owned(),
                amount_minor: None,
                reason: String::new(),
                payer_email: None,
            })
            .await
            .expect_err("unimplemented stripe refund must fail closed");
        assert_eq!(error.code, "PMS_STRIPE_REFUND_UNAVAILABLE");
        assert_eq!(error.kind, super::FailureKind::Unavailable);
    }
}

#[cfg(test)]
mod exact_tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;

    struct ExactEchoBackend;

    impl PmsHttpBackend for ExactEchoBackend {
        fn read<'a>(
            &'a self,
            request: PmsHttpReadRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            let data = serde_json::json!({
                "handler": "read",
                "section": request.selection.section.as_str(),
                "status": request.selection.status,
                "selectedId": request.selection.selected_id,
            });
            Box::pin(async move {
                Ok(PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn front_desk<'a>(
            &'a self,
            request: PmsHttpFrontDeskRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            let data = serde_json::json!({
                "handler": "front_desk",
                "status": request.selection.status,
                "selectedId": request.selection.selected_id,
            });
            Box::pin(async move {
                Ok(PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }

        fn workspace<'a>(
            &'a self,
            _request: PmsHttpWorkspaceRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            Box::pin(async {
                Ok(PmsHttpResponse {
                    data: serde_json::json!({"handler": "workspace"}),
                    context: serde_json::json!({}),
                })
            })
        }

        fn workspace_command<'a>(
            &'a self,
            request: PmsHttpWorkspaceCommandRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            let data = serde_json::json!({
                "handler": "workspace_command",
                "operation": request.operation,
            });
            Box::pin(async move {
                Ok(PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }
    }

    fn exact_state() -> Arc<PmsHttpState> {
        Arc::new(PmsHttpState {
            targets: BTreeMap::from([(
                ("acme.example".to_owned(), "acme".to_owned()),
                PmsHttpTarget {
                    host: "acme.example".to_owned(),
                    holding_slug: "acme".to_owned(),
                    origin: "https://acme.example".to_owned(),
                    backend: Arc::new(ExactEchoBackend),
                },
            )]),
            plan_executor: None,
        })
    }

    fn exact_request(uri: &str, body: &str) -> Request {
        Request::builder()
            .method(if body.is_empty() { "GET" } else { "POST" })
            .header(header::HOST, "acme.example")
            .header(header::ORIGIN, "https://acme.example")
            .header(header::CONTENT_TYPE, "application/json")
            .header("idempotency-key", "key-1")
            .uri(uri)
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    async fn json(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn exact_get_dispatches_native_list_views() {
        let response = read_workspace(
            State(exact_state()),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms?view=list&section=rooms&record=r1&status=dirty",
                "",
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["handler"], "read");
        assert_eq!(value["data"]["section"], "rooms");
        assert_eq!(value["data"]["selectedId"], "r1");
        assert_eq!(value["data"]["status"], "dirty");

        let response = read_workspace(
            State(exact_state()),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms?view=list&section=housekeeping",
                "",
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["section"], "housekeeping");

        let response = read_workspace(
            State(exact_state()),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms?view=list&section=front-desk&queue=arrivals&guestAccount=g1",
                "",
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["handler"], "front_desk");
        assert_eq!(value["data"]["status"], "arrivals");
        assert_eq!(value["data"]["selectedId"], "g1");

        let response = read_workspace(
            State(exact_state()),
            Path("acme".to_owned()),
            exact_request("/api/v1/holdings/acme/pms", ""),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["handler"], "workspace");
    }

    #[tokio::test]
    async fn exact_post_rejects_retained_rejections_and_forwards_native() {
        for (operation, status, code) in [
            (
                "charge.import_pos",
                StatusCode::FORBIDDEN,
                "PMS_INTERNAL_COMMAND",
            ),
            ("night.step", StatusCode::FORBIDDEN, "PMS_WORKER_ONLY"),
            (
                "charge.reverse",
                StatusCode::CONFLICT,
                "PMS_CORRECTION_REQUEST_REQUIRED",
            ),
        ] {
            let body = format!(r#"{{"operation":"{operation}","input":{{}}}}"#);
            let response = workspace_command(
                State(exact_state()),
                Path("acme".to_owned()),
                exact_request("/api/v1/holdings/acme/pms", &body),
            )
            .await;
            let (actual, value) = json(response).await;
            assert_eq!(actual, status, "{operation}");
            assert_eq!(value["error"]["code"], code, "{operation}");
        }

        for operation in ["reservation.create", "night.start"] {
            let body = format!(r#"{{"operation":"{operation}","input":{{}}}}"#);
            let response = workspace_command(
                State(exact_state()),
                Path("acme".to_owned()),
                exact_request("/api/v1/holdings/acme/pms", &body),
            )
            .await;
            let (status, value) = json(response).await;
            assert_eq!(status, StatusCode::OK, "{operation}");
            assert_eq!(value["data"]["handler"], "workspace_command");
            assert_eq!(value["data"]["operation"], operation);
        }
    }

    #[tokio::test]
    async fn exact_post_missing_key_is_retained_422() {
        let request = Request::builder()
            .method("POST")
            .header(header::HOST, "acme.example")
            .header(header::ORIGIN, "https://acme.example")
            .header(header::CONTENT_TYPE, "application/json")
            .uri("/api/v1/holdings/acme/pms")
            .body(Body::from(r#"{"operation":"night.start","input":{}}"#))
            .unwrap();
        let response =
            workspace_command(State(exact_state()), Path("acme".to_owned()), request).await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    }

    #[test]
    fn exact_list_kind_mirrors_retained_condition() {
        assert_eq!(
            exact_list_kind(Some("view=list&section=rooms")),
            Some(ExactListKind::Rooms)
        );
        assert_eq!(
            exact_list_kind(Some("section=front-desk&view=list")),
            Some(ExactListKind::FrontDesk)
        );
        assert_eq!(exact_list_kind(Some("view=list&section=guests")), None);
        assert_eq!(exact_list_kind(Some("view=complete&section=rooms")), None);
        assert_eq!(
            exact_list_kind(Some("view=list&view=list&section=rooms")),
            None
        );
        assert_eq!(exact_list_kind(None), None);
    }

    struct PlanProbeExecutor {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        deny: bool,
    }

    impl PmsPlanExecutePort for PlanProbeExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: PmsPlanExecuteRequest<'a>,
        ) -> PmsPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    request.lock,
                    serde_json::Value::Array(request.values.to_vec())
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                if request.sql.starts_with("SELECT") || request.lock {
                    Ok(serde_json::json!({"rows": [{"id": "row-1"}]}))
                } else {
                    Ok(serde_json::json!({"affected": 1}))
                }
            })
        }
    }

    fn plan_state(
        executor: Option<Arc<dyn PmsPlanExecutePort>>,
    ) -> Arc<PmsHttpState> {
        Arc::new(PmsHttpState {
            targets: BTreeMap::from([(
                ("acme.example".to_owned(), "acme".to_owned()),
                PmsHttpTarget {
                    host: "acme.example".to_owned(),
                    holding_slug: "acme".to_owned(),
                    origin: "https://acme.example".to_owned(),
                    backend: Arc::new(ExactEchoBackend),
                },
            )]),
            plan_executor: executor,
        })
    }

    #[tokio::test]
    async fn plan_read_executes_read_write_and_guard_with_full_payload() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn PmsPlanExecutePort> = Arc::new(PlanProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = plan_state(Some(executor));
        let response = plan_read(
            State(state.clone()),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms/command-plan",
                r#"{"kind":"pms_rd_booking_payment_refunds","values":[]}"#,
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["rows"][0]["id"], "row-1");
        assert!(value["data"]["statements"][0]["sql"]
            .as_str()
            .is_some_and(|sql| sql.starts_with("SELECT")));
        let response = plan_read(
            State(state.clone()),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms/command-plan",
                r#"{"kind":"pms_wr_attachment_version_step_guest","values":[123,"guest-1",2]}"#,
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["affected"], 1);
        assert_eq!(
            value["data"]["statements"][0]["values"],
            serde_json::json!([123, "guest-1", 2])
        );
        let response = plan_read(
            State(state),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms/command-plan",
                r#"{"kind":"pms_guard_rollout_version","operation":"stay.check_in","values":["company-1","pms","1"]}"#,
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["affected"], 1);
        assert!(value["data"]["statements"][0]["sql"]
            .as_str()
            .is_some_and(|sql| sql.starts_with("INSERT INTO command_assertions")));
        assert_eq!(
            value["data"]["statements"][0]["values"],
            serde_json::json!(["key-1", "stay.check_in", "company-1", "pms", "1"])
        );
        assert_eq!(seen.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn plan_lock_executes_and_preserves_not_found_and_denial() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn PmsPlanExecutePort> = Arc::new(PlanProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = plan_state(Some(executor));
        let response = plan_lock(
            State(state.clone()),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms/lock-plan",
                r#"{"kind":"pms_lock_property_id","values":["prop-1"]}"#,
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["rows"][0]["id"], "row-1");
        assert_eq!(
            value["data"]["statements"][0]["sql"],
            "SELECT id FROM pms_properties WHERE id=? FOR UPDATE"
        );
        assert!(seen.lock().unwrap()[0].contains("|true|"));
        let response = plan_read(
            State(state.clone()),
            Path("unknown".to_owned()),
            exact_request(
                "/api/v1/holdings/unknown/pms/command-plan",
                r#"{"kind":"pms_rd_booking_payment_refunds","values":[]}"#,
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        let response = plan_read(
            State(state),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms/command-plan",
                r#"{"kind":"bogus.read","values":[]}"#,
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
        assert_eq!(value["error"]["code"], "PMS_BOARD_REQUEST_INVALID");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let denying: Arc<dyn PmsPlanExecutePort> = Arc::new(PlanProbeExecutor {
            seen: seen.clone(),
            deny: true,
        });
        let response = plan_read(
            State(plan_state(Some(denying))),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms/command-plan",
                r#"{"kind":"pms_rd_booking_payment_refunds","values":[]}"#,
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(value["error"]["code"], "PLAN_DENIED");
    }

    #[tokio::test]
    async fn plan_read_without_executor_keeps_statement_payload_only() {
        let response = plan_read(
            State(plan_state(None)),
            Path("acme".to_owned()),
            exact_request(
                "/api/v1/holdings/acme/pms/command-plan",
                r#"{"kind":"pms_rd_booking_payment_refunds","values":[]}"#,
            ),
        )
        .await;
        let (status, value) = json(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert!(value["data"].get("rows").is_none());
        assert!(value["data"]["statements"][0]["sql"].as_str().is_some());
    }

    #[test]
    fn text_bounds_count_unicode_scalars_not_bytes() {
        let body = format!(
            "{{\"kind\":\"{}\",\"values\":[]}}",
            "\u{00e9}".repeat(120)
        );
        assert!(plan_read_command(body.as_bytes()).is_ok());
        let body = format!(
            "{{\"kind\":\"{}\",\"values\":[]}}",
            "\u{1f600}".repeat(121)
        );
        assert!(plan_read_command(body.as_bytes()).is_err());
        let command = br#"{"operation":"night.start","input":{}}"#;
        assert!(parse_workspace_command(command, Some(&"\u{00e9}".repeat(200))).is_ok());
        assert!(parse_workspace_command(command, Some(&"\u{1f600}".repeat(201))).is_err());
        assert!(parse_workspace_command(
            command,
            Some(bearer_token_for_test().as_str())
        )
        .is_err());
    }

    fn bearer_token_for_test() -> String {
        "\u{00e9}".repeat(201)
    }
}
