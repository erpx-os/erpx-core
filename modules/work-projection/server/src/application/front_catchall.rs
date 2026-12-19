//! Front catch-all dispatch ported from the retained handler
//! `platform/workplace/src/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route.ts`.
//!
//! Branch order, guards and reply pins mirror that file exactly. Every
//! cross-owner leg (Front brand/role authority, the native session
//! preference transaction, POS/PMS/finance/collaboration/files data) sits
//! behind [`FrontCatchAllBackend`]; composition binds the real owner
//! stacks. Defaults fail closed: unconfigured legs answer 503 (or the
//! retained route's own native-required 503) and never fall back to SQL
//! here. `canonicalDestinationLinks` decoration is applied by the HTTP
//! adapter with `domain::destination_links`.

use crate::domain::front_app::{
    FrontAppKind, front_location_scope, front_operation_allowed, legacy_session_cookie,
};
use crate::domain::front_catchall::{
    FrontGetRoute, FrontPostRoute, canonical_guest_account, classify_get, classify_post,
    classify_put_upload, filter_room_charge_reversals, guest_account_operation, is_uuid,
    native_pos_command_required, parse_handover_version, parse_money_preference,
    parse_quick_access_change, parse_roles_input,
};
use crate::domain::front_quick_access::{front_action_ids, front_action_item_ids};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type FrontCatchAllFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Request header facts the retained handler reads. `origin_target` is the
/// registered public origin for the matched Host (adapter-supplied).
#[derive(Clone, Default, Debug, Eq, PartialEq)]
pub struct FrontHeaderFacts {
    pub host: Option<String>,
    pub origin: Option<String>,
    pub cookie: Option<String>,
    pub idempotency_key: Option<String>,
    pub front_company: Option<String>,
    pub front_location: Option<String>,
    pub handover_version: Option<String>,
    pub content_type: Option<String>,
}

/// One Front catch-all invocation, pre-parsed by the HTTP adapter.
#[derive(Clone, Debug)]
pub struct FrontCatchAllRequest {
    pub holding_slug: String,
    pub company_slug: String,
    pub app_raw: String,
    pub segments: Vec<String>,
    pub query: Vec<(String, String)>,
    pub headers: FrontHeaderFacts,
    pub origin_target: String,
    pub body: Vec<u8>,
}

impl FrontCatchAllRequest {
    /// First query value for `name` (`URLSearchParams.get` semantics).
    pub fn query_first(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Verified Front actor facts (`WorkContext` subset the handler reads).
#[derive(Clone, Debug, PartialEq)]
pub struct FrontActorFacts {
    pub user_id: String,
    pub session_id: String,
    pub holding_id: String,
    pub holding_slug: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: Option<String>,
    pub role: String,
    pub authority: Value,
    pub iam: Value,
}

impl FrontActorFacts {
    /// The `actorScope` JSON the quick-access relay compares across the
    /// bounded body read (`FRONT_CONTEXT_CHANGED` guard).
    pub fn scope_key(&self) -> String {
        serde_json::json!({
            "userId": self.user_id,
            "companyId": self.company_id,
            "branchId": self.branch_id,
            "departmentId": self.department_id,
            "assignmentId": self.assignment_id,
            "role": self.role,
            "authority": self.authority,
            "iam": self.iam,
        })
        .to_string()
    }
}

/// Front company brand facts (`frontCompanyBrand` subset the route reads).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontBrandFacts {
    pub company_id: String,
}

/// One selectable Front assignment (`frontRoleState` options subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontRoleOptionFact {
    pub id: String,
    pub version: Option<i64>,
}

/// `frontRoleState`/`ensureFrontRole` result subset the route replies with.
/// The raw stored selection (`selection_assignment_*`) is what the
/// retained GET roles reply pins, even when it no longer matches an
/// offered option; `selected_assignment_*` is the matched, unexpired
/// selection (`state.selected`) behind the reply's `valid` flag.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontRoleStateFacts {
    pub access_user_id: String,
    pub access_session_id: String,
    pub access_expires_at: Option<i64>,
    pub options: Vec<FrontRoleOptionFact>,
    pub selection_revision: Option<i64>,
    pub selection_assignment_id: Option<String>,
    pub selection_assignment_version: Option<i64>,
    pub selected_assignment_id: Option<String>,
    pub selected_assignment_version: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontEnsureRoleRequest<'a> {
    pub holding_slug: &'a str,
    pub company_id: &'a str,
    pub app: FrontAppKind,
    pub location: &'a str,
    pub headers: &'a FrontHeaderFacts,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontWorkContextRequest<'a> {
    pub holding_slug: &'a str,
    pub location_path: &'a str,
    pub headers: &'a FrontHeaderFacts,
}

/// Current Account session facts (`currentSession` subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontSessionFacts {
    pub user_id: String,
    pub session_id: String,
}

/// One validated quick-access change (route schema + command key).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontPreferenceChange {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub request_key: String,
}

/// Native session-preference scope + optional change, exactly as the
/// retained relay (`frontCompanyQuickAccessRequest`) posts it: host and
/// origin come from the verified session request headers, `audience` is
/// the Host SSO audience (composition resolves it).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontPreferenceFacts {
    pub user_id: String,
    pub session_id: String,
    pub host: Option<String>,
    pub origin: Option<String>,
    pub audience: Option<String>,
    pub surface: String,
    pub context_key: String,
    pub available_ids: Vec<String>,
    pub change: Option<FrontPreferenceChange>,
}

/// Validated `{pinnedIds, version}` preference reply.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontPreferenceReply {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

impl FrontPreferenceReply {
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "pinnedIds": self.pinned_ids,
            "version": self.version,
        })
    }
}

/// Raw reply for attachment/content/image legs (status, headers, bytes
/// pass through untouched; the adapter adds the private cache header
/// only when the leg did not set one).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontRawReply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// PMS attachment delegation facts (`frontPmsAttachmentRequest` inputs).
#[derive(Clone, Debug)]
pub struct FrontAttachmentRequest<'a> {
    pub method: &'a str,
    pub actor: &'a FrontActorFacts,
    pub segments: &'a [String],
    pub query: &'a [(String, String)],
    pub headers: &'a FrontHeaderFacts,
    pub body: &'a [u8],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontSelectRoleRequest {
    pub holding_slug: String,
    pub session_id: String,
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub revision: i64,
    pub expires_at: i64,
    /// Request header facts the retained transport forwarded
    /// (`selectWorkRole` read the current request headers): the
    /// selection write re-verifies the presented session proof.
    pub headers: FrontHeaderFacts,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrontSelectRoleReply {
    pub revision: i64,
}

/// Handler result: JSON data (200, `{data}` envelope, canonical links
/// applied by the adapter) or a raw pass-through reply.
#[derive(Clone, Debug, PartialEq)]
pub enum FrontCatchAllResponse {
    Json(Value),
    Raw(FrontRawReply),
}

fn error(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn zod_message(message: &str) -> &'static str {
    const MESSAGES: &[&str] = &[
        "Invalid input: expected object, received undefined",
        "Invalid input: expected object, received null",
        "Invalid input: expected object, received boolean",
        "Invalid input: expected object, received number",
        "Invalid input: expected object, received string",
        "Invalid input: expected object, received array",
        "Invalid input: expected object, received object",
        "Invalid input: expected array, received undefined",
        "Invalid input: expected array, received null",
        "Invalid input: expected array, received boolean",
        "Invalid input: expected array, received number",
        "Invalid input: expected array, received string",
        "Invalid input: expected array, received array",
        "Invalid input: expected array, received object",
        "Invalid input: expected string, received undefined",
        "Invalid input: expected string, received null",
        "Invalid input: expected string, received boolean",
        "Invalid input: expected string, received number",
        "Invalid input: expected string, received string",
        "Invalid input: expected string, received array",
        "Invalid input: expected string, received object",
        "Invalid input: expected number, received undefined",
        "Invalid input: expected number, received null",
        "Invalid input: expected number, received boolean",
        "Invalid input: expected number, received number",
        "Invalid input: expected number, received string",
        "Invalid input: expected number, received array",
        "Invalid input: expected number, received object",
        "Invalid input: expected int, received number",
        "Too small: expected string to have >=1 characters",
        "Too big: expected string to have <=256 characters",
        "Too big: expected string to have <=128 characters",
        "Too big: expected array to have <=6 items",
        "Too small: expected number to be >=0",
    ];
    MESSAGES
        .iter()
        .find(|candidate| **candidate == message)
        .copied()
        .unwrap_or("Request validation failed.")
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    error(FailureKind::Unavailable, code, message)
}

fn authority_unavailable() -> BusinessError {
    unavailable(
        "FRONT_AUTHORITY_UNAVAILABLE",
        "The native Front authority is unavailable.",
    )
}

/// Composition-bound Front ports. Composition implements the brand/role
/// legs over the organization, work-projection and identity owners, the
/// preference leg over the native session-preference transaction, and
/// the data legs over the POS/PMS/finance/collaboration/files owners.
/// Error codes/messages from those owners surface verbatim.
pub trait FrontCatchAllBackend: Send + Sync {
    /// `frontCompanyBrand`: the company behind the slug pair, if any.
    fn brand<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Option<FrontBrandFacts>> {
        let _ = (holding_slug, company_slug, headers);
        Box::pin(async move { Ok(None) })
    }

    /// `ensureFrontRole` (auto-selects a first option when unselected).
    fn ensure_role_state<'a>(
        &'a self,
        request: FrontEnsureRoleRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
        let _ = request;
        Box::pin(async move { Err(authority_unavailable()) })
    }

    /// `frontRoleState` read-only (POST roles selection source).
    fn role_state<'a>(
        &'a self,
        request: FrontEnsureRoleRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
        let _ = request;
        Box::pin(async move { Err(authority_unavailable()) })
    }

    /// `requireWorkContext(scope)` for the resolved location path.
    fn work_context<'a>(
        &'a self,
        request: FrontWorkContextRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontActorFacts> {
        let _ = request;
        Box::pin(async move { Err(authority_unavailable()) })
    }

    /// `currentSession` for the quick-access relay.
    fn session<'a>(
        &'a self,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, FrontSessionFacts> {
        let _ = headers;
        Box::pin(async move { Err(authority_unavailable()) })
    }

    /// Native session-preference read/save (`nativeSessionPreference`).
    /// The port applies the confirmed-code refine and the preference
    /// transaction itself.
    fn preference<'a>(
        &'a self,
        facts: FrontPreferenceFacts,
    ) -> FrontCatchAllFuture<'a, FrontPreferenceReply> {
        let _ = facts;
        Box::pin(async move {
            Err(unavailable(
                "SESSION_PREFERENCE_UNAVAILABLE",
                "Personal preferences require their native session transaction.",
            ))
        })
    }

    /// `frontActionItems(app, actor, '')` ids. The default reads the
    /// actor `iam.permissions` membership; composition may override with
    /// the exact identity permission-catalogue predicate.
    fn front_action_ids_for_actor(
        &self,
        app: FrontAppKind,
        actor: &FrontActorFacts,
    ) -> Vec<String> {
        let permissions: Vec<String> = actor
            .iam
            .get("permissions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        front_action_item_ids(app, |permission| {
            permissions.iter().any(|held| held == permission)
        })
    }

    /// `roomChargeReversalQueue(actor, property)` rows (unfiltered).
    fn room_charge_reversals<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        property: Option<&'a str>,
    ) -> FrontCatchAllFuture<'a, Vec<Value>> {
        let _ = (actor, property);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_ROOM_CHARGES_UNAVAILABLE",
                "The native room-charge queue is unavailable.",
            ))
        })
    }

    /// `moneyContext(actor)` object (the route pins `canConfirmRate`).
    fn money_context<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, headers);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_MONEY_UNAVAILABLE",
                "The native money context is unavailable.",
            ))
        })
    }

    /// `saveCurrencyPreference(actor, {currency}, key)`; applies the
    /// known ISO 4217 refine (422 `INVALID_CURRENCY` verbatim).
    fn save_money_preference<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        currency: &'a str,
        key: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, currency, key, headers);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_MONEY_UNAVAILABLE",
                "The native money context is unavailable.",
            ))
        })
    }

    /// `frontTaxDocumentView(actor, invoiceId, app)`.
    fn front_tax_document<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        invoice_id: &'a str,
        app: FrontAppKind,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, invoice_id, app, headers);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_TAX_DOCUMENT_UNAVAILABLE",
                "The native tax document view is unavailable.",
            ))
        })
    }

    /// `frontPmsAttachmentRequest(request, actor, path)` full reply.
    fn pms_attachment<'a>(
        &'a self,
        request: FrontAttachmentRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontRawReply> {
        let _ = request;
        Box::pin(async move {
            Err(unavailable(
                "FRONT_ATTACHMENT_UNAVAILABLE",
                "The native Front file service is unavailable.",
            ))
        })
    }

    /// `pmsHomeRead(actor, segments, search)`.
    fn pms_home_read<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        segments: &'a [String],
        query: &'a [(String, String)],
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, segments, query);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_PMS_HOME_UNAVAILABLE",
                "The native Front home read is unavailable.",
            ))
        })
    }

    /// `pmsHomeWrite(actor, segments, body, key, version)`.
    fn pms_home_write<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        segments: &'a [String],
        body: Value,
        key: &'a str,
        handover_version: Option<i64>,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, segments, body, key, handover_version);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_PMS_HOME_UNAVAILABLE",
                "The native Front home write is unavailable.",
            ))
        })
    }

    /// `nativeSocialAvailable()` (collaboration native configuration).
    fn social_available(&self) -> bool {
        false
    }

    /// `nativeSaveDraft(request, holdingSlug, input, key)` → `{id, version}`.
    fn social_save_draft<'a>(
        &'a self,
        holding_slug: &'a str,
        input: Value,
        key: &'a str,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (holding_slug, input, key);
        Box::pin(async move {
            Err(unavailable(
                "NATIVE_COLLABORATION_UNAVAILABLE",
                "The native Collaboration service is unavailable.",
            ))
        })
    }

    /// `nativePublishDraft(request, holdingSlug, id, version, key)`.
    fn social_publish_draft<'a>(
        &'a self,
        holding_slug: &'a str,
        draft_id: &'a str,
        version: i64,
        key: &'a str,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (holding_slug, draft_id, version, key);
        Box::pin(async move {
            Err(unavailable(
                "NATIVE_COLLABORATION_UNAVAILABLE",
                "The native Collaboration service is unavailable.",
            ))
        })
    }

    /// `nativeCreateComment(request, holdingSlug, postId, input, key)`;
    /// the route passes `{body, parentCommentId, mentions}` from the JSON.
    fn social_create_comment<'a>(
        &'a self,
        holding_slug: &'a str,
        post_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (holding_slug, post_id, input, key);
        Box::pin(async move {
            Err(unavailable(
                "NATIVE_COLLABORATION_UNAVAILABLE",
                "The native Collaboration service is unavailable.",
            ))
        })
    }

    /// `nativePostAction(request, holdingSlug, postId, input, key)`.
    fn social_post_action<'a>(
        &'a self,
        holding_slug: &'a str,
        post_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (holding_slug, post_id, input, key);
        Box::pin(async move {
            Err(unavailable(
                "NATIVE_COLLABORATION_UNAVAILABLE",
                "The native Collaboration service is unavailable.",
            ))
        })
    }

    /// `nativePublishHandover(request, holdingSlug, input, key)`.
    fn social_publish_handover<'a>(
        &'a self,
        holding_slug: &'a str,
        input: Value,
        key: &'a str,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (holding_slug, input, key);
        Box::pin(async move {
            Err(unavailable(
                "NATIVE_COLLABORATION_UNAVAILABLE",
                "The native Collaboration service is unavailable.",
            ))
        })
    }

    /// `selectWorkRole(...)` for the POST roles branch.
    fn select_role<'a>(
        &'a self,
        request: FrontSelectRoleRequest,
    ) -> FrontCatchAllFuture<'a, FrontSelectRoleReply> {
        let _ = request;
        Box::pin(async move {
            Err(unavailable(
                "FRONT_ROLE_UNAVAILABLE",
                "The native Front role selection is unavailable.",
            ))
        })
    }

    /// `posProductImage(actor, id)` raw reply.
    fn pos_image<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        image_id: &'a str,
    ) -> FrontCatchAllFuture<'a, FrontRawReply> {
        let _ = (actor, image_id);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_POS_IMAGE_UNAVAILABLE",
                "The native POS image service is unavailable.",
            ))
        })
    }

    /// `pmsWorkspace(actor, property, dayControls, true, selection)`;
    /// the port derives the read selection from `query` as the retained
    /// `pmsReadSelectionFromSearch` did.
    fn pms_workspace<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        property: Option<&'a str>,
        day_controls: bool,
        query: &'a [(String, String)],
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, property, day_controls, query, headers);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_PMS_WORKSPACE_UNAVAILABLE",
                "The native PMS workspace is unavailable.",
            ))
        })
    }

    /// `posCommand(db, actor, operation, body, key)` for the PMS
    /// room-charge reversal decisions.
    fn pms_room_charge_command<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        operation: &'a str,
        body: Value,
        key: &'a str,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, operation, body, key);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_POS_COMMAND_UNAVAILABLE",
                "The native POS command service is unavailable.",
            ))
        })
    }

    /// `nativePosCashAvailable()` gate for native-required POS commands.
    fn pos_native_available(&self) -> bool {
        false
    }

    /// Native POS cash client command (`cash.create` and the closed set);
    /// `raw_body` is the exact request text, headers pass through.
    fn pos_native_command<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        operation: &'a str,
        key: &'a str,
        raw_body: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, operation, key, raw_body, headers);
        Box::pin(async move {
            Err(unavailable(
                "NATIVE_POS_COMMAND_REQUIRED",
                "This POS operation requires the native owner service.",
            ))
        })
    }

    /// Retained POS writer (`posCommand`) for non-native operations.
    fn pos_command<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        operation: &'a str,
        body: Value,
        key: &'a str,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, operation, body, key);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_POS_COMMAND_UNAVAILABLE",
                "The native POS command service is unavailable.",
            ))
        })
    }

    /// `staffBookingChange(db, actor, holdingSlug, body, key)`.
    fn booking_change<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        holding_slug: &'a str,
        body: Value,
        key: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, holding_slug, body, key, headers);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_BOOKING_CHANGE_UNAVAILABLE",
                "The native booking-change service is unavailable.",
            ))
        })
    }

    /// `pmsCommand(db, actor, canonicalBody, key)` (guest operations).
    fn pms_command<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        body: Value,
        key: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        let _ = (actor, body, key, headers);
        Box::pin(async move {
            Err(unavailable(
                "FRONT_PMS_COMMAND_UNAVAILABLE",
                "The native PMS command service is unavailable.",
            ))
        })
    }
}

const QUICK_ACCESS_BODY_LIMIT: usize = 8192;

fn not_found() -> BusinessError {
    error(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn front_not_found() -> BusinessError {
    error(
        FailureKind::NotFound,
        "FRONT_NOT_FOUND",
        "This Front app is unavailable.",
    )
}

fn internal_error() -> BusinessError {
    error(
        FailureKind::InvalidInput,
        "INTERNAL_ERROR",
        "The request could not be completed.",
    )
}

/// Retained `errorResponse` fallback for non-ApiError throws (JSON syntax
/// errors, canonicalization conflicts): 500 `INTERNAL_ERROR`.
fn json_or_internal(body: &[u8]) -> Result<Value, BusinessError> {
    serde_json::from_slice(body).map_err(|_| internal_error())
}

fn invalid_json() -> BusinessError {
    error(
        FailureKind::InvalidInput,
        "INVALID_JSON",
        "Use a JSON body.",
    )
}

/// Route `commandKey`: a present, non-empty Idempotency-Key header.
fn command_key(request: &FrontCatchAllRequest) -> Result<String, BusinessError> {
    match request.headers.idempotency_key.as_deref() {
        Some(key) if !key.is_empty() => Ok(key.to_owned()),
        _ => Err(error(
            FailureKind::InvalidInput,
            "IDEMPOTENCY_KEY_REQUIRED",
            "An Idempotency-Key is required.",
        )),
    }
}

/// Route `assertOrigin` (PUT/POST only): Origin must equal the registered
/// public origin for the matched Host.
fn assert_origin(request: &FrontCatchAllRequest) -> Result<(), BusinessError> {
    if request.headers.origin.as_deref() != Some(request.origin_target.as_str()) {
        return Err(error(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

async fn brand_or_404<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
) -> Result<FrontBrandFacts, BusinessError> {
    backend
        .brand(
            &request.holding_slug,
            &request.company_slug,
            &request.headers,
        )
        .await?
        .ok_or_else(front_not_found)
}

/// Route `frontActor`: brand, company-header and location-scope gates,
/// then `ensureFrontRole` + `requireWorkContext` behind the ports. A
/// `WORKSPACE_UNAVAILABLE` from either port becomes the Front 403.
async fn front_actor<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
    app: FrontAppKind,
) -> Result<FrontActorFacts, BusinessError> {
    let brand = brand_or_404(backend, request).await?;
    if let Some(requested) = request.headers.front_company.as_deref()
        && !requested.is_empty() && requested != request.company_slug {
            return Err(front_not_found());
        }
    // PMS attachment content may carry the location in `frontLocation`
    // (the route regex `/attachment-links/[^/]+/content$` on the pathname).
    let content_location = if app == FrontAppKind::Pms
        && request.segments.len() == 3
        && request.segments[0] == "attachment-links"
        && !request.segments[1].is_empty()
        && request.segments[2] == "content"
    {
        request.query_first("frontLocation").map(str::to_owned)
    } else {
        None
    };
    let location = front_location(request, content_location.as_deref());
    if front_location_scope(&request.holding_slug, &location).is_none() {
        return Err(error(
            FailureKind::NotFound,
            "FRONT_LOCATION_NOT_FOUND",
            "This Front location is unavailable.",
        ));
    }
    let authority_step = async {
        backend
            .ensure_role_state(FrontEnsureRoleRequest {
                holding_slug: &request.holding_slug,
                company_id: &brand.company_id,
                app,
                location: &location,
                headers: &request.headers,
            })
            .await?;
        backend
            .work_context(FrontWorkContextRequest {
                holding_slug: &request.holding_slug,
                location_path: &location,
                headers: &request.headers,
            })
            .await
    }
    .await;
    let actor = match authority_step {
        Ok(actor) => actor,
        Err(cause) if cause.code == "WORKSPACE_UNAVAILABLE" => {
            return Err(error(
                FailureKind::Forbidden,
                "FRONT_ACCESS_DENIED",
                "No active assignment can open this Front workspace.",
            ));
        }
        Err(cause) => return Err(cause),
    };
    if actor.company_id != brand.company_id {
        return Err(front_not_found());
    }
    Ok(actor)
}

/// `x-erpx-front-location` trimmed, else the content fallback, else
/// `holding` (route truthiness chain).
fn front_location(request: &FrontCatchAllRequest, content_location: Option<&str>) -> String {
    if let Some(header) = request.headers.front_location.as_deref() {
        let trimmed = header.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    if let Some(content) = content_location
        && !content.is_empty() {
            return content.to_owned();
        }
    "holding".to_owned()
}

/// Roles/quick-access GET location: header trimmed or `holding` (these
/// branches never use the attachment content fallback).
fn roles_location(request: &FrontCatchAllRequest) -> String {
    front_location(request, None)
}

fn preference_facts(
    request: &FrontCatchAllRequest,
    session: &FrontSessionFacts,
    surface: String,
    context_key: String,
    available_ids: Vec<String>,
    change: Option<FrontPreferenceChange>,
) -> FrontPreferenceFacts {
    FrontPreferenceFacts {
        user_id: session.user_id.clone(),
        session_id: session.session_id.clone(),
        host: request.headers.host.clone(),
        origin: request.headers.origin.clone(),
        audience: None,
        surface,
        context_key,
        available_ids,
        change,
    }
}

fn front_context_changed() -> BusinessError {
    error(
        FailureKind::Conflict,
        "FRONT_CONTEXT_CHANGED",
        "The original Front role or workspace changed. Reload before saving your shortcuts.",
    )
}

/// Bounded quick-access body (`boundedBody(request, 8192)`): over-limit is
/// the legal-body 413; a syntax error is the route's 422 `INVALID_JSON`;
/// schema failures are 422 `VALIDATION_FAILED` with the first Zod issue.
/// The command key is read after the schema, as in the retained route.
fn parse_quick_access_body(
    request: &FrontCatchAllRequest,
) -> Result<FrontPreferenceChange, BusinessError> {
    if request.body.len() > QUICK_ACCESS_BODY_LIMIT {
        return Err(error(
            FailureKind::InvalidInput,
            "BODY_TOO_LARGE",
            "Request exceeds 8 KB.",
        ));
    }
    let value: Value = serde_json::from_slice(&request.body).map_err(|_| invalid_json())?;
    let (pinned_ids, expected_version) = parse_quick_access_change(&value).map_err(|message| {
        error(
            FailureKind::InvalidInput,
            "VALIDATION_FAILED",
            zod_message(&message),
        )
    })?;
    let request_key = command_key(request)?;
    Ok(FrontPreferenceChange {
        pinned_ids,
        expected_version,
        request_key,
    })
}

/// Legacy-session picker read/save (`frontLegacyQuickAccessRequest`):
/// session only, company context key, unfiltered action ids.
async fn legacy_quick_access<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
    app: FrontAppKind,
    company_id: &str,
    change: Option<FrontPreferenceChange>,
) -> Result<FrontCatchAllResponse, BusinessError> {
    let session = backend.session(&request.headers).await?;
    let reply = backend
        .preference(preference_facts(
            request,
            &session,
            format!("front-{}", app.as_str()),
            company_id.to_owned(),
            front_action_ids(app),
            change,
        ))
        .await?;
    Ok(FrontCatchAllResponse::Json(reply.into_value()))
}

/// Company picker tail shared by GET (no refresh, no change) and POST
/// (bounded change parsed by the caller, actor refreshed after it). The
/// caller fetches the session at the retained relay's point — before the
/// body read and refresh on POST — so port error precedence matches.
async fn company_quick_access<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
    app: FrontAppKind,
    session: &FrontSessionFacts,
    initial_actor: &FrontActorFacts,
    refreshed_actor: &FrontActorFacts,
    change: Option<FrontPreferenceChange>,
) -> Result<FrontCatchAllResponse, BusinessError> {
    if refreshed_actor.user_id != session.user_id
        || refreshed_actor.scope_key() != initial_actor.scope_key()
    {
        return Err(front_context_changed());
    }
    let available_ids = backend.front_action_ids_for_actor(app, refreshed_actor);
    let reply = backend
        .preference(preference_facts(
            request,
            session,
            format!("front-{}", app.as_str()),
            refreshed_actor.company_id.clone(),
            available_ids,
            change,
        ))
        .await?;
    Ok(FrontCatchAllResponse::Json(reply.into_value()))
}

fn attachment_reply<'a, B>(
    backend: &'a B,
    request: &'a FrontCatchAllRequest,
    method: &'static str,
    actor: &'a FrontActorFacts,
) -> FrontCatchAllFuture<'a, FrontCatchAllResponse>
where
    B: FrontCatchAllBackend + ?Sized,
{
    Box::pin(async move {
        let raw = backend
            .pms_attachment(FrontAttachmentRequest {
                method,
                actor,
                segments: &request.segments,
                query: &request.query,
                headers: &request.headers,
                body: &request.body,
            })
            .await?;
        Ok(FrontCatchAllResponse::Raw(raw))
    })
}

/// Retained GET handler. No origin guard; unknown apps are a plain 404.
pub async fn handle_front_get<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
) -> Result<FrontCatchAllResponse, BusinessError> {
    let Some(app) = FrontAppKind::parse(&request.app_raw) else {
        return Err(not_found());
    };
    match classify_get(app, &request.segments) {
        FrontGetRoute::RoomChargeReversals => {
            let actor = front_actor(backend, request, app).await?;
            let rows = backend
                .room_charge_reversals(&actor, request.query_first("property"))
                .await?;
            Ok(FrontCatchAllResponse::Json(Value::Array(
                filter_room_charge_reversals(rows, app),
            )))
        }
        FrontGetRoute::Money => {
            let actor = front_actor(backend, request, app).await?;
            let mut context = backend.money_context(&actor, &request.headers).await?;
            let Some(map) = context.as_object_mut() else {
                return Err(internal_error());
            };
            map.insert("canConfirmRate".to_owned(), Value::Bool(false));
            Ok(FrontCatchAllResponse::Json(context))
        }
        FrontGetRoute::PmsAttachment => {
            let actor = front_actor(backend, request, app).await?;
            attachment_reply(backend, request, "GET", &actor).await
        }
        FrontGetRoute::TaxDocuments => {
            let actor = front_actor(backend, request, app).await?;
            // Retained GET parses the uuid with no Zod-to-422 conversion:
            // a bad value falls through to the 500 handler. Mirror that.
            let invoice_id = request.query_first("invoiceId").unwrap_or_default();
            if !is_uuid(invoice_id) {
                return Err(internal_error());
            }
            let data = backend
                .front_tax_document(&actor, invoice_id, app, &request.headers)
                .await?;
            Ok(FrontCatchAllResponse::Json(data))
        }
        FrontGetRoute::PmsHome => {
            let actor = front_actor(backend, request, app).await?;
            let data = backend
                .pms_home_read(&actor, &request.segments[1..], &request.query)
                .await?;
            Ok(FrontCatchAllResponse::Json(data))
        }
        FrontGetRoute::Roles => {
            let brand = brand_or_404(backend, request).await?;
            let location = roles_location(request);
            let state = backend
                .ensure_role_state(FrontEnsureRoleRequest {
                    holding_slug: &request.holding_slug,
                    company_id: &brand.company_id,
                    app,
                    location: &location,
                    headers: &request.headers,
                })
                .await?;
            Ok(FrontCatchAllResponse::Json(serde_json::json!({
                "valid": state.selected_assignment_id.is_some(),
                "userId": state.access_user_id,
                "revision": state.selection_revision.unwrap_or(0),
                "assignmentVersion": state.selection_assignment_version,
                "assignmentId": state.selection_assignment_id,
                "companyId": brand.company_id,
            })))
        }
        FrontGetRoute::QuickAccess => {
            let brand = brand_or_404(backend, request).await?;
            if legacy_session_cookie(request.headers.cookie.as_deref()) {
                return legacy_quick_access(backend, request, app, &brand.company_id, None).await;
            }
            let actor = front_actor(backend, request, app).await?;
            let session = backend.session(&request.headers).await?;
            company_quick_access(backend, request, app, &session, &actor, &actor, None).await
        }
        FrontGetRoute::PosImage => {
            let actor = front_actor(backend, request, app).await?;
            let raw = backend.pos_image(&actor, &request.segments[1]).await?;
            Ok(FrontCatchAllResponse::Raw(raw))
        }
        FrontGetRoute::ForbiddenPath => Err(error(
            FailureKind::Forbidden,
            "FRONT_ROUTE_FORBIDDEN",
            "This work belongs in ERPX administration.",
        )),
        FrontGetRoute::PosWorkspaceForbidden => {
            let _actor = front_actor(backend, request, app).await?;
            Err(error(
                FailureKind::Forbidden,
                "FRONT_ROUTE_FORBIDDEN",
                "This work belongs in ERPX administration.",
            ))
        }
        FrontGetRoute::PmsWorkspace => {
            let actor = front_actor(backend, request, app).await?;
            let data = backend
                .pms_workspace(
                    &actor,
                    request.query_first("property"),
                    request.query_first("dayControls") == Some("1"),
                    &request.query,
                    &request.headers,
                )
                .await?;
            Ok(FrontCatchAllResponse::Json(data))
        }
    }
}

fn front_command_forbidden() -> BusinessError {
    error(
        FailureKind::Forbidden,
        "FRONT_COMMAND_FORBIDDEN",
        "Configuration and approvals are handled in ERPX.",
    )
}

/// Retained POST handler. Origin is asserted before the app gate; the
/// social/home, roles and legacy quick-access branches run ahead of the
/// shared Front actor, exactly as in the retained file.
pub async fn handle_front_post<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
) -> Result<FrontCatchAllResponse, BusinessError> {
    assert_origin(request)?;
    let Some(app) = FrontAppKind::parse(&request.app_raw) else {
        return Err(not_found());
    };
    let legacy = legacy_session_cookie(request.headers.cookie.as_deref());
    match classify_post(app, &request.segments, legacy) {
        FrontPostRoute::PmsAttachment => {
            let actor = front_actor(backend, request, app).await?;
            attachment_reply(backend, request, "POST", &actor).await
        }
        FrontPostRoute::PmsHome => {
            let actor = front_actor(backend, request, app).await?;
            pms_home_post(backend, request, &actor).await
        }
        FrontPostRoute::Roles => roles_post(backend, request, app).await,
        FrontPostRoute::QuickAccessLegacy => {
            let brand = brand_or_404(backend, request).await?;
            let change = parse_quick_access_body(request)?;
            legacy_quick_access(backend, request, app, &brand.company_id, Some(change)).await
        }
        FrontPostRoute::MoneyBranch => {
            let actor = front_actor(backend, request, app).await?;
            if request.segments.len() != 2 || request.segments[1] != "preference" {
                return Err(error(
                    FailureKind::Forbidden,
                    "FRONT_COMMAND_FORBIDDEN",
                    "Currency administration is handled in ERPX.",
                ));
            }
            let value: Value = serde_json::from_slice(&request.body).map_err(|_| invalid_json())?;
            let currency = parse_money_preference(&value).map_err(|_| {
                error(
                    FailureKind::InvalidInput,
                    "INVALID_CURRENCY",
                    "Use a valid currency preference.",
                )
            })?;
            let key = command_key(request)?;
            let data = backend
                .save_money_preference(&actor, &currency, &key, &request.headers)
                .await?;
            Ok(FrontCatchAllResponse::Json(data))
        }
        FrontPostRoute::QuickAccess => {
            let initial_actor = front_actor(backend, request, app).await?;
            // Retained relay order: session first, then the bounded body,
            // then the refreshed Front actor.
            let session = backend.session(&request.headers).await?;
            let change = parse_quick_access_body(request)?;
            let refreshed_actor = front_actor(backend, request, app).await?;
            company_quick_access(
                backend,
                request,
                app,
                &session,
                &initial_actor,
                &refreshed_actor,
                Some(change),
            )
            .await
        }
        FrontPostRoute::PmsRoomChargeReversal { operation } => {
            let actor = front_actor(backend, request, app).await?;
            let body = json_or_internal(&request.body)?;
            let key = command_key(request)?;
            let data = backend
                .pms_room_charge_command(&actor, operation, body, &key)
                .await?;
            Ok(FrontCatchAllResponse::Json(data))
        }
        FrontPostRoute::PosBranch => {
            let actor = front_actor(backend, request, app).await?;
            if request.segments.len() != 2 {
                return Err(front_command_forbidden());
            }
            let operation = format!("{}.{}", request.segments[0], request.segments[1]);
            if !front_operation_allowed(app, &operation) {
                return Err(front_command_forbidden());
            }
            if native_pos_command_required(&operation) {
                if !backend.pos_native_available() {
                    return Err(unavailable(
                        "NATIVE_POS_COMMAND_REQUIRED",
                        "This POS operation requires the native owner service.",
                    ));
                }
                let key = command_key(request)?;
                let raw_body = String::from_utf8_lossy(&request.body).into_owned();
                let data = backend
                    .pos_native_command(&actor, &operation, &key, &raw_body, &request.headers)
                    .await?;
                return Ok(FrontCatchAllResponse::Json(data));
            }
            let body = json_or_internal(&request.body)?;
            let key = command_key(request)?;
            let data = backend.pos_command(&actor, &operation, body, &key).await?;
            Ok(FrontCatchAllResponse::Json(data))
        }
        FrontPostRoute::BookingChanges => {
            let actor = front_actor(backend, request, app).await?;
            let body = json_or_internal(&request.body)?;
            let key = command_key(request)?;
            let data = backend
                .booking_change(&actor, &request.holding_slug, body, &key, &request.headers)
                .await?;
            Ok(FrontCatchAllResponse::Json(data))
        }
        FrontPostRoute::GuestOperations => {
            let actor = front_actor(backend, request, app).await?;
            let raw_body = json_or_internal(&request.body)?;
            let body = canonical_guest_account(&raw_body).map_err(|_| internal_error())?;
            let operation = body
                .get("operation")
                .and_then(Value::as_str)
                .map(guest_account_operation)
                .unwrap_or_default();
            if !front_operation_allowed(app, &operation) {
                return Err(front_command_forbidden());
            }
            let key = command_key(request)?;
            let data = backend
                .pms_command(&actor, body, &key, &request.headers)
                .await?;
            Ok(FrontCatchAllResponse::Json(data))
        }
        FrontPostRoute::ForbiddenCommand => {
            let _actor = front_actor(backend, request, app).await?;
            Err(front_command_forbidden())
        }
    }
}

/// PMS home POST: native social when configured (publish / post actions /
/// handover), the unavailable-handover 503, then the retained home write
/// with its optional acknowledgement version header.
async fn pms_home_post<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
    actor: &FrontActorFacts,
) -> Result<FrontCatchAllResponse, BusinessError> {
    let social = &request.segments[1..];
    if backend.social_available() {
        let key = command_key(request)?;
        if social.len() == 1 && social[0] == "publish" {
            let input = json_or_internal(&request.body)?;
            let saved = backend
                .social_save_draft(&request.holding_slug, input, &key)
                .await?;
            let draft_id = saved
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(internal_error)?;
            let version = saved
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(internal_error)?;
            let publish_key = format!("{key}-publish");
            let data = backend
                .social_publish_draft(&request.holding_slug, draft_id, version, &publish_key)
                .await?;
            return Ok(FrontCatchAllResponse::Json(data));
        }
        if social.len() == 2 && social[0] == "posts" {
            let input = json_or_internal(&request.body)?;
            let data = if input.get("action").and_then(Value::as_str) == Some("comment") {
                backend
                    .social_create_comment(&request.holding_slug, &social[1], input, &key)
                    .await?
            } else {
                backend
                    .social_post_action(&request.holding_slug, &social[1], input, &key)
                    .await?
            };
            return Ok(FrontCatchAllResponse::Json(data));
        }
        if social.len() == 1 && social[0] == "handover" {
            let input = json_or_internal(&request.body)?;
            let data = backend
                .social_publish_handover(&request.holding_slug, input, &key)
                .await?;
            return Ok(FrontCatchAllResponse::Json(data));
        }
    }
    if social.len() == 1 && social[0] == "handover" {
        return Err(unavailable(
            "NATIVE_COLLABORATION_UNAVAILABLE",
            "The native Collaboration service is unavailable.",
        ));
    }
    let handover_version = if social.len() == 3
        && social[0] == "handover"
        && social[2] == "acknowledgement"
    {
        parse_handover_version(request.headers.handover_version.as_deref()).ok_or_else(|| {
            error(
                FailureKind::InvalidInput,
                "HANDOVER_VERSION_INVALID",
                "Provide the handover version shown on this page.",
            )
        })?
    } else {
        None
    };
    let body = json_or_internal(&request.body)?;
    let key = command_key(request)?;
    let data = backend
        .pms_home_write(actor, social, body, &key, handover_version)
        .await?;
    Ok(FrontCatchAllResponse::Json(data))
}

/// POST roles: pick one of the currently offered assignments.
async fn roles_post<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
    app: FrontAppKind,
) -> Result<FrontCatchAllResponse, BusinessError> {
    let brand = brand_or_404(backend, request).await?;
    let value = json_or_internal(&request.body)?;
    let (location, assignment_id, revision) = parse_roles_input(&value).map_err(|message| {
        error(
            FailureKind::InvalidInput,
            "VALIDATION_FAILED",
            zod_message(&message),
        )
    })?;
    let state = backend
        .role_state(FrontEnsureRoleRequest {
            holding_slug: &request.holding_slug,
            company_id: &brand.company_id,
            app,
            location: &location,
            headers: &request.headers,
        })
        .await?;
    let assignment = state
        .options
        .iter()
        .find(|option| option.id == assignment_id)
        .ok_or_else(|| {
            error(
                FailureKind::Forbidden,
                "ASSIGNMENT_UNAVAILABLE",
                "Choose an active Front role for this location.",
            )
        })?;
    let selected = backend
        .select_role(FrontSelectRoleRequest {
            holding_slug: request.holding_slug.clone(),
            session_id: state.access_session_id.clone(),
            user_id: state.access_user_id.clone(),
            company_id: brand.company_id.clone(),
            assignment_id: assignment.id.clone(),
            assignment_version: assignment.version.ok_or_else(internal_error)?,
            revision,
            expires_at: state.access_expires_at.ok_or_else(internal_error)?,
            headers: request.headers.clone(),
        })
        .await?;
    Ok(FrontCatchAllResponse::Json(serde_json::json!({
        "assignmentId": assignment.id,
        "revision": selected.revision,
    })))
}

/// Retained PUT handler: origin, then the PMS uploads gate (its own 404
/// message), then the Front actor and the attachment delegation.
pub async fn handle_front_put<B: FrontCatchAllBackend + ?Sized>(
    backend: &B,
    request: &FrontCatchAllRequest,
) -> Result<FrontCatchAllResponse, BusinessError> {
    assert_origin(request)?;
    if !classify_put_upload(&request.app_raw, &request.segments) {
        return Err(error(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Hotel upload not found.",
        ));
    }
    let actor = front_actor(backend, request, FrontAppKind::Pms).await?;
    attachment_reply(backend, request, "PUT", &actor).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        social: bool,
        pos_native: bool,
        actor_role: String,
        session_user: String,
    }

    fn actor(role: &str) -> FrontActorFacts {
        FrontActorFacts {
            user_id: "user-1".into(),
            session_id: "sess-1".into(),
            holding_id: "h-1".into(),
            holding_slug: "acme".into(),
            company_id: "co-1".into(),
            branch_id: None,
            department_id: None,
            assignment_id: Some("asg-1".into()),
            role: role.into(),
            authority: json!({"revision": 1}),
            iam: json!({"permissions": ["pms.read", "pos.read"]}),
        }
    }

    impl Fake {
        fn note(&self, call: &str) {
            self.calls.lock().expect("lock").push(call.to_owned());
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("lock").clone()
        }
    }

    impl FrontCatchAllBackend for Fake {
        fn brand<'a>(
            &'a self,
            _holding: &'a str,
            company: &'a str,
            _headers: &'a FrontHeaderFacts,
        ) -> FrontCatchAllFuture<'a, Option<FrontBrandFacts>> {
            self.note("brand");
            let found = (company == "beta").then(|| FrontBrandFacts {
                company_id: "co-1".into(),
            });
            Box::pin(async move { Ok(found) })
        }

        fn ensure_role_state<'a>(
            &'a self,
            _request: FrontEnsureRoleRequest<'a>,
        ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
            self.note("ensure_role");
            Box::pin(async move {
                Ok(FrontRoleStateFacts {
                    access_user_id: "user-1".into(),
                    access_session_id: "sess-1".into(),
                    access_expires_at: Some(99),
                    options: vec![FrontRoleOptionFact {
                        id: "asg-1".into(),
                        version: Some(7),
                    }],
                    selection_revision: Some(3),
                    selection_assignment_id: Some("asg-1".into()),
                    selection_assignment_version: Some(7),
                    selected_assignment_id: Some("asg-1".into()),
                    selected_assignment_version: Some(7),
                })
            })
        }

        fn role_state<'a>(
            &'a self,
            request: FrontEnsureRoleRequest<'a>,
        ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
            self.ensure_role_state(request)
        }

        fn work_context<'a>(
            &'a self,
            _request: FrontWorkContextRequest<'a>,
        ) -> FrontCatchAllFuture<'a, FrontActorFacts> {
            self.note("work_context");
            let role = self.actor_role.clone();
            Box::pin(async move { Ok(actor(&role)) })
        }

        fn session<'a>(
            &'a self,
            _headers: &'a FrontHeaderFacts,
        ) -> FrontCatchAllFuture<'a, FrontSessionFacts> {
            self.note("session");
            let user_id = if self.session_user.is_empty() {
                "user-1".to_owned()
            } else {
                self.session_user.clone()
            };
            Box::pin(async move {
                Ok(FrontSessionFacts {
                    user_id,
                    session_id: "sess-1".into(),
                })
            })
        }

        fn preference<'a>(
            &'a self,
            facts: FrontPreferenceFacts,
        ) -> FrontCatchAllFuture<'a, FrontPreferenceReply> {
            self.note(&format!(
                "preference:{}:{}",
                facts.surface, facts.context_key
            ));
            Box::pin(async move {
                Ok(FrontPreferenceReply {
                    pinned_ids: facts
                        .change
                        .as_ref()
                        .and_then(|change| change.pinned_ids.clone()),
                    version: 5,
                })
            })
        }

        fn room_charge_reversals<'a>(
            &'a self,
            _actor: &'a FrontActorFacts,
            _property: Option<&'a str>,
        ) -> FrontCatchAllFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![
                    json!({"stage": "pos", "id": 1}),
                    json!({"stage": "pms", "id": 2}),
                ])
            })
        }

        fn money_context<'a>(
            &'a self,
            _actor: &'a FrontActorFacts,
            headers: &'a FrontHeaderFacts,
        ) -> FrontCatchAllFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"currency": "THB"})) })
        }

        fn select_role<'a>(
            &'a self,
            request: FrontSelectRoleRequest,
        ) -> FrontCatchAllFuture<'a, FrontSelectRoleReply> {
            self.note("select_role");
            Box::pin(async move {
                Ok(FrontSelectRoleReply {
                    revision: request.revision + 1,
                })
            })
        }

        fn social_available(&self) -> bool {
            self.social
        }

        fn pos_native_available(&self) -> bool {
            self.pos_native
        }

        fn pos_native_command<'a>(
            &'a self,
            _actor: &'a FrontActorFacts,
            operation: &'a str,
            _key: &'a str,
            _raw: &'a str,
            _headers: &'a FrontHeaderFacts,
        ) -> FrontCatchAllFuture<'a, Value> {
            self.note(&format!("pos_native:{operation}"));
            Box::pin(async move { Ok(json!({"via": "native"})) })
        }

        fn pos_command<'a>(
            &'a self,
            _actor: &'a FrontActorFacts,
            operation: &'a str,
            _body: Value,
            _key: &'a str,
        ) -> FrontCatchAllFuture<'a, Value> {
            self.note(&format!("pos_ts:{operation}"));
            Box::pin(async move { Ok(json!({"via": "ts"})) })
        }

        fn pms_home_write<'a>(
            &'a self,
            _actor: &'a FrontActorFacts,
            _segments: &'a [String],
            _body: Value,
            _key: &'a str,
            version: Option<i64>,
        ) -> FrontCatchAllFuture<'a, Value> {
            self.note("home_write");
            Box::pin(async move { Ok(json!({"version": version})) })
        }

        fn pms_command<'a>(
            &'a self,
            _actor: &'a FrontActorFacts,
            body: Value,
            _key: &'a str,
            headers: &'a FrontHeaderFacts,
        ) -> FrontCatchAllFuture<'a, Value> {
            self.note("pms_command");
            Box::pin(async move { Ok(body) })
        }
    }

    fn request(app: &str, segments: &[&str]) -> FrontCatchAllRequest {
        request_with(app, segments, |req| {
            req.headers.origin = Some("https://acme.example.test".into());
            req.headers.idempotency_key = Some("key-123456".into());
        })
    }

    fn request_with(
        app: &str,
        segments: &[&str],
        tune: impl FnOnce(&mut FrontCatchAllRequest),
    ) -> FrontCatchAllRequest {
        let mut req = FrontCatchAllRequest {
            holding_slug: "acme".into(),
            company_slug: "beta".into(),
            app_raw: app.into(),
            segments: segments.iter().map(|part| (*part).to_owned()).collect(),
            query: Vec::new(),
            headers: FrontHeaderFacts::default(),
            origin_target: "https://acme.example.test".into(),
            body: Vec::new(),
        };
        tune(&mut req);
        req
    }

    fn json_data(response: FrontCatchAllResponse) -> Value {
        match response {
            FrontCatchAllResponse::Json(value) => value,
            FrontCatchAllResponse::Raw(_) => panic!("expected JSON reply"),
        }
    }

    #[tokio::test]
    async fn get_roles_reply_pins_selection_fields() {
        let fake = Fake::default();
        let response = handle_front_get(&fake, &request("pms", &["roles"]))
            .await
            .unwrap();
        assert_eq!(
            json_data(response),
            json!({
                "valid": true,
                "userId": "user-1",
                "revision": 3,
                "assignmentVersion": 7,
                "assignmentId": "asg-1",
                "companyId": "co-1",
            })
        );
    }

    #[tokio::test]
    async fn get_unknown_app_and_forbidden_path_close_before_actor() {
        let fake = Fake::default();
        let error = handle_front_get(&fake, &request("finance", &["roles"]))
            .await
            .unwrap_err();
        assert_eq!(
            (error.kind, error.code),
            (FailureKind::NotFound, "NOT_FOUND")
        );
        let error = handle_front_get(&fake, &request("pms", &["admin", "tools"]))
            .await
            .unwrap_err();
        assert_eq!(error.code, "FRONT_ROUTE_FORBIDDEN");
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn get_money_pins_can_confirm_rate_false() {
        let fake = Fake::default();
        let response = handle_front_get(&fake, &request("pos", &["money"]))
            .await
            .unwrap();
        assert_eq!(
            json_data(response),
            json!({"currency": "THB", "canConfirmRate": false})
        );
    }

    #[tokio::test]
    async fn get_room_charges_filter_to_app_stage() {
        let fake = Fake::default();
        let response = handle_front_get(&fake, &request("pms", &["room-charge-reversals"]))
            .await
            .unwrap();
        assert_eq!(json_data(response), json!([{"stage": "pms", "id": 2}]));
    }

    #[tokio::test]
    async fn get_tax_documents_bad_uuid_is_retained_500() {
        let fake = Fake::default();
        let mut req = request("pms", &["tax-documents"]);
        req.query = vec![("invoiceId".into(), "nope".into())];
        let error = handle_front_get(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "INTERNAL_ERROR");
    }

    #[tokio::test]
    async fn post_origin_and_app_gates_run_first() {
        let fake = Fake::default();
        let mut req = request("finance", &["roles"]);
        req.headers.origin = Some("https://other.example.test".into());
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "ORIGIN_FORBIDDEN");
        req.headers.origin = Some("https://acme.example.test".into());
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn post_roles_selects_offered_assignment_only() {
        let fake = Fake::default();
        let mut req = request("pms", &["roles"]);
        req.body = br#"{"location":"holding","assignmentId":"asg-1","revision":3}"#.to_vec();
        let response = handle_front_post(&fake, &req).await.unwrap();
        assert_eq!(
            json_data(response),
            json!({"assignmentId": "asg-1", "revision": 4})
        );

        let mut req = request("pms", &["roles"]);
        req.body = br#"{"location":"holding","assignmentId":"ghost","revision":3}"#.to_vec();
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "ASSIGNMENT_UNAVAILABLE");

        let mut req = request("pms", &["roles"]);
        req.body = br#"{"assignmentId":"asg-1","revision":3}"#.to_vec();
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(
            (error.code, error.message),
            (
                "VALIDATION_FAILED",
                "Invalid input: expected string, received undefined"
            )
        );
    }

    #[tokio::test]
    async fn post_pos_native_gate_and_ts_fallback() {
        // Native-required but unconfigured -> retained 503.
        let fake = Fake::default();
        let mut req = request("pos", &["cash", "create"]);
        req.body = br#"{"amount":1}"#.to_vec();
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "NATIVE_POS_COMMAND_REQUIRED");

        // Configured native: raw body reaches the native port.
        let fake = Fake {
            pos_native: true,
            ..Fake::default()
        };
        let response = handle_front_post(&fake, &req).await.unwrap();
        assert_eq!(json_data(response), json!({"via": "native"}));
        assert!(
            fake.calls()
                .iter()
                .any(|call| call == "pos_native:cash.create")
        );

        // Non-allowlisted operation is refused before either writer.
        let mut req = request("pos", &["sale", "configure"]);
        req.body = b"{}".to_vec();
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "FRONT_COMMAND_FORBIDDEN");

        // `customer.create` is Front-allowed and outside the native set,
        // so it reaches the retained writer port.
        let mut req = request("pos", &["customer", "create"]);
        req.body = br#"{"name":"Nid"}"#.to_vec();
        let response = handle_front_post(&fake, &req).await.unwrap();
        assert_eq!(json_data(response), json!({"via": "ts"}));
    }

    #[tokio::test]
    async fn post_guest_operations_canonicalize_and_gate() {
        let fake = Fake::default();
        let mut req = request("pms", &[]);
        req.body = br#"{"operation":"folio.open","folioId":"f-1"}"#.to_vec();
        // folio.open canonicalizes to guest_account.open, not allowlisted.
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "FRONT_COMMAND_FORBIDDEN");

        let mut req = request("pms", &[]);
        req.body = br#"{"operation":"stay.route_folio","folioId":"f-1"}"#.to_vec();
        let response = handle_front_post(&fake, &req).await.unwrap();
        let data = json_data(response);
        assert_eq!(data["operation"], "stay.route_guest_account");
        assert_eq!(data["guestAccountId"], "f-1");
    }

    #[tokio::test]
    async fn post_home_handover_version_and_unavailable() {
        let fake = Fake::default();
        let mut req = request("pms", &["home", "handover"]);
        req.body = b"{}".to_vec();
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "NATIVE_COLLABORATION_UNAVAILABLE");

        let mut req = request_with(
            "pms",
            &["home", "handover", "h-1", "acknowledgement"],
            |r| {
                r.headers.origin = Some("https://acme.example.test".into());
                r.headers.idempotency_key = Some("key-123456".into());
                r.headers.handover_version = Some("0".into());
                r.body = b"{}".to_vec();
            },
        );
        let error = handle_front_post(&fake, &req).await.unwrap_err();
        assert_eq!(error.code, "HANDOVER_VERSION_INVALID");
        req.headers.handover_version = Some("12".into());
        let response = handle_front_post(&fake, &req).await.unwrap();
        assert_eq!(json_data(response), json!({"version": 12}));
    }

    #[tokio::test]
    async fn quick_access_legacy_cookie_skips_actor() {
        let fake = Fake::default();
        let mut req = request("pms", &["quick-access"]);
        req.headers.cookie = Some("better-auth.session_token=abc".into());
        let response = handle_front_get(&fake, &req).await.unwrap();
        assert_eq!(
            json_data(response),
            json!({"pinnedIds": null, "version": 5})
        );
        let calls = fake.calls();
        assert!(calls.contains(&"preference:front-pms:co-1".to_owned()));
        assert!(!calls.contains(&"work_context".to_owned()));
    }

    #[tokio::test]
    async fn quick_access_company_flow_rejects_foreign_session() {
        let fake = Fake {
            session_user: "someone-else".into(),
            ..Fake::default()
        };
        let error = handle_front_get(&fake, &request("pms", &["quick-access"]))
            .await
            .unwrap_err();
        assert_eq!(error.code, "FRONT_CONTEXT_CHANGED");
    }

    #[tokio::test]
    async fn put_uploads_gate_precedes_actor() {
        let fake = Fake::default();
        let error = handle_front_put(&fake, &request("pos", &["uploads", "u1"]))
            .await
            .unwrap_err();
        assert_eq!(
            (error.code, error.message),
            ("NOT_FOUND", "Hotel upload not found.")
        );
        assert!(fake.calls().is_empty());
    }
}
