//! SQL-free ports and handlers for the native Legal portal slice.
//!
//! The verified external actor, the Holding binding and the session-change
//! assertion are composition facts; this owner never mints a session. Pins are
//! selectors only: available ids are read from the same share list the portal
//! shows, and are handed to the existing quick-access save owner unchanged.

use std::{future::Future, pin::Pin};

use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

use sha2::{Digest, Sha256};

use super::domain::{
    BODY_LIMIT, COMMAND_BODY_LIMIT, ENROLL_ATTEMPT_WINDOW_MS, ENROLL_BODY_LIMIT,
    ENROLL_MAX_ATTEMPTS, ENROLL_OPERATION, MAX_BILLING_MINUTES, MAX_BILLING_TEXT_UNITS,
    MAX_COMMAND_BODY_UNITS,
    MAX_UPLOAD_NAME_UNITS, PORTAL_COMPANY_EXPR, PORTAL_ITEM_ALIAS, PORTAL_PURCHASE_CLOCK_EXPR,
    PortalDetailWire, PortalDocumentWire, PortalEnforcementMode, PortalEnrollBody,
    PortalPurchaseFragments, PortalRecoveryStageWire, PortalShareFactsWire, PortalShareFullWire,
    PortalShareWire, PortalSnapshotUnitWire, PortalSnapshotWire, PortalUploadAppliedWire,
    PortalUploadNotAppliedEnvelope, PortalUploadNotAppliedWire, PortalUploadRecoveryWire,
    QUICK_ACCESS_SURFACE, QuickAccessBody, QuickAccessPreferenceWire, UPLOAD_BODY_LIMIT,
    command_scope, encode_uri_component, legal_enroll_continuation, portal_continue_target,
    portal_purchase_predicate_for, stage_proves_not_applied, upload_fingerprint_input, valid_body,
    valid_enroll_body, valid_key, valid_predicate, valid_share_id, valid_slug, valid_upload_media,
    valid_uuid,
};

pub type PortalFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn key_required() -> BusinessError {
    invalid("COMMAND_KEY_REQUIRED", "A command key is required.")
}

fn invalid_json() -> BusinessError {
    invalid("INVALID_JSON", "Invalid JSON.")
}

fn invalid_shortcuts() -> BusinessError {
    invalid("INVALID_SHORTCUTS", "Choose up to six unique shortcuts.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_UNAVAILABLE",
        "The native Legal portal is unavailable.",
    )
}

/// The actor verified by the external Portal sign-in. `email` is lowercased and
/// `email_verified` was checked before this value was created.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalActor {
    pub user_id: String,
    pub email: String,
    pub session_id: String,
}

/// Binding-scoped facts supplied by composition after session verification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalVerified {
    pub actor: PortalActor,
    pub context_key: String,
    /// Host-derived SSO audience (`holdingAudience(host) ?? productHostForHost(host)`
    /// in the retired TS, `AccountPolicy::audience(host)` in Rust composition)
    /// and the policy environment, carried unchanged into the save transaction
    /// so its re-assertion judges the same session the authority verified.
    /// `None` audience retains the no-binding session rule, exactly like the
    /// retired omitted audience header.
    pub audience: Option<String>,
    pub environment: Option<String>,
}

pub struct PortalVerifyRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub trait PortalAuthority: Send + Sync {
    fn verify<'a>(&'a self, request: PortalVerifyRequest<'a>) -> PortalFuture<'a, PortalVerified>;
}

pub trait PortalSource: Send + Sync {
    /// The exact share-list SELECT, ordered as the retired owner ordered it.
    /// `context_key` is the verified Holding binding id
    /// (`PortalVerified.context_key`, the retired `holdingResources(binding.id)`
    /// dispatch): the read must run on that Holding's own database, never on a
    /// pool borrowed from another Holding.
    fn shares<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        predicate: &'a str,
    ) -> PortalFuture<'a, Vec<PortalShareWire>>;
}

/// Cross-owner facts behind the enforced portal predicate
/// (`legalPortalPurchasePredicate`): the commercial enforcement mode and
/// `history` capability fragments, and the PMS scheduled-feature fragment.
/// Composition mounts real builders; every method returns `None` until
/// then, and resolution fails closed — an unresolved mode never reads as
/// disabled and a missing fragment never falls back to the open predicate.
pub trait PortalPurchasePorts: Send + Sync {
    fn enforcement_mode(&self) -> Option<PortalEnforcementMode>;
    fn capability_fragment(
        &self,
        company_expr: &str,
        capability: &str,
        purpose: &str,
        clock_expr: &str,
    ) -> Option<String>;
    fn scheduled_fragment(&self, company_expr: &str) -> Option<String>;
}

/// The unmounted purchase ports: strict-history and enforced resolution
/// always fail closed through them.
pub struct UnavailablePortalPurchasePorts;

impl PortalPurchasePorts for UnavailablePortalPurchasePorts {
    fn enforcement_mode(&self) -> Option<PortalEnforcementMode> {
        None
    }
    fn capability_fragment(&self, _: &str, _: &str, _: &str, _: &str) -> Option<String> {
        None
    }
    fn scheduled_fragment(&self, _: &str) -> Option<String> {
        None
    }
}

fn purchase_fragments(ports: &dyn PortalPurchasePorts) -> Option<PortalPurchaseFragments> {
    let capability = |code: &str| {
        ports.capability_fragment(
            PORTAL_COMPANY_EXPR,
            code,
            "history",
            PORTAL_PURCHASE_CLOCK_EXPR,
        )
    };
    Some(PortalPurchaseFragments {
        contracts: capability("legal.contracts")?,
        matters: capability("legal.matters")?,
        obligations: capability("legal.obligations")?,
        documents: capability("legal.documents")?,
        access: capability("legal.access")?,
        scheduled: ports.scheduled_fragment(PORTAL_COMPANY_EXPR)?,
    })
}

/// `legalPortalPurchasePredicate('i', strictHistory)` through the ports:
/// an unresolved mode fails closed on every branch; the open branch needs
/// no fragments, exactly like the retired predicate.
pub fn resolve_portal_purchase_predicate(
    ports: &dyn PortalPurchasePorts,
    strict_history: bool,
) -> Result<String, BusinessError> {
    let mode = ports.enforcement_mode().ok_or_else(unavailable)?;
    if !strict_history && mode != PortalEnforcementMode::Enforced {
        return Ok(super::domain::PURCHASE_PREDICATE_OPEN.to_owned());
    }
    let fragments = purchase_fragments(ports);
    portal_purchase_predicate_for(
        Some(mode),
        strict_history,
        PORTAL_ITEM_ALIAS,
        fragments.as_ref(),
    )
    .ok_or_else(unavailable)
}

/// The strict-history predicate (`shareRecord(..., true)`): enforced
/// history even when the resolved mode is disabled, used by the upload
/// recovery share.
pub fn resolve_strict_history_predicate(
    ports: &dyn PortalPurchasePorts,
) -> Result<String, BusinessError> {
    resolve_portal_purchase_predicate(ports, true)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalSaveInput {
    pub user_id: String,
    /// The verified session id and recipient email, carried so the save
    /// owner can re-assert session authority inside its own transaction
    /// (see `PortalPreferences`); neither authorizes a share by itself.
    pub session_id: String,
    pub email: String,
    /// Verified host audience/environment (see `PortalVerified`), handed to
    /// the save transaction's session re-assertion unchanged.
    pub audience: Option<String>,
    pub environment: Option<String>,
    pub surface: String,
    pub context_key: String,
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub available_ids: Vec<String>,
    pub request_key: String,
}

/// The existing quick-access preference owner (`quick_access_preferences.rs`).
/// Composition supplies its reader/writer; no preference SQL is duplicated here.
///
/// The in-crate `PgPortalPreferences` (`postgres.rs`) owns the `save`
/// transaction and enforces the deferred session-expiry semantics there,
/// following the sibling session preference transaction: it locks the
/// session tables, re-asserts the verified session/recipient authority
/// (`session_id`/`email`/`audience`/`environment` above) before the writes
/// and again after `SET CONSTRAINTS ALL IMMEDIATE`, so a session expiring
/// or a verification withdrawal landing during the deferred flush rolls
/// the preference and its receipt back with `SESSION_REVOKED` instead of
/// committing. Composition only supplies the preference store executed
/// inside that transaction and the verified audience/environment.
pub trait PortalPreferences: Send + Sync {
    fn read<'a>(
        &'a self,
        user_id: &'a str,
        context_key: &'a str,
    ) -> PortalFuture<'a, QuickAccessPreferenceWire>;
    fn save<'a>(
        &'a self,
        input: &'a PortalSaveInput,
    ) -> PortalFuture<'a, QuickAccessPreferenceWire>;
}

pub struct PortalReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct PortalSaveRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a [u8],
    pub key: &'a str,
}

/// Facts handed to the audit port for the detail read. `context_key` is
/// the verified Holding binding id: the write dispatches to that Holding's
/// own database, exactly like every detail read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalViewFacts {
    pub company_id: String,
    pub item_id: String,
    pub document_id: String,
    pub actor_id: String,
    pub context_key: String,
}

/// The `portal.view` access-event write. The retired owner executed it
/// through the collaboration `legal_portal_access_event` statement on the
/// same Holding unit; the legal-owned `PgPortalDetailAudit` (`postgres.rs`)
/// now executes that insert on the verified Holding's pool. It is never
/// skipped silently: detail fails closed when no audit port is mounted.
pub trait PortalDetailAudit: Send + Sync {
    fn record_view<'a>(&'a self, facts: &'a PortalViewFacts) -> PortalFuture<'a, ()>;
}

/// Owner reads behind `portalDetail`, one method per retired unit read.
/// Every method runs on the verified Holding's own database
/// (`context_key` dispatch, exactly like `PortalSource::shares`).
pub trait PortalDetailSource: Send + Sync {
    fn share<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        predicate: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<PortalShareFactsWire>>;
    fn retention_frozen<'a>(
        &'a self,
        context_key: &'a str,
        item_id: &'a str,
    ) -> PortalFuture<'a, bool>;
    fn document_summary<'a>(
        &'a self,
        context_key: &'a str,
        document_id: &'a str,
    ) -> PortalFuture<'a, Option<serde_json::Value>>;
    fn comments<'a>(
        &'a self,
        context_key: &'a str,
        item_id: &'a str,
        document_id: &'a str,
    ) -> PortalFuture<'a, Vec<serde_json::Value>>;
    fn envelopes<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        item_id: &'a str,
        document_id: &'a str,
    ) -> PortalFuture<'a, Vec<serde_json::Value>>;
    fn billing<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        item_id: &'a str,
    ) -> PortalFuture<'a, Vec<serde_json::Value>>;
}

pub struct PortalDetailRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub share_id: &'a str,
}

fn share_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_SHARE_UNAVAILABLE",
        "This share expired or is unavailable.",
    )
}

fn retention_frozen_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_RETENTION_FROZEN",
        "Document retention is in progress.",
    )
}

/// Billing rows: a string `data` cell is parsed as JSON, exactly like the
/// retired aggregate; unparseable text is corrupt, never passed through.
pub(crate) fn normalize_billing(
    rows: Vec<serde_json::Value>,
) -> Result<Vec<serde_json::Value>, BusinessError> {
    rows.into_iter()
        .map(|row| {
            let Some(object) = row.as_object() else {
                return Err(unavailable());
            };
            let mut object = object.clone();
            if let Some(serde_json::Value::String(text)) = object.get("data").cloned() {
                let parsed: serde_json::Value =
                    serde_json::from_str(&text).map_err(|_| unavailable())?;
                object.insert("data".to_owned(), parsed);
            }
            Ok(serde_json::Value::Object(object))
        })
        .collect()
}

/// `GET /api/legal-portal/{holdingSlug}/{shareId}`: share + retention gate,
/// document summary, external comments and signer envelopes, the
/// `portal.view` access event, then counsel billing rows. The retired
/// wrapper's purchase controls and signing flag are composition facts and
/// are not reproduced here; only open or port-resolved enforced predicates
/// pass `valid_predicate`.
pub async fn portal_detail<
    A: PortalAuthority + ?Sized,
    S: PortalDetailSource + ?Sized,
    U: PortalDetailAudit + ?Sized,
>(
    authority: &A,
    source: &S,
    audit: &U,
    predicate: &str,
    request: PortalDetailRequest<'_>,
) -> Result<PortalDetailWire, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    if !valid_share_id(request.share_id) {
        return Err(share_unavailable());
    }
    let verified = verified(
        authority,
        &PortalReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let share = source
        .share(
            &verified.actor,
            &verified.context_key,
            predicate,
            request.share_id,
        )
        .await?
        .ok_or_else(share_unavailable)?;
    if source
        .retention_frozen(&verified.context_key, &share.item_id)
        .await?
    {
        return Err(retention_frozen_error());
    }
    let doc = source
        .document_summary(&verified.context_key, &share.document_id)
        .await?;
    let comments = source
        .comments(&verified.context_key, &share.item_id, &share.document_id)
        .await?;
    let envelopes = source
        .envelopes(
            &verified.actor,
            &verified.context_key,
            &share.item_id,
            &share.document_id,
        )
        .await?;
    audit
        .record_view(&PortalViewFacts {
            company_id: share.company_id.clone(),
            item_id: share.item_id.clone(),
            document_id: share.document_id.clone(),
            actor_id: verified.actor.user_id.clone(),
            context_key: verified.context_key.clone(),
        })
        .await?;
    let billing = if share.kind == "counsel" {
        normalize_billing(
            source
                .billing(&verified.actor, &verified.context_key, &share.item_id)
                .await?,
        )?
    } else {
        Vec::new()
    };
    Ok(PortalDetailWire {
        share_id: share.id,
        doc,
        comments,
        envelopes,
        kind: share.kind,
        billing,
    })
}

/// One atomic presentation-snapshot unit on the verified Holding:
/// source image before, share list, the optional selected detail with
/// its `portal.view` audit and purchase controls, source image after,
/// and the session re-assertion — all before commit, exactly like
/// `withLegalPortalSnapshotRead`. A changed image or a revoked session
/// rolls the whole unit (audit included) back. `purchase_mode` is
/// `None` only at `disabled` (no controls key); the handler resolves it
/// through [`PortalPurchasePorts`] and fails closed when unresolved.
pub struct PortalSnapshotInput<'a> {
    pub actor: &'a PortalActor,
    pub context_key: &'a str,
    pub audience: Option<&'a str>,
    pub environment: Option<&'a str>,
    pub predicate: &'a str,
    pub selected: Option<&'a str>,
    pub purchase_mode: Option<PortalEnforcementMode>,
}

pub trait PortalSnapshotSource: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        input: &'a PortalSnapshotInput<'a>,
    ) -> PortalFuture<'a, PortalSnapshotUnitWire>;
}

pub struct PortalSnapshotRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// The page's `?share=` selection; `None` serves the list only.
    pub selected_share_id: Option<&'a str>,
}

/// `GET /api/legal-portal/{holdingSlug}/presentation-snapshot`: the
/// retired `legalPortalPresentationSnapshot` unit. Preferences read
/// first (outside the Holding transaction), then the one atomic
/// list/detail/audit/purchase unit, then `commandScope` over the
/// verified Holding binding, user and session.
pub async fn portal_snapshot<
    A: PortalAuthority + ?Sized,
    P: PortalPreferences + ?Sized,
    S: PortalSnapshotSource + ?Sized,
    U: PortalPurchasePorts + ?Sized,
>(
    authority: &A,
    preferences: &P,
    source: &S,
    purchase_ports: &U,
    predicate: &str,
    request: PortalSnapshotRequest<'_>,
) -> Result<PortalSnapshotWire, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    if let Some(selected) = request.selected_share_id
        && !valid_share_id(selected)
    {
        return Err(share_unavailable());
    }
    let verified = verified(
        authority,
        &PortalReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let preferences = preferences
        .read(&verified.actor.user_id, &verified.context_key)
        .await?;
    let mode = purchase_ports.enforcement_mode().ok_or_else(unavailable)?;
    let unit = source
        .snapshot(&PortalSnapshotInput {
            actor: &verified.actor,
            context_key: &verified.context_key,
            audience: verified.audience.as_deref(),
            environment: verified.environment.as_deref(),
            predicate,
            selected: request.selected_share_id,
            purchase_mode: (mode != PortalEnforcementMode::Disabled).then_some(mode),
        })
        .await?;
    Ok(PortalSnapshotWire {
        initial: unit.initial,
        initial_detail: unit.initial_detail,
        preferences,
        command_scope: command_scope(
            &verified.context_key,
            &verified.actor.user_id,
            &verified.actor.session_id,
        ),
    })
}

/// The continuation recheck read (`legalEnrollmentContinuation`): the
/// verified central account against the retained original share,
/// dispatched on the verified Holding (`context_key`). Composition
/// supplies the Postgres owner (`PgPortalEnrollmentRecheck` with the
/// purchase predicate it selects); `Some` is the source share row id,
/// `None` is the retired missing-source outcome.
pub trait PortalContinueSource: Send + Sync {
    fn recheck<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<String>>;
}

/// The unmounted continuation source: every recheck fails closed.
pub struct UnavailablePortalContinueSource;

impl PortalContinueSource for UnavailablePortalContinueSource {
    fn recheck<'a>(
        &'a self,
        _: &'a PortalActor,
        _: &'a str,
        _: &'a str,
    ) -> PortalFuture<'a, Option<String>> {
        Box::pin(async move { Err(unavailable()) })
    }
}

pub struct PortalContinueRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// The `?share=` selection; `None` (absent) and `Some("")` both
    /// refuse with the retired 422 before any authority work.
    pub share_id: Option<&'a str>,
}

/// `GET /api/legal-portal/{holdingSlug}/continue?share=`: the retired
/// product bridge's recheck (`legalEnrollmentContinuation`) without its
/// redirect shell — the bridge turns the returned target into its 303.
/// Share presence is judged first (the bridge's 422 precedes its native
/// call), then `portalContext` verification, then the owner recheck;
/// a missing source is the retired 404 `LEGAL_SHARE_UNAVAILABLE`. This
/// navigation neither accepts an invitation nor records consent.
pub async fn portal_continue<A: PortalAuthority + ?Sized, S: PortalContinueSource + ?Sized>(
    authority: &A,
    source: &S,
    request: PortalContinueRequest<'_>,
) -> Result<String, BusinessError> {
    let share_id = request
        .share_id
        .filter(|share_id| !share_id.is_empty())
        .ok_or_else(|| invalid("INVALID_INVITATION_RETURN", "Invalid invitation return."))?;
    let verified = verified(
        authority,
        &PortalReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let source_id = source
        .recheck(&verified.actor, &verified.context_key, share_id)
        .await?
        .ok_or_else(share_unavailable)?;
    Ok(portal_continue_target(request.holding_slug, &source_id))
}

async fn verified<A: PortalAuthority + ?Sized>(
    authority: &A,
    request: &PortalReadRequest<'_>,
) -> Result<PortalVerified, BusinessError> {
    if !valid_slug(request.holding_slug) {
        return Err(not_found());
    }
    let verified = authority
        .verify(PortalVerifyRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        })
        .await?;
    if verified.actor.user_id.is_empty()
        || verified.actor.email.is_empty()
        || verified.actor.session_id.is_empty()
        || verified.context_key.is_empty()
    {
        return Err(unavailable());
    }
    Ok(verified)
}

/// `portalContext(slug)` for the unknown-resource/action continuations:
/// session verification and the Holding binding check only; the caller
/// answers its own 404 after this passes, exactly like the retired route.
pub async fn portal_context_check<A: PortalAuthority + ?Sized>(
    authority: &A,
    request: &PortalReadRequest<'_>,
) -> Result<(), BusinessError> {
    verified(authority, request).await?;
    Ok(())
}

/// The retired Zod schema requires both keys, allows `pinnedIds: null` and
/// rejects unknown fields. Serde treats a missing `Option` as `None`, so the
/// key presence is checked explicitly before deserializing.
fn parse_body(bytes: &[u8]) -> Result<QuickAccessBody, BusinessError> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid_json())?;
    let object = value.as_object().ok_or_else(invalid_json)?;
    if !object.contains_key("pinnedIds") || !object.contains_key("expectedVersion") {
        return Err(invalid_json());
    }
    serde_json::from_value(value).map_err(|_| invalid_json())
}

/// `GET /api/legal-portal/{holdingSlug}` with no path.
pub async fn portal_list<A: PortalAuthority + ?Sized, S: PortalSource + ?Sized>(
    authority: &A,
    source: &S,
    predicate: &str,
    request: PortalReadRequest<'_>,
) -> Result<Vec<PortalShareWire>, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    let verified = verified(authority, &request).await?;
    source
        .shares(&verified.actor, &verified.context_key, predicate)
        .await
}

/// `GET /api/legal-portal/{holdingSlug}/quick-access`.
pub async fn portal_quick_access_get<A: PortalAuthority + ?Sized, P: PortalPreferences + ?Sized>(
    authority: &A,
    preferences: &P,
    request: PortalReadRequest<'_>,
) -> Result<QuickAccessPreferenceWire, BusinessError> {
    let verified = verified(authority, &request).await?;
    preferences
        .read(&verified.actor.user_id, &verified.context_key)
        .await
}

/// `POST /api/legal-portal/{holdingSlug}/quick-access`.
pub async fn portal_quick_access_post<
    A: PortalAuthority + ?Sized,
    S: PortalSource + ?Sized,
    P: PortalPreferences + ?Sized,
>(
    authority: &A,
    source: &S,
    preferences: &P,
    predicate: &str,
    request: PortalSaveRequest<'_>,
) -> Result<QuickAccessPreferenceWire, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    if !valid_key(request.key) {
        return Err(key_required());
    }
    if request.body.len() > BODY_LIMIT {
        return Err(invalid(
            "INPUT_TOO_LARGE",
            "Shorten the content before saving.",
        ));
    }
    let body = parse_body(request.body)?;
    if !valid_body(&body) {
        return Err(invalid_shortcuts());
    }
    let verified = verified(
        authority,
        &PortalReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let shares = source
        .shares(&verified.actor, &verified.context_key, predicate)
        .await?;
    let input = PortalSaveInput {
        user_id: verified.actor.user_id.clone(),
        session_id: verified.actor.session_id.clone(),
        email: verified.actor.email.clone(),
        audience: verified.audience.clone(),
        environment: verified.environment.clone(),
        surface: QUICK_ACCESS_SURFACE.to_owned(),
        context_key: verified.context_key,
        pinned_ids: body.pinned_ids,
        expected_version: body.expected_version,
        available_ids: shares.iter().map(PortalShareWire::pin_id).collect(),
        request_key: request.key.to_owned(),
    };
    preferences.save(&input).await
}

/// Owner reads behind the download continuation, one method per retired
/// unit read. Every method runs on the verified Holding's own database
/// (`context_key` dispatch, exactly like `PortalDetailSource`).
pub trait PortalDownloadSource: Send + Sync {
    fn share_full<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        predicate: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<PortalShareFullWire>>;
    fn retention_frozen<'a>(
        &'a self,
        context_key: &'a str,
        item_id: &'a str,
    ) -> PortalFuture<'a, bool>;
    fn document<'a>(
        &'a self,
        context_key: &'a str,
        document_id: &'a str,
    ) -> PortalFuture<'a, Option<PortalDocumentWire>>;
}

/// The canonical attachment byte read (`portalAttachmentBytes`): the
/// readable-source row, verified bytes and the allowed access audit run in
/// the legal-owned `PgPortalFileBytes` (`postgres.rs`) on the verified
/// Holding's pool (`PortalFileReadFacts.context_key`) with the
/// composition-supplied byte store; the denied audit for a retained refusal
/// is recorded by `portal_download` through `PortalDownloadAudit`, exactly
/// like the TS original-read retention. This crate owns no object storage.
pub trait PortalFileBytes: Send + Sync {
    fn read_canonical<'a>(
        &'a self,
        facts: &'a PortalFileReadFacts,
    ) -> PortalFuture<'a, PortalFileBytesWire>;
}

/// Verified object-byte read supplied by composition (the Files verified
/// original store behind a boxed-future adapter): bytes come back only when
/// size and SHA-256 match the readable-source row, exactly like the TS
/// `FileStore.get` plus checksum check in `portalAttachmentBytes`.
pub trait PortalByteStore: Send + Sync {
    fn read_verified<'a>(
        &'a self,
        key: &'a str,
        size: usize,
        checksum: &'a str,
        limit: usize,
    ) -> PortalFuture<'a, Vec<u8>>;
}

/// Outcome of one exclusive quarantined put.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalStagePutOutcome {
    /// The object did not exist and was stored.
    Stored,
    /// The identical bytes (same checksum) were already stored.
    AlreadyStored,
}

/// Quarantine object writer supplied by composition (the Files
/// `onlyIf: etagDoesNotMatch: "*"` put plus its metadata head check):
/// `put_once` stores only when the key is absent and succeeds as
/// [`PortalStagePutOutcome::AlreadyStored`] only when the existing
/// object's checksum equals the supplied one; any other existing bytes
/// are an error (the retired `UPLOAD_CONFLICT`), never an overwrite.
pub trait PortalStageByteStore: Send + Sync {
    fn put_once<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        media_type: &'a str,
        checksum: &'a str,
        now: i64,
    ) -> PortalFuture<'a, PortalStagePutOutcome>;
}

/// The retired `ports.readiness()` facts (`[{enabled,ready},{ready}]`): the
/// malware scanner must be enabled and ready and the preview tools ready
/// before any staging write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PortalScanReadiness {
    pub scanner_enabled: bool,
    pub scanner_ready: bool,
    pub preview_ready: bool,
}

/// The settled scan state of one staged source (`scanAttachmentNow`'s
/// returned `source_state`, collapsed to the portal's three verdicts).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalScanState {
    Available,
    MalwareRejected,
    Unavailable,
}

/// Synchronous scan attestation supplied by composition (the Files
/// `run_next_attachment_scan` worker primitives over the per-Holding scan
/// transactions): `readiness` is the process-global scanner/preview probe
/// the retired stage awaited before its media checks, and `scan_now`
/// drains the one pending scan for `source_id` on the verified Holding
/// (`context_key`) and reports its settled state, re-reading the staged
/// bytes from the store exactly like the retired scan drain. The staging
/// owner maps the state, never the bytes.
pub trait PortalScanNow: Send + Sync {
    fn readiness<'a>(&'a self) -> PortalFuture<'a, PortalScanReadiness>;
    fn scan_now<'a>(
        &'a self,
        context_key: &'a str,
        source_id: &'a str,
    ) -> PortalFuture<'a, PortalScanState>;
}

/// The unmounted scan port: readiness always refuses, so staging fails
/// closed with the scanner-unavailable gate until composition mounts the
/// real Files-backed probe.
pub struct UnavailablePortalScanNow;

impl PortalScanNow for UnavailablePortalScanNow {
    fn readiness<'a>(&'a self) -> PortalFuture<'a, PortalScanReadiness> {
        Box::pin(async {
            Ok(PortalScanReadiness {
                scanner_enabled: false,
                scanner_ready: false,
                preview_ready: false,
            })
        })
    }
    fn scan_now<'a>(
        &'a self,
        _context_key: &'a str,
        _source_id: &'a str,
    ) -> PortalFuture<'a, PortalScanState> {
        Box::pin(async { Err(unavailable()) })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalFileReadFacts {
    pub company_id: String,
    pub item_id: String,
    pub link_id: String,
    pub actor_id: String,
    /// The verified Holding binding id: the readable-source read and the
    /// allowed audit run on that Holding's own database, like every other
    /// portal read.
    pub context_key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortalFileBytesWire {
    pub bytes: Vec<u8>,
    pub media_type: String,
}

/// The `portal.download` access-event write, exactly like the detail view
/// audit port. Download fails closed when no audit port is mounted. The
/// denied method records the one Files `original` denial the TS byte read
/// wrote before rethrowing; `portal_download` calls it only for the retained
/// refusals (`FILE_UNAVAILABLE`, `LEGAL_INTEGRITY`) and treats the write as
/// best-effort, exactly like the TS original-read retention.
pub trait PortalDownloadAudit: Send + Sync {
    fn record_download<'a>(&'a self, facts: &'a PortalViewFacts) -> PortalFuture<'a, ()>;
    fn record_denied<'a>(&'a self, facts: &'a PortalDownloadDeniedFacts) -> PortalFuture<'a, ()>;
}

/// Facts handed to the denied-audit port for a retained download refusal.
/// `context_key` is the verified Holding binding id: the write dispatches to
/// that Holding's own database, exactly like every other portal read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalDownloadDeniedFacts {
    pub company_id: String,
    pub item_id: String,
    pub document_id: String,
    pub link_id: String,
    pub actor_id: String,
    pub context_key: String,
    /// The refused read's error code: the denied row's `reason`, exactly
    /// like the TS `deniedRead` fact.
    pub reason: String,
}

/// Fresh identifiers for the event/audit/outbox rows a continuation writes,
/// supplied by composition (the in-crate stores never mint ids they cannot
/// attribute to a caller-owned source).
pub trait PortalIdentifiers: Send + Sync {
    fn next(&self) -> String;
}

pub struct PortalDownloadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub share_id: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortalDownloadResult {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub filename: String,
}

/// The TS original-read retention predicate (`denied(error)` plus the
/// integrity conflict): only these byte-read refusals carry a denied audit.
fn is_retained_download_denial(error: &BusinessError) -> bool {
    (error.kind == FailureKind::Unavailable && error.code == "FILE_UNAVAILABLE")
        || (error.kind == FailureKind::Conflict && error.code == "LEGAL_INTEGRITY")
}

fn document_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_NOT_FOUND",
        "Document unavailable.",
    )
}

fn attachment_link_required() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_ATTACHMENT_LINK_REQUIRED",
        "This document has not been migrated to the current attachment lifecycle.",
    )
}

async fn share_full<S: PortalDownloadSource + ?Sized>(
    source: &S,
    verified: &PortalVerified,
    predicate: &str,
    share_id: &str,
) -> Result<PortalShareFullWire, BusinessError> {
    if !valid_share_id(share_id) {
        return Err(share_unavailable());
    }
    let share = source
        .share_full(&verified.actor, &verified.context_key, predicate, share_id)
        .await?
        .ok_or_else(share_unavailable)?;
    if source
        .retention_frozen(&verified.context_key, &share.item_id)
        .await?
    {
        return Err(retention_frozen_error());
    }
    Ok(share)
}

/// `GET /api/legal-portal/{holdingSlug}/{shareId}/download`: share and
/// retention gate, document row, canonical attachment bytes (Files owner),
/// a fresh share re-read, then the `portal.download` access event. The
/// retired original-read transaction's purchase locks and source image are
/// composition facts; only open or port-resolved enforced predicates pass
/// `valid_predicate`.
pub async fn portal_download<
    A: PortalAuthority + ?Sized,
    S: PortalDownloadSource + ?Sized,
    F: PortalFileBytes + ?Sized,
    U: PortalDownloadAudit + ?Sized,
>(
    authority: &A,
    source: &S,
    files: &F,
    audit: &U,
    predicate: &str,
    request: PortalDownloadRequest<'_>,
) -> Result<PortalDownloadResult, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    let verified = verified(
        authority,
        &PortalReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let share = share_full(source, &verified, predicate, request.share_id).await?;
    let document = source
        .document(&verified.context_key, &share.document_id)
        .await?
        .ok_or_else(document_unavailable)?;
    if document.object_key.is_some() && document.attachment_link_id.is_none() {
        return Err(attachment_link_required());
    }
    let link_id = document
        .attachment_link_id
        .clone()
        .ok_or_else(attachment_link_required)?;
    let canonical = match files
        .read_canonical(&PortalFileReadFacts {
            company_id: share.company_id.clone(),
            item_id: share.item_id.clone(),
            link_id: link_id.clone(),
            actor_id: verified.actor.user_id.clone(),
            context_key: verified.context_key.clone(),
        })
        .await
    {
        Ok(canonical) => canonical,
        Err(error) => {
            // TS `withLegalPortalOriginalRead` retains only the one Files
            // denial (503 `FILE_UNAVAILABLE` or 409 `LEGAL_INTEGRITY`) for
            // the original attachment read; every other refusal wrote no
            // audit. The denied write is best-effort, exactly like the TS
            // `deniedRead(...).catch(() => {})`, and the original refusal
            // propagates unchanged.
            if is_retained_download_denial(&error) {
                let _ = audit
                    .record_denied(&PortalDownloadDeniedFacts {
                        company_id: share.company_id.clone(),
                        item_id: share.item_id.clone(),
                        document_id: share.document_id.clone(),
                        link_id: link_id.clone(),
                        actor_id: verified.actor.user_id.clone(),
                        context_key: verified.context_key.clone(),
                        reason: error.code.to_owned(),
                    })
                    .await;
            }
            return Err(error);
        }
    };
    share_full(source, &verified, predicate, request.share_id).await?;
    audit
        .record_download(&PortalViewFacts {
            company_id: share.company_id.clone(),
            item_id: share.item_id.clone(),
            document_id: share.document_id.clone(),
            actor_id: verified.actor.user_id.clone(),
            context_key: verified.context_key.clone(),
        })
        .await?;
    Ok(PortalDownloadResult {
        bytes: canonical.bytes,
        media_type: canonical.media_type,
        filename: document.name,
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn legal_invalid(message: &'static str) -> BusinessError {
    invalid("LEGAL_INVALID", message)
}

/// Validated counsel billing payload (`billing.submit` second Zod schema).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalBillingInput {
    pub entry_type: String,
    pub description: String,
    pub minutes: i64,
    pub amount: i64,
    pub evidence: String,
}

/// Everything the command store needs to replay or apply one command in its
/// single Holding transaction. `identifiers` were minted by the handler so
/// the store never invents ids.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalCommandInput {
    pub actor: PortalActor,
    pub context_key: String,
    pub share_id: String,
    pub action: String,
    pub envelope_id: Option<String>,
    pub body: Option<String>,
    pub billing: Option<PortalBillingInput>,
    pub key: String,
    pub digest: String,
    pub comment_id: String,
    pub interaction_id: String,
    pub audit_id: String,
    pub outbox_id: String,
}

/// The transactional command owner (`portalCommand`): share re-read under
/// the company lock, receipt replay, enabled gate, the action write, the
/// interaction event, the receipt and the audit/outbox journal on the
/// verified Holding's own database. Composition supplies the store; the
/// handler owns validation and the signing refusal, exactly like the
/// retired application layer.
pub trait PortalCommandStore: Send + Sync {
    fn execute<'a>(&'a self, input: &'a PortalCommandInput) -> PortalFuture<'a, serde_json::Value>;
}

pub struct PortalCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a [u8],
    pub key: &'a str,
}

fn signing_refused() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_SIGNING_DISABLED",
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
    )
}

fn units(value: &str) -> usize {
    value.encode_utf16().count()
}

fn coerce_int(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|n| i64::try_from(n).ok())),
        serde_json::Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn billing_input(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<PortalBillingInput, BusinessError> {
    let text = |field: &str| -> Result<String, BusinessError> {
        let value = object
            .get(field)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| legal_invalid("Invalid billing submission."))?;
        let trimmed = value.trim();
        if units(trimmed) < 3 || units(trimmed) > MAX_BILLING_TEXT_UNITS {
            return Err(legal_invalid("Invalid billing submission."));
        }
        Ok(trimmed.to_owned())
    };
    let entry_type = object
        .get("entryType")
        .and_then(serde_json::Value::as_str)
        .filter(|value| matches!(*value, "time" | "fee" | "invoice"))
        .ok_or_else(|| legal_invalid("Invalid billing submission."))?
        .to_owned();
    let minutes = object
        .get("minutes")
        .and_then(coerce_int)
        .filter(|value| (0..=MAX_BILLING_MINUTES).contains(value))
        .ok_or_else(|| legal_invalid("Invalid billing submission."))?;
    let amount = object
        .get("amount")
        .and_then(coerce_int)
        .filter(|value| *value >= 0)
        .ok_or_else(|| legal_invalid("Invalid billing submission."))?;
    if entry_type == "time" && amount != 0 {
        return Err(legal_invalid(
            "Submit charges separately as a fee or invoice.",
        ));
    }
    Ok(PortalBillingInput {
        entry_type,
        description: text("description")?,
        minutes,
        amount,
        evidence: text("evidence")?,
    })
}

/// `POST /api/legal-portal/{holdingSlug}`: accept, comment, envelope view
/// and counsel billing submission. Signing actions are refused before any
/// store call, exactly like the retired application. The receipt digest is
/// the Rust-canonical JSON of `{user, input}` (serde_json orders object
/// keys); a TypeScript-era receipt whose key order differs surfaces as an
/// idempotency conflict in the store, never a silent replay.
pub async fn portal_command<
    A: PortalAuthority + ?Sized,
    C: PortalCommandStore + ?Sized,
    I: PortalIdentifiers + ?Sized,
>(
    authority: &A,
    store: &C,
    identifiers: &I,
    predicate: &str,
    request: PortalCommandRequest<'_>,
) -> Result<serde_json::Value, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    if request.body.len() > COMMAND_BODY_LIMIT {
        return Err(invalid(
            "INPUT_TOO_LARGE",
            "Shorten the content before saving.",
        ));
    }
    let raw: serde_json::Value =
        serde_json::from_slice(request.body).map_err(|_| invalid_json())?;
    let object = raw.as_object().ok_or_else(invalid_json)?.clone();
    let share_id = object
        .get("shareId")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| legal_invalid("Invalid portal command."))?
        .to_owned();
    let action = object
        .get("action")
        .and_then(serde_json::Value::as_str)
        .filter(|value| {
            matches!(
                *value,
                "accept" | "comment" | "view" | "sign" | "decline" | "billing.submit"
            )
        })
        .ok_or_else(|| legal_invalid("Invalid portal command."))?
        .to_owned();
    let optional_text = |field: &str| -> Result<Option<String>, BusinessError> {
        match object.get(field) {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(serde_json::Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(legal_invalid("Invalid portal command.")),
        }
    };
    let envelope_id = optional_text("envelopeId")?;
    let body = optional_text("body")?;
    let _consent = optional_text("consent")?;
    if let Some(text) = &body
        && (text.is_empty() || units(text) > MAX_COMMAND_BODY_UNITS) {
            return Err(legal_invalid("Invalid portal command."));
        }
    if !valid_uuid(request.key) {
        return Err(legal_invalid("Invalid portal command."));
    }
    if action == "sign" || action == "decline" {
        return Err(signing_refused());
    }
    if action == "comment" && body.is_none() {
        return Err(legal_invalid("Enter a comment."));
    }
    let billing = if action == "billing.submit" {
        Some(billing_input(&object)?)
    } else {
        None
    };
    let verified = verified(
        authority,
        &PortalReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let digest = sha256_hex(
        serde_json::json!({"user": verified.actor.user_id, "input": raw})
            .to_string()
            .as_bytes(),
    );
    store
        .execute(&PortalCommandInput {
            actor: verified.actor,
            context_key: verified.context_key,
            share_id,
            action,
            envelope_id,
            body,
            billing,
            key: request.key.to_owned(),
            digest,
            comment_id: identifiers.next(),
            interaction_id: identifiers.next(),
            audit_id: identifiers.next(),
            outbox_id: identifiers.next(),
        })
        .await
}

/// A staged portal attachment as returned by the Files staging owner
/// (`stagePortalAttachment`): durable quarantined bytes are already stored
/// and scanned; only the Legal binding below remains.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagedPortalAttachment {
    pub set_id: String,
    pub link_id: String,
    pub source_id: String,
    pub object_key: String,
    pub checksum: String,
    pub media_type: String,
    pub bytes: i64,
    pub expected_target_version: i64,
}

pub struct PortalStageInput<'a> {
    /// The verified Holding binding id: staging dispatches to that
    /// Holding's own database and byte store, like every other portal port.
    pub context_key: &'a str,
    pub actor_id: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub item_id: &'a str,
    pub item_version: i64,
    pub share_id: &'a str,
    pub name: &'a str,
    pub media_type: &'a str,
    pub bytes: &'a [u8],
    pub key: &'a str,
}

/// The Files-owned staging port (storage put, scanner readiness, quota and
/// the draft set/link/source writes). Composition supplies it; the upload
/// store below owns only the Legal binding transaction and its receipt.
pub trait PortalUploadStage: Send + Sync {
    fn stage<'a>(
        &'a self,
        input: &'a PortalStageInput<'a>,
    ) -> PortalFuture<'a, StagedPortalAttachment>;
}

/// One upload receipt row (`legal_portal_upload_receipt`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalReceipt {
    pub request_hash: String,
    pub result_json: String,
}

/// Everything the upload store needs for one binding transaction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalUploadInput {
    pub actor: PortalActor,
    pub context_key: String,
    pub share_id: String,
    pub name: String,
    pub media_type: String,
    pub checksum: String,
    pub digest: String,
    pub key: String,
    /// `None` is the replay-only path (a prior receipt already exists): the
    /// store re-locks, re-reads the share and the receipt, and returns the
    /// stored result without repeating any storage or business write.
    pub staged: Option<StagedPortalAttachment>,
    pub upload_event_id: String,
    pub audit_id: String,
    pub outbox_id: String,
}

/// The transactional upload binding owner (`portalUpload`): company lock,
/// share re-read, enabled gate, replay check, version check, the external
/// upload row, the attachment bind batch, the upload event, the receipt
/// and the audit/outbox journal. The read-only recovery witness
/// (`portalUploadRecovery`) is `PortalUploadRecoverySource` below.
pub trait PortalUploadStore: Send + Sync {
    fn receipt<'a>(
        &'a self,
        context_key: &'a str,
        key: &'a str,
        actor_id: &'a str,
    ) -> PortalFuture<'a, Option<PortalReceipt>>;
    fn execute<'a>(&'a self, input: &'a PortalUploadInput) -> PortalFuture<'a, serde_json::Value>;
}

pub struct PortalUploadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub share_id: &'a str,
    pub name: &'a str,
    pub media_type: &'a str,
    pub body: &'a [u8],
    pub key: &'a str,
}

/// `POST /api/legal-portal/{holdingSlug}/{shareId}/upload`: validates the
/// bounded PDF/DOCX body, reads the share, short-circuits on an exact
/// receipt replay, stages through the Files port, then binds in the store
/// transaction. `checksum` is the sha256 of the bytes and `digest` the
/// sha256 of `{userId, shareId, name, mediaType, checksum}` JSON, exactly
/// like the retired application.
#[allow(clippy::too_many_arguments)]
pub async fn portal_upload<
    A: PortalAuthority + ?Sized,
    S: PortalDownloadSource + ?Sized,
    T: PortalUploadStage + ?Sized,
    U: PortalUploadStore + ?Sized,
    I: PortalIdentifiers + ?Sized,
>(
    authority: &A,
    source: &S,
    stage: &T,
    store: &U,
    identifiers: &I,
    predicate: &str,
    request: PortalUploadRequest<'_>,
) -> Result<serde_json::Value, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    let checksum =
        validated_upload_checksum(request.key, request.name, request.media_type, request.body)?;
    let verified = verified(
        authority,
        &PortalReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let share = share_full(source, &verified, predicate, request.share_id).await?;
    let digest = sha256_hex(
        serde_json::json!({
            "userId": verified.actor.user_id,
            "shareId": request.share_id,
            "name": request.name,
            "mediaType": request.media_type,
            "checksum": checksum,
        })
        .to_string()
        .as_bytes(),
    );
    let base = |staged: Option<StagedPortalAttachment>| PortalUploadInput {
        actor: verified.actor.clone(),
        context_key: verified.context_key.clone(),
        share_id: request.share_id.to_owned(),
        name: request.name.to_owned(),
        media_type: request.media_type.to_owned(),
        checksum: checksum.clone(),
        digest: digest.clone(),
        key: request.key.to_owned(),
        staged,
        upload_event_id: identifiers.next(),
        audit_id: identifiers.next(),
        outbox_id: identifiers.next(),
    };
    if let Some(receipt) = store
        .receipt(&verified.context_key, request.key, &verified.actor.user_id)
        .await?
    {
        if receipt.request_hash != digest {
            return Err(legal_invalid("Upload key conflict."));
        }
        return store.execute(&base(None)).await;
    }
    let staged = stage
        .stage(&PortalStageInput {
            context_key: &verified.context_key,
            actor_id: &verified.actor.user_id,
            company_id: &share.company_id,
            branch_id: share.branch_id.as_deref(),
            department_id: share.department_id.as_deref(),
            item_id: &share.item_id,
            item_version: share.item_version,
            share_id: request.share_id,
            name: request.name,
            media_type: request.media_type,
            bytes: request.body,
            key: request.key,
        })
        .await?;
    store.execute(&base(Some(staged))).await
}

/// The retired `uploadInput` bounds shared by upload and its recovery
/// witness; returns the sha256 checksum of the bounded bytes.
fn validated_upload_checksum(
    key: &str,
    name: &str,
    media_type: &str,
    body: &[u8],
) -> Result<String, BusinessError> {
    if !valid_uuid(key) {
        return Err(legal_invalid("Invalid portal upload."));
    }
    if name.is_empty() || units(name) > MAX_UPLOAD_NAME_UNITS {
        return Err(legal_invalid("Invalid portal upload."));
    }
    if body.is_empty() || body.len() > UPLOAD_BODY_LIMIT {
        return Err(legal_invalid("Upload between 1 byte and 10 MB."));
    }
    if !valid_upload_media(media_type, body) {
        return Err(legal_invalid("Upload a PDF or DOCX."));
    }
    Ok(sha256_hex(body))
}

/// One upload receipt row by key alone (`legal_rd_portal_receipt`): recovery
/// judges ownership itself, unlike the actor-scoped upload replay read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalRecoveryReceipt {
    pub user_id: String,
    pub request_hash: String,
    pub result_json: String,
}

/// Deterministic staged-draft facts for one recovery observation, derived
/// from the command key exactly like `stagePortalAttachment` derived them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalRecoveryStageFacts {
    /// The verified Holding binding id: the staged-source read dispatches
    /// to that Holding's own database, like the receipt read.
    pub context_key: String,
    pub source_id: String,
    pub company_id: String,
    pub item_id: String,
    pub share_id: String,
    pub actor_id: String,
    pub set_id: String,
    pub link_id: String,
    pub upload_id: String,
    pub command_id: String,
    pub object_key: String,
    pub name: String,
}

/// Read-only recovery ports (`portalUploadRecovery`): the key-scoped receipt
/// read and the staged-source read (`RD_FILES_LEGAL_PORTAL_STAGED`) both run
/// on the verified Holding's own database. No storage or business write is
/// ever repeated through them.
pub trait PortalUploadRecoverySource: Send + Sync {
    fn receipt_by_key<'a>(
        &'a self,
        context_key: &'a str,
        key: &'a str,
    ) -> PortalFuture<'a, Option<PortalRecoveryReceipt>>;
    fn stage_source<'a>(
        &'a self,
        facts: &'a PortalRecoveryStageFacts,
    ) -> PortalFuture<'a, Option<PortalRecoveryStageWire>>;
}

fn recovery_conflict(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "IDEMPOTENCY_CONFLICT", message)
}

fn recovery_stage_facts(
    context_key: &str,
    actor_id: &str,
    share: &PortalShareFullWire,
    share_id: &str,
    name: &str,
    key: &str,
) -> PortalRecoveryStageFacts {
    let upload_id = format!("attachment-upload-legal-portal-{key}");
    PortalRecoveryStageFacts {
        context_key: context_key.to_owned(),
        source_id: format!("attachment-{upload_id}"),
        company_id: share.company_id.clone(),
        item_id: share.item_id.clone(),
        share_id: share_id.to_owned(),
        actor_id: actor_id.to_owned(),
        set_id: format!("attachment-set-legal-portal-{key}"),
        link_id: format!("attachment-link-legal-portal-{key}"),
        object_key: format!(
            "legal/{}/{}/quarantine/{upload_id}/original",
            share.company_id, share.item_id
        ),
        upload_id,
        command_id: key.to_owned(),
        name: name.to_owned(),
    }
}

/// One recovery observation: the full share (retention-gated), then either
/// the exact receipt replay or the staged-draft proof. The witness is the
/// canonical JSON of everything observed, private to this handler.
#[allow(clippy::too_many_arguments)]
async fn upload_recovery_observation<
    S: PortalDownloadSource + ?Sized,
    R: PortalUploadRecoverySource + ?Sized,
>(
    source: &S,
    recovery: &R,
    verified: &PortalVerified,
    predicate: &str,
    request: &PortalUploadRequest<'_>,
    checksum: &str,
    digest: &str,
) -> Result<(Option<PortalUploadRecoveryWire>, String), BusinessError> {
    let share = share_full(source, verified, predicate, request.share_id).await?;
    let share_json = serde_json::json!({
        "id": share.id,
        "item_id": share.item_id,
        "document_id": share.document_id,
        "company_id": share.company_id,
        "branch_id": share.branch_id,
        "department_id": share.department_id,
        "item_version": share.item_version,
        "kind": share.kind,
    });
    let receipt = recovery
        .receipt_by_key(&verified.context_key, request.key)
        .await?;
    if let Some(receipt) = &receipt {
        if receipt.user_id != verified.actor.user_id || receipt.request_hash != digest {
            return Err(recovery_conflict("Upload key conflict."));
        }
        let saved: serde_json::Value =
            serde_json::from_str(&receipt.result_json).map_err(|_| {
                recovery_conflict("The original upload receipt could not be confirmed.")
            })?;
        if saved.as_object().is_none() || saved["id"] != serde_json::json!(request.key) {
            return Err(recovery_conflict(
                "The original upload receipt could not be confirmed.",
            ));
        }
        let witness = serde_json::json!({"current": share_json, "receipt": {
            "user_id": receipt.user_id,
            "request_hash": receipt.request_hash,
            "result_json": receipt.result_json,
        }})
        .to_string();
        return Ok((
            Some(PortalUploadRecoveryWire::Applied(PortalUploadAppliedWire {
                id: request.key.to_owned(),
            })),
            witness,
        ));
    }
    let facts = recovery_stage_facts(
        &verified.context_key,
        &verified.actor.user_id,
        &share,
        request.share_id,
        request.name,
        request.key,
    );
    let stage = recovery.stage_source(&facts).await?;
    let witness = serde_json::json!({
        "current": share_json,
        "receipt": serde_json::Value::Null,
        "stage": serde_json::to_value(&stage).unwrap_or(serde_json::Value::Null),
    })
    .to_string();
    let proven = stage.as_ref().is_some_and(|stage| {
        stage_proves_not_applied(
            stage,
            checksum,
            request.media_type,
            request.body.len(),
            share.item_version,
        )
    });
    if !proven {
        return Ok((None, witness));
    }
    let fingerprint = sha256_hex(
        upload_fingerprint_input(
            request.share_id,
            request.name,
            request.media_type,
            request.body.len(),
            checksum,
        )
        .as_bytes(),
    );
    Ok((
        Some(PortalUploadRecoveryWire::NotApplied(
            PortalUploadNotAppliedEnvelope {
                upload_outcome: PortalUploadNotAppliedWire {
                    id: request.key.to_owned(),
                    outcome: "not-applied".to_owned(),
                    request_fingerprint: fingerprint,
                },
            },
        )),
        witness,
    ))
}

/// `portalUploadRecovery`, the `X-Legal-Upload-Recovery: status-v1`
/// continuation: read-only. One observation proves either the exact receipt
/// replay or that the still-unbound staged draft can no longer bind; a
/// second observation must witness byte-identical facts or the outcome is
/// refused with `LEGAL_UPLOAD_RECOVERY_CHANGED`. `None` proves nothing, so
/// the caller rethrows its original `LEGAL_VERSION_CONFLICT`. The retired
/// adapter flushed finance deferred effects between observations inside its
/// snapshot transaction; no such flush exists in this crate, so the double
/// observation here is the whole witness and deferred-effect flushing
/// remains a composition transaction fact. This entry point reads the
/// share under the caller's predicate; `portal_upload_recovery_strict`
/// resolves the retired strict-history enforced share through the purchase
/// ports and fails closed without them.
pub async fn portal_upload_recovery<
    A: PortalAuthority + ?Sized,
    S: PortalDownloadSource + ?Sized,
    R: PortalUploadRecoverySource + ?Sized,
>(
    authority: &A,
    source: &S,
    recovery: &R,
    predicate: &str,
    request: PortalUploadRequest<'_>,
) -> Result<Option<PortalUploadRecoveryWire>, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(unavailable());
    }
    portal_upload_recovery_with_predicate(authority, source, recovery, predicate, request).await
}

/// The strict-history recovery (`uploadRecoveryShare`): the share is read
/// under the strict-history enforced predicate resolved through the
/// purchase ports, even when the enforcement mode is disabled. Without
/// mounted ports it fails closed before any owner read.
pub async fn portal_upload_recovery_strict<
    A: PortalAuthority + ?Sized,
    S: PortalDownloadSource + ?Sized,
    R: PortalUploadRecoverySource + ?Sized,
    P: PortalPurchasePorts,
>(
    authority: &A,
    source: &S,
    recovery: &R,
    ports: &P,
    request: PortalUploadRequest<'_>,
) -> Result<Option<PortalUploadRecoveryWire>, BusinessError> {
    let predicate = resolve_strict_history_predicate(ports as &dyn PortalPurchasePorts)?;
    portal_upload_recovery_with_predicate(authority, source, recovery, &predicate, request).await
}

async fn portal_upload_recovery_with_predicate<
    A: PortalAuthority + ?Sized,
    S: PortalDownloadSource + ?Sized,
    R: PortalUploadRecoverySource + ?Sized,
>(
    authority: &A,
    source: &S,
    recovery: &R,
    predicate: &str,
    request: PortalUploadRequest<'_>,
) -> Result<Option<PortalUploadRecoveryWire>, BusinessError> {
    let checksum =
        validated_upload_checksum(request.key, request.name, request.media_type, request.body)?;
    let verified = verified(
        authority,
        &PortalReadRequest {
            host: request.host,
            holding_slug: request.holding_slug,
            headers: request.headers,
        },
    )
    .await?;
    let digest = sha256_hex(
        serde_json::json!({
            "userId": verified.actor.user_id,
            "shareId": request.share_id,
            "name": request.name,
            "mediaType": request.media_type,
            "checksum": checksum,
        })
        .to_string()
        .as_bytes(),
    );
    let (_, first) = upload_recovery_observation(
        source, recovery, &verified, predicate, &request, &checksum, &digest,
    )
    .await?;
    let (result, second) = upload_recovery_observation(
        source, recovery, &verified, predicate, &request, &checksum, &digest,
    )
    .await?;
    if first != second {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "LEGAL_UPLOAD_RECOVERY_CHANGED",
            "The original shared upload could not be confirmed.",
        ));
    }
    Ok(result)
}

/// Facts from `enrollmentAccess(token)`: the verified invite's slug, share
/// id and recipient email, plus whether the verification-email environment
/// (`RESEND_API_KEY` and `RESEND_FROM`, both non-empty) is configured. The
/// access port maps token/share failures to the retired 404
/// `LEGAL_INVITATION_UNAVAILABLE` errors itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalEnrollInvite {
    pub slug: String,
    pub share_id: String,
    pub email: String,
    pub email_configured: bool,
}

pub trait PortalEnrollAccess: Send + Sync {
    fn access<'a>(&'a self, token: &'a str) -> PortalFuture<'a, PortalEnrollInvite>;

    fn access_retained<'a>(&'a self, token: &'a str) -> PortalFuture<'a, PortalEnrollInvite> {
        self.access(token)
    }
}

/// `appLegalEnrollmentAttempt(write, shareId, now, now-3600000, now-3600000)`
/// through its native owner write: `Some(attempts)` is the upserted count,
/// `None` is the retired missing-row outcome (both refuse above the cap).
pub trait PortalEnrollAttempt: Send + Sync {
    fn attempt<'a>(
        &'a self,
        share_id: &'a str,
        at_ms: i64,
        previous_window_ms: i64,
        previous_attempts_ms: i64,
    ) -> PortalFuture<'a, Option<i64>>;
}

pub struct PortalEnrollAccountInput<'a> {
    pub token: &'a str,
    pub name: &'a str,
    pub password: &'a str,
    pub continuation: &'a str,
}

/// The account enrollment reply (`nativeAccountHttp` to
/// `/api/v1/account/legal-enrollment`): created carries the verification
/// token and callback; a non-200 reply passes its status and body through
/// unchanged; `InvalidReply` is a 200 without both string fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PortalEnrollAccountOutcome {
    Created {
        verification_token: String,
        callback_url: String,
    },
    InvalidReply,
    Rejected {
        status: u16,
        body: String,
    },
}

pub trait PortalEnrollAccount: Send + Sync {
    fn create<'a>(
        &'a self,
        input: PortalEnrollAccountInput<'a>,
    ) -> PortalFuture<'a, PortalEnrollAccountOutcome>;
}

/// `sendBetaEmail(..., {sensitive: true})`: the sensitive-body encryption
/// and delivery reservation stay behind this port.
pub struct PortalEnrollEmailInput<'a> {
    pub to: &'a str,
    pub subject: &'a str,
    pub text: &'a str,
    pub delivery_key: &'a str,
}

pub trait PortalEnrollEmail: Send + Sync {
    fn send<'a>(&'a self, input: &'a PortalEnrollEmailInput<'a>) -> PortalFuture<'a, ()>;
}

pub struct UnavailablePortalEnrollAccess;
pub struct UnavailablePortalEnrollAttempt;
pub struct UnavailablePortalEnrollAccount;
pub struct UnavailablePortalEnrollEmail;

impl PortalEnrollAccess for UnavailablePortalEnrollAccess {
    fn access<'a>(&'a self, _: &'a str) -> PortalFuture<'a, PortalEnrollInvite> {
        Box::pin(async move { Err(unavailable()) })
    }
}

impl PortalEnrollAttempt for UnavailablePortalEnrollAttempt {
    fn attempt<'a>(&'a self, _: &'a str, _: i64, _: i64, _: i64) -> PortalFuture<'a, Option<i64>> {
        Box::pin(async move { Err(unavailable()) })
    }
}

impl PortalEnrollAccount for UnavailablePortalEnrollAccount {
    fn create<'a>(
        &'a self,
        _: PortalEnrollAccountInput<'a>,
    ) -> PortalFuture<'a, PortalEnrollAccountOutcome> {
        Box::pin(async move { Err(unavailable()) })
    }
}

impl PortalEnrollEmail for UnavailablePortalEnrollEmail {
    fn send<'a>(&'a self, _: &'a PortalEnrollEmailInput<'a>) -> PortalFuture<'a, ()> {
        Box::pin(async move { Err(unavailable()) })
    }
}

pub trait PortalEnrollReceipt: Send + Sync {
    fn lookup<'a>(
        &'a self,
        key: &'a str,
        fingerprint: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<String>>;

    fn commit<'a>(
        &'a self,
        key: &'a str,
        fingerprint: &'a str,
        share_id: &'a str,
        at_ms: i64,
    ) -> PortalFuture<'a, ()>;
}

pub struct UnavailablePortalEnrollReceipt;

impl PortalEnrollReceipt for UnavailablePortalEnrollReceipt {
    fn lookup<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> PortalFuture<'a, Option<String>> {
        Box::pin(async move { Err(unavailable()) })
    }

    fn commit<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str, _: i64) -> PortalFuture<'a, ()> {
        Box::pin(async move { Err(unavailable()) })
    }
}

pub fn enroll_fingerprint(token: &str, name: &str, password: &str) -> String {
    let source = serde_json::json!([ENROLL_OPERATION, token, name, password]).to_string();
    format!("{:x}", Sha256::digest(source.as_bytes()))
}

pub struct PortalEnrollRequest<'a> {
    pub body: &'a [u8],
    /// The `requestPublicOrigin` for this mount (composition-resolved).
    pub public_origin: &'a str,
    /// `configuredProductOrigin('account')` when configured.
    pub account_origin: Option<&'a str>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PortalEnrollOutcome {
    Enrolled,
    RateLimited,
    AccountRejected { status: u16, body: String },
}

fn invalid_enroll() -> BusinessError {
    invalid("VALIDATION_FAILED", "Invalid input.")
}

fn parse_enroll_body(bytes: &[u8]) -> Result<PortalEnrollBody, BusinessError> {
    serde_json::from_slice(bytes).map_err(|_| invalid_enroll())
}

fn utf16_prefix(value: &str, max: usize) -> String {
    String::from_utf16_lossy(&value.encode_utf16().take(max).collect::<Vec<u16>>())
}

/// `POST /api/legal-portal/enroll` (the retired account-product route):
/// bounded strict body, verified invite, email configuration, hourly
/// attempt cap, closed continuation, account enrollment, then the
/// sensitive verification email. Origin checks live in the HTTP layer.
pub async fn portal_enroll<A, T, C, E>(
    access: &A,
    attempt: &T,
    account: &C,
    email: &E,
    request: PortalEnrollRequest<'_>,
    now_ms: i64,
) -> Result<PortalEnrollOutcome, BusinessError>
where
    A: PortalEnrollAccess + ?Sized,
    T: PortalEnrollAttempt + ?Sized,
    C: PortalEnrollAccount + ?Sized,
    E: PortalEnrollEmail + ?Sized,
{
    portal_enroll_inner(
        access,
        attempt,
        account,
        email,
        None::<&UnavailablePortalEnrollReceipt>,
        None,
        request,
        now_ms,
    )
    .await
}

pub async fn portal_enroll_with_receipt<A, T, C, E, R>(
    access: &A,
    attempt: &T,
    account: &C,
    email: &E,
    receipt: &R,
    idempotency_key: Option<&str>,
    request: PortalEnrollRequest<'_>,
    now_ms: i64,
) -> Result<PortalEnrollOutcome, BusinessError>
where
    A: PortalEnrollAccess + ?Sized,
    T: PortalEnrollAttempt + ?Sized,
    C: PortalEnrollAccount + ?Sized,
    E: PortalEnrollEmail + ?Sized,
    R: PortalEnrollReceipt + ?Sized,
{
    portal_enroll_inner(
        access,
        attempt,
        account,
        email,
        Some(receipt),
        idempotency_key,
        request,
        now_ms,
    )
    .await
}

async fn portal_enroll_inner<A, T, C, E, R>(
    access: &A,
    attempt: &T,
    account: &C,
    email: &E,
    receipt: Option<&R>,
    idempotency_key: Option<&str>,
    request: PortalEnrollRequest<'_>,
    now_ms: i64,
) -> Result<PortalEnrollOutcome, BusinessError>
where
    A: PortalEnrollAccess + ?Sized,
    T: PortalEnrollAttempt + ?Sized,
    C: PortalEnrollAccount + ?Sized,
    E: PortalEnrollEmail + ?Sized,
    R: PortalEnrollReceipt + ?Sized,
{
    if request.body.len() > ENROLL_BODY_LIMIT {
        return Err(invalid("BODY_TOO_LARGE", "Request exceeds 16 KB."));
    }
    let body = parse_enroll_body(request.body)?;
    if !valid_enroll_body(&body) {
        return Err(invalid_enroll());
    }
    let name = body.name.trim().to_owned();
    if idempotency_key.is_some() && receipt.is_none() {
        return Err(unavailable());
    }
    let fingerprint =
        idempotency_key.map(|_| enroll_fingerprint(&body.token, &name, &body.password));
    if let (Some(key), Some(store), Some(fingerprint)) =
        (idempotency_key, receipt, fingerprint.as_deref())
    {
        let retained = access.access_retained(&body.token).await?;
        if store
            .lookup(key, fingerprint, &retained.share_id)
            .await?
            .is_some()
        {
            return Ok(PortalEnrollOutcome::Enrolled);
        }
    }
    let invite = access.access(&body.token).await?;
    if !invite.email_configured {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "EMAIL_NOT_CONFIGURED",
            "Invitation account verification is not configured.",
        ));
    }
    let window = now_ms - ENROLL_ATTEMPT_WINDOW_MS;
    let attempts = attempt
        .attempt(&invite.share_id, now_ms, window, window)
        .await?;
    if attempts.is_none_or(|count| count > ENROLL_MAX_ATTEMPTS) {
        return Ok(PortalEnrollOutcome::RateLimited);
    }
    let continuation = legal_enroll_continuation(&invite.slug, &invite.share_id);
    if request.account_origin.is_some() && continuation.is_none() {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_INVITATION_UNAVAILABLE",
            "The original invitation return is unavailable.",
        ));
    }
    let continuation = continuation
        .unwrap_or_else(|| format!("/legal-portal/{}", encode_uri_component(&invite.slug)));
    let outcome = account
        .create(PortalEnrollAccountInput {
            token: &body.token,
            name: &name,
            password: &body.password,
            continuation: &continuation,
        })
        .await?;
    match outcome {
        PortalEnrollAccountOutcome::InvalidReply => Err(BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_ENROLLMENT_UNAVAILABLE",
            "The Legal invitation is unavailable.",
        )),
        PortalEnrollAccountOutcome::Rejected { status, body } => {
            Ok(PortalEnrollOutcome::AccountRejected { status, body })
        }
        PortalEnrollAccountOutcome::Created {
            verification_token,
            callback_url,
        } => {
            let verification_url = format!(
                "{}/api/auth/verify-email?token={}&callbackURL={}",
                request.account_origin.unwrap_or("null"),
                encode_uri_component(&verification_token),
                encode_uri_component(&callback_url),
            );
            let text = format!(
                "Verify your ERPX email\n\n{verification_url}\n\nIf you did not request this, you can ignore this email."
            );
            let delivery_key = format!(
                "legal-enrollment-{}-{}",
                invite.share_id,
                utf16_prefix(&verification_token, 16)
            );
            email
                .send(&PortalEnrollEmailInput {
                    to: &invite.email,
                    subject: "Verify your ERPX email",
                    text: &text,
                    delivery_key: &delivery_key,
                })
                .await?;
            if let (Some(key), Some(store), Some(fingerprint)) =
                (idempotency_key, receipt, fingerprint.as_deref())
            {
                store
                    .commit(key, fingerprint, &invite.share_id, now_ms)
                    .await?;
            }
            Ok(PortalEnrollOutcome::Enrolled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::domain::{PortalPurchaseWire, PortalSnapshotDetailWire};
    use super::*;
    use std::sync::Mutex;

    struct Authority {
        seen: Mutex<Vec<String>>,
    }

    impl PortalAuthority for Authority {
        fn verify<'a>(
            &'a self,
            request: PortalVerifyRequest<'a>,
        ) -> PortalFuture<'a, PortalVerified> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}:{}", request.host, request.holding_slug));
            Box::pin(async move {
                Ok(PortalVerified {
                    actor: PortalActor {
                        user_id: "user-1".into(),
                        email: "reader@example.test".into(),
                        session_id: "session-1".into(),
                    },
                    context_key: "holding-1".into(),
                    audience: Some("holding:development:h001:legal.example.test".into()),
                    environment: Some("development".into()),
                })
            })
        }
    }

    struct Source {
        shares: Vec<PortalShareWire>,
        seen: Mutex<Vec<String>>,
    }

    impl PortalSource for Source {
        fn shares<'a>(
            &'a self,
            actor: &'a PortalActor,
            context_key: &'a str,
            predicate: &'a str,
        ) -> PortalFuture<'a, Vec<PortalShareWire>> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}:{}:{}", actor.email, context_key, predicate));
            let shares = self.shares.clone();
            Box::pin(async move { Ok(shares) })
        }
    }

    #[derive(Default)]
    struct Preferences {
        saved: Mutex<Vec<PortalSaveInput>>,
    }

    impl PortalPreferences for Preferences {
        fn read<'a>(
            &'a self,
            user_id: &'a str,
            context_key: &'a str,
        ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
            let id = format!("{user_id}:{context_key}");
            Box::pin(async move {
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: None,
                    version: id.len() as i64,
                })
            })
        }
        fn save<'a>(
            &'a self,
            input: &'a PortalSaveInput,
        ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
            self.saved.lock().unwrap().push(input.clone());
            let version = input.expected_version + 1;
            Box::pin(async move {
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: input.pinned_ids.clone(),
                    version,
                })
            })
        }
    }

    fn share(id: &str) -> PortalShareWire {
        PortalShareWire {
            id: id.into(),
            document_id: "doc".into(),
            expires_at: 9,
            user_id: None,
            name: "Name".into(),
            version: 1,
            checksum: "sum".into(),
        }
    }

    fn headers() -> HeaderMap {
        HeaderMap::new()
    }

    #[tokio::test]
    async fn list_binds_the_verified_actor_to_the_owner_select() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = Source {
            shares: vec![share("s1")],
            seen: Mutex::new(Vec::new()),
        };
        let rows = portal_list(
            &authority,
            &source,
            "TRUE",
            PortalReadRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: &headers(),
            },
        )
        .await
        .unwrap();
        assert_eq!(rows, vec![share("s1")]);
        assert_eq!(
            authority.seen.lock().unwrap().as_slice(),
            ["legal.example.test:acme"]
        );
        assert_eq!(
            source.seen.lock().unwrap().as_slice(),
            ["reader@example.test:holding-1:TRUE"]
        );
    }

    #[tokio::test]
    async fn save_derives_available_ids_from_the_same_authorized_list() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = Source {
            shares: vec![share("s1"), share("s2")],
            seen: Mutex::new(Vec::new()),
        };
        let preferences = Preferences::default();
        let wire = portal_quick_access_post(
            &authority,
            &source,
            &preferences,
            "TRUE",
            PortalSaveRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: &headers(),
                body: br#"{"pinnedIds":["share:s2"],"expectedVersion":4}"#,
                key: "key-1",
            },
        )
        .await
        .unwrap();
        let saved = preferences.saved.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].surface, "legal_portal");
        assert_eq!(saved[0].session_id, "session-1");
        assert_eq!(saved[0].email, "reader@example.test");
        assert_eq!(
            saved[0].audience.as_deref(),
            Some("holding:development:h001:legal.example.test")
        );
        assert_eq!(saved[0].environment.as_deref(), Some("development"));
        assert_eq!(saved[0].context_key, "holding-1");
        assert_eq!(saved[0].expected_version, 4);
        assert_eq!(saved[0].available_ids, ["share:s1", "share:s2"]);
        assert_eq!(saved[0].request_key, "key-1");
        assert_eq!(
            serde_json::to_value(&wire).unwrap(),
            serde_json::json!({"pinnedIds": ["share:s2"], "version": 5})
        );
    }

    #[tokio::test]
    async fn guards_fail_before_any_owner_read_or_write() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = Source {
            shares: vec![share("s1")],
            seen: Mutex::new(Vec::new()),
        };
        let preferences = Preferences::default();
        fn read<'a>(slug: &'a str, hs: &'a HeaderMap) -> PortalReadRequest<'a> {
            PortalReadRequest {
                host: "legal.example.test",
                holding_slug: slug,
                headers: hs,
            }
        }
        let hs = headers();
        let cases = [
            portal_list(&authority, &source, "TRUE OR 1=1", read("acme", &hs))
                .await
                .unwrap_err()
                .code,
            portal_list(&authority, &source, "TRUE", read("Acme", &hs))
                .await
                .unwrap_err()
                .code,
            portal_quick_access_post(
                &authority,
                &source,
                &preferences,
                "TRUE",
                PortalSaveRequest {
                    host: "legal.example.test",
                    holding_slug: "acme",
                    headers: &headers(),
                    body: br#"{"pinnedIds":null,"expectedVersion":0}"#,
                    key: "",
                },
            )
            .await
            .unwrap_err()
            .code,
            portal_quick_access_post(
                &authority,
                &source,
                &preferences,
                "TRUE",
                PortalSaveRequest {
                    host: "legal.example.test",
                    holding_slug: "acme",
                    headers: &headers(),
                    body: b"{bad",
                    key: "key-1",
                },
            )
            .await
            .unwrap_err()
            .code,
            portal_quick_access_post(
                &authority,
                &source,
                &preferences,
                "TRUE",
                PortalSaveRequest {
                    host: "legal.example.test",
                    holding_slug: "acme",
                    headers: &headers(),
                    body: br#"{"expectedVersion":0}"#,
                    key: "key-1",
                },
            )
            .await
            .unwrap_err()
            .code,
        ];
        assert_eq!(cases[0], "LEGAL_PORTAL_UNAVAILABLE");
        assert_eq!(cases[1], "NOT_FOUND");
        assert_eq!(cases[2], "COMMAND_KEY_REQUIRED");
        assert_eq!(cases[3], "INVALID_JSON");
        assert_eq!(cases[4], "INVALID_JSON");
        assert!(authority.seen.lock().unwrap().is_empty());
        assert!(source.seen.lock().unwrap().is_empty());
        assert!(preferences.saved.lock().unwrap().is_empty());
    }

    struct DetailSource {
        share: Option<PortalShareFactsWire>,
        frozen: bool,
        billing_rows: Vec<serde_json::Value>,
        calls: Mutex<Vec<String>>,
    }

    fn detail_share(kind: &str) -> PortalShareFactsWire {
        PortalShareFactsWire {
            id: "s1".into(),
            item_id: "i1".into(),
            document_id: "d1".into(),
            company_id: "c1".into(),
            kind: kind.into(),
        }
    }

    impl PortalDetailSource for DetailSource {
        fn share<'a>(
            &'a self,
            _: &'a PortalActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<PortalShareFactsWire>> {
            self.calls.lock().unwrap().push("share".into());
            let share = self.share.clone();
            Box::pin(async move { Ok(share) })
        }
        fn retention_frozen<'a>(&'a self, _: &'a str, _: &'a str) -> PortalFuture<'a, bool> {
            self.calls.lock().unwrap().push("frozen".into());
            let frozen = self.frozen;
            Box::pin(async move { Ok(frozen) })
        }
        fn document_summary<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<serde_json::Value>> {
            self.calls.lock().unwrap().push("doc".into());
            Box::pin(async move { Ok(Some(serde_json::json!({"id":"d1","name":"Draft"}))) })
        }
        fn comments<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Vec<serde_json::Value>> {
            self.calls.lock().unwrap().push("comments".into());
            Box::pin(async move { Ok(vec![serde_json::json!({"body":"hi"})]) })
        }
        fn envelopes<'a>(
            &'a self,
            _: &'a PortalActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Vec<serde_json::Value>> {
            self.calls.lock().unwrap().push("envelopes".into());
            Box::pin(async move { Ok(vec![]) })
        }
        fn billing<'a>(
            &'a self,
            _: &'a PortalActor,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Vec<serde_json::Value>> {
            self.calls.lock().unwrap().push("billing".into());
            let rows = self.billing_rows.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    #[derive(Default)]
    struct Audit {
        seen: Mutex<Vec<PortalViewFacts>>,
        fail: bool,
    }

    impl PortalDetailAudit for Audit {
        fn record_view<'a>(&'a self, facts: &'a PortalViewFacts) -> PortalFuture<'a, ()> {
            self.seen.lock().unwrap().push(facts.clone());
            let fail = self.fail;
            Box::pin(async move { if fail { Err(unavailable()) } else { Ok(()) } })
        }
    }

    #[tokio::test]
    async fn detail_orders_view_audit_before_counsel_billing() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = DetailSource {
            share: Some(detail_share("counsel")),
            frozen: false,
            billing_rows: vec![serde_json::json!({"id":"b1","data":"{\"minutes\":\"5\"}"})],
            calls: Mutex::new(Vec::new()),
        };
        let audit = Audit::default();
        let hs = headers();
        let detail = portal_detail(
            &authority,
            &source,
            &audit,
            "TRUE",
            PortalDetailRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: &hs,
                share_id: "s1",
            },
        )
        .await
        .unwrap();
        assert_eq!(detail.share_id, "s1");
        assert_eq!(detail.kind, "counsel");
        assert_eq!(
            detail.billing[0]["data"],
            serde_json::json!({"minutes":"5"})
        );
        assert_eq!(
            source.calls.lock().unwrap().as_slice(),
            ["share", "frozen", "doc", "comments", "envelopes", "billing"]
        );
        assert_eq!(
            audit.seen.lock().unwrap().as_slice(),
            [PortalViewFacts {
                company_id: "c1".into(),
                item_id: "i1".into(),
                document_id: "d1".into(),
                actor_id: "user-1".into(),
                context_key: "holding-1".into(),
            }]
        );
    }

    #[tokio::test]
    async fn detail_failures_are_fail_closed_and_skip_billing() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let hs = headers();
        let request = |share_id: &'static str| PortalDetailRequest {
            host: "legal.example.test",
            holding_slug: "acme",
            headers: &hs,
            share_id,
        };
        // Missing share -> 404 share-unavailable, no audit.
        let source = DetailSource {
            share: None,
            frozen: false,
            billing_rows: vec![],
            calls: Mutex::new(Vec::new()),
        };
        let audit = Audit::default();
        assert_eq!(
            portal_detail(&authority, &source, &audit, "TRUE", request("s1"))
                .await
                .unwrap_err()
                .code,
            "LEGAL_SHARE_UNAVAILABLE"
        );
        assert!(audit.seen.lock().unwrap().is_empty());
        // Frozen -> 409 before any aggregate read.
        let source = DetailSource {
            share: Some(detail_share("standard")),
            frozen: true,
            billing_rows: vec![],
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            portal_detail(&authority, &source, &audit, "TRUE", request("s1"))
                .await
                .unwrap_err()
                .code,
            "LEGAL_RETENTION_FROZEN"
        );
        assert_eq!(source.calls.lock().unwrap().as_slice(), ["share", "frozen"]);
        // Audit failure aborts before billing.
        let source = DetailSource {
            share: Some(detail_share("counsel")),
            frozen: false,
            billing_rows: vec![],
            calls: Mutex::new(Vec::new()),
        };
        let failing = Audit {
            seen: Mutex::new(Vec::new()),
            fail: true,
        };
        assert_eq!(
            portal_detail(&authority, &source, &failing, "TRUE", request("s1"))
                .await
                .unwrap_err()
                .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        assert!(!source.calls.lock().unwrap().contains(&"billing".to_owned()));
        // Non-counsel shares never read billing.
        let source = DetailSource {
            share: Some(detail_share("standard")),
            frozen: false,
            billing_rows: vec![],
            calls: Mutex::new(Vec::new()),
        };
        let detail = portal_detail(&authority, &source, &audit, "TRUE", request("s1"))
            .await
            .unwrap();
        assert!(detail.billing.is_empty());
        // Bad predicate and oversized share id fail before authority.
        let seen_before = authority.seen.lock().unwrap().len();
        assert_eq!(
            portal_detail(&authority, &source, &audit, "TRUE OR 1=1", request("s1"))
                .await
                .unwrap_err()
                .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        assert_eq!(authority.seen.lock().unwrap().len(), seen_before);
    }

    struct SnapshotPorts {
        mode: Option<PortalEnforcementMode>,
    }

    impl PortalPurchasePorts for SnapshotPorts {
        fn enforcement_mode(&self) -> Option<PortalEnforcementMode> {
            self.mode
        }
        fn capability_fragment(&self, _: &str, _: &str, _: &str, _: &str) -> Option<String> {
            None
        }
        fn scheduled_fragment(&self, _: &str) -> Option<String> {
            None
        }
    }

    struct SnapshotPreferences {
        order: std::sync::Arc<Mutex<Vec<String>>>,
    }

    impl PortalPreferences for SnapshotPreferences {
        fn read<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
            self.order.lock().unwrap().push("preferences".into());
            Box::pin(async move {
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: Some(vec!["share:s1".into()]),
                    version: 3,
                })
            })
        }
        fn save<'a>(
            &'a self,
            _: &'a PortalSaveInput,
        ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    struct SnapshotSource {
        unit: PortalSnapshotUnitWire,
        error: Option<BusinessError>,
        order: std::sync::Arc<Mutex<Vec<String>>>,
        seen: Mutex<Vec<String>>,
    }

    impl PortalSnapshotSource for SnapshotSource {
        fn snapshot<'a>(
            &'a self,
            input: &'a PortalSnapshotInput<'a>,
        ) -> PortalFuture<'a, PortalSnapshotUnitWire> {
            self.order.lock().unwrap().push("snapshot".into());
            self.seen.lock().unwrap().push(format!(
                "{:?}:{:?}:{:?}:{}",
                input.selected, input.purchase_mode, input.audience, input.context_key
            ));
            let unit = self.unit.clone();
            let error = self.error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(unit),
                }
            })
        }
    }

    fn snapshot_unit(with_detail: bool) -> PortalSnapshotUnitWire {
        PortalSnapshotUnitWire {
            initial: vec![share("s1")],
            initial_detail: with_detail.then(|| PortalSnapshotDetailWire {
                share_id: "s1".into(),
                doc: Some(serde_json::json!({"id":"d1"})),
                comments: vec![],
                envelopes: vec![],
                kind: "contract".into(),
                billing: vec![],
                signing_enabled: false,
                purchase: Some(PortalPurchaseWire {
                    settle_existing: true,
                    history: false,
                    revision: "rev-1".into(),
                }),
            }),
        }
    }

    #[tokio::test]
    async fn snapshot_reads_preferences_before_the_atomic_unit() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let order = std::sync::Arc::new(Mutex::new(Vec::new()));
        let preferences = SnapshotPreferences {
            order: order.clone(),
        };
        let source = SnapshotSource {
            unit: snapshot_unit(true),
            error: None,
            order: order.clone(),
            seen: Mutex::new(Vec::new()),
        };
        let ports = SnapshotPorts {
            mode: Some(PortalEnforcementMode::Enforced),
        };
        let hs = headers();
        let wire = portal_snapshot(
            &authority,
            &preferences,
            &source,
            &ports,
            "TRUE",
            PortalSnapshotRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: &hs,
                selected_share_id: Some("s1"),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            order.lock().unwrap().as_slice(),
            ["preferences", "snapshot"]
        );
        assert_eq!(
            source.seen.lock().unwrap().as_slice(),
            [
                r#"Some("s1"):Some(Enforced):Some("holding:development:h001:legal.example.test"):holding-1"#
            ]
        );
        assert_eq!(wire.initial.len(), 1);
        let detail = wire.initial_detail.expect("selected detail");
        assert!(!detail.signing_enabled);
        assert_eq!(
            detail.purchase,
            Some(PortalPurchaseWire {
                settle_existing: true,
                history: false,
                revision: "rev-1".into(),
            })
        );
        assert_eq!(wire.preferences.version, 3);
        let expected_scope = {
            let digest = Sha256::digest(br#"["holding-1","user-1","session-1"]"#);
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(wire.command_scope, expected_scope);
    }

    #[tokio::test]
    async fn snapshot_without_selection_or_at_disabled_omits_detail_and_controls() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let order = std::sync::Arc::new(Mutex::new(Vec::new()));
        let preferences = SnapshotPreferences {
            order: order.clone(),
        };
        let source = SnapshotSource {
            unit: snapshot_unit(false),
            error: None,
            order: order.clone(),
            seen: Mutex::new(Vec::new()),
        };
        let ports = SnapshotPorts {
            mode: Some(PortalEnforcementMode::Disabled),
        };
        let hs = headers();
        let wire = portal_snapshot(
            &authority,
            &preferences,
            &source,
            &ports,
            "TRUE",
            PortalSnapshotRequest {
                host: "legal.example.test",
                holding_slug: "acme",
                headers: &hs,
                selected_share_id: None,
            },
        )
        .await
        .unwrap();
        assert!(wire.initial_detail.is_none());
        let value = serde_json::to_value(&wire).unwrap();
        assert!(value.get("initialDetail").is_none(), "{value}");
        assert_eq!(
            source.seen.lock().unwrap().as_slice(),
            [r#"None:None:Some("holding:development:h001:legal.example.test"):holding-1"#]
        );
    }

    #[tokio::test]
    async fn snapshot_failures_propagate_from_the_unit_or_fail_closed_before_it() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let hs = headers();
        let request = |selected: Option<&'static str>| PortalSnapshotRequest {
            host: "legal.example.test",
            holding_slug: "acme",
            headers: &hs,
            selected_share_id: selected,
        };
        let order = std::sync::Arc::new(Mutex::new(Vec::new()));
        let preferences = SnapshotPreferences {
            order: order.clone(),
        };
        // Unresolved mode fails closed after preferences, before the unit.
        let source = SnapshotSource {
            unit: snapshot_unit(true),
            error: None,
            order: order.clone(),
            seen: Mutex::new(Vec::new()),
        };
        let unresolved = SnapshotPorts { mode: None };
        assert_eq!(
            portal_snapshot(
                &authority,
                &preferences,
                &source,
                &unresolved,
                "TRUE",
                request(Some("s1"))
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        assert!(source.seen.lock().unwrap().is_empty());
        // A changed source image inside the unit propagates its conflict.
        let changed = SnapshotSource {
            error: Some(BusinessError::new(
                FailureKind::Conflict,
                "LEGAL_SHARE_CHANGED",
                "The shared Legal collection changed.",
            )),
            ..SnapshotSource {
                unit: snapshot_unit(true),
                error: None,
                order: order.clone(),
                seen: Mutex::new(Vec::new()),
            }
        };
        let enforced = SnapshotPorts {
            mode: Some(PortalEnforcementMode::Enforced),
        };
        assert_eq!(
            portal_snapshot(
                &authority,
                &preferences,
                &changed,
                &enforced,
                "TRUE",
                request(Some("s1"))
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_SHARE_CHANGED"
        );
        // A revoked session inside the unit propagates as unauthenticated.
        let revoked = SnapshotSource {
            error: Some(BusinessError::new(
                FailureKind::Unauthenticated,
                "SESSION_REVOKED",
                "The shared Legal sign-in changed.",
            )),
            ..SnapshotSource {
                unit: snapshot_unit(true),
                error: None,
                order: order.clone(),
                seen: Mutex::new(Vec::new()),
            }
        };
        let error = portal_snapshot(
            &authority,
            &preferences,
            &revoked,
            &enforced,
            "TRUE",
            request(Some("s1")),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "SESSION_REVOKED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        // Invalid selection and predicate fail before authority is consulted.
        let seen_before = authority.seen.lock().unwrap().len();
        assert_eq!(
            portal_snapshot(
                &authority,
                &preferences,
                &source,
                &enforced,
                "TRUE",
                request(Some(""))
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_SHARE_UNAVAILABLE"
        );
        assert_eq!(
            portal_snapshot(
                &authority,
                &preferences,
                &source,
                &enforced,
                "TRUE OR 1=1",
                request(Some("s1"))
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        assert_eq!(authority.seen.lock().unwrap().len(), seen_before);
    }

    struct DownloadSource {
        share: Option<PortalShareFullWire>,
        document: Option<PortalDocumentWire>,
        calls: Mutex<Vec<String>>,
    }

    fn full_share() -> PortalShareFullWire {
        PortalShareFullWire {
            id: "s1".into(),
            item_id: "i1".into(),
            document_id: "d1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            item_version: 3,
            kind: "standard".into(),
        }
    }

    impl PortalDownloadSource for DownloadSource {
        fn share_full<'a>(
            &'a self,
            _: &'a PortalActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<PortalShareFullWire>> {
            self.calls.lock().unwrap().push("share".into());
            let share = self.share.clone();
            Box::pin(async move { Ok(share) })
        }
        fn retention_frozen<'a>(&'a self, _: &'a str, _: &'a str) -> PortalFuture<'a, bool> {
            self.calls.lock().unwrap().push("frozen".into());
            Box::pin(async move { Ok(false) })
        }
        fn document<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<PortalDocumentWire>> {
            self.calls.lock().unwrap().push("document".into());
            let document = self.document.clone();
            Box::pin(async move { Ok(document) })
        }
    }

    struct Files;
    impl PortalFileBytes for Files {
        fn read_canonical<'a>(
            &'a self,
            facts: &'a PortalFileReadFacts,
        ) -> PortalFuture<'a, PortalFileBytesWire> {
            assert_eq!(facts.link_id, "link-1");
            Box::pin(async move {
                Ok(PortalFileBytesWire {
                    bytes: b"%PDF-bytes".to_vec(),
                    media_type: "application/pdf".into(),
                })
            })
        }
    }

    #[derive(Default)]
    struct DownloadAudit {
        seen: Mutex<Vec<PortalViewFacts>>,
        denied: Mutex<Vec<PortalDownloadDeniedFacts>>,
    }
    impl PortalDownloadAudit for DownloadAudit {
        fn record_download<'a>(&'a self, facts: &'a PortalViewFacts) -> PortalFuture<'a, ()> {
            self.seen.lock().unwrap().push(facts.clone());
            Box::pin(async move { Ok(()) })
        }
        fn record_denied<'a>(
            &'a self,
            facts: &'a PortalDownloadDeniedFacts,
        ) -> PortalFuture<'a, ()> {
            self.denied.lock().unwrap().push(facts.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    struct FailingFiles {
        kind: FailureKind,
        code: &'static str,
        message: &'static str,
    }
    impl PortalFileBytes for FailingFiles {
        fn read_canonical<'a>(
            &'a self,
            _: &'a PortalFileReadFacts,
        ) -> PortalFuture<'a, PortalFileBytesWire> {
            Box::pin(async move { Err(BusinessError::new(self.kind, self.code, self.message)) })
        }
    }

    fn download_request<'a>(headers: &'a HeaderMap) -> PortalDownloadRequest<'a> {
        PortalDownloadRequest {
            host: "legal.example.test",
            holding_slug: "acme",
            headers,
            share_id: "s1",
        }
    }

    #[tokio::test]
    async fn download_reads_bytes_then_rechecks_share_and_audits() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = DownloadSource {
            share: Some(full_share()),
            document: Some(PortalDocumentWire {
                id: "d1".into(),
                name: "Draft v1.pdf".into(),
                object_key: Some("k".into()),
                attachment_link_id: Some("link-1".into()),
            }),
            calls: Mutex::new(Vec::new()),
        };
        let audit = DownloadAudit::default();
        let headers = HeaderMap::new();
        let result = portal_download(
            &authority,
            &source,
            &Files,
            &audit,
            "TRUE",
            download_request(&headers),
        )
        .await
        .unwrap();
        assert_eq!(result.bytes, b"%PDF-bytes");
        assert_eq!(result.media_type, "application/pdf");
        assert_eq!(result.filename, "Draft v1.pdf");
        assert_eq!(
            source.calls.lock().unwrap().as_slice(),
            ["share", "frozen", "document", "share", "frozen"]
        );
        assert_eq!(audit.seen.lock().unwrap().len(), 1);
        assert_eq!(audit.seen.lock().unwrap()[0].company_id, "c1");
        assert!(audit.denied.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn download_refuses_unmigrated_and_missing_documents() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let headers = HeaderMap::new();
        for (document, code) in [
            (
                Some(PortalDocumentWire {
                    id: "d1".into(),
                    name: "n".into(),
                    object_key: Some("k".into()),
                    attachment_link_id: None,
                }),
                "LEGAL_ATTACHMENT_LINK_REQUIRED",
            ),
            (None, "LEGAL_NOT_FOUND"),
        ] {
            let source = DownloadSource {
                share: Some(full_share()),
                document,
                calls: Mutex::new(Vec::new()),
            };
            let audit = DownloadAudit::default();
            assert_eq!(
                portal_download(
                    &authority,
                    &source,
                    &Files,
                    &audit,
                    "TRUE",
                    download_request(&headers),
                )
                .await
                .unwrap_err()
                .code,
                code
            );
            assert!(audit.seen.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn download_records_denied_audit_only_for_retained_file_denials() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let headers = HeaderMap::new();
        for (kind, code, retained) in [
            (FailureKind::Unavailable, "FILE_UNAVAILABLE", true),
            (FailureKind::Conflict, "LEGAL_INTEGRITY", true),
            (FailureKind::NotFound, "ATTACHMENT_LINK_NOT_FOUND", false),
        ] {
            let source = DownloadSource {
                share: Some(full_share()),
                document: Some(PortalDocumentWire {
                    id: "d1".into(),
                    name: "Draft v1.pdf".into(),
                    object_key: Some("k".into()),
                    attachment_link_id: Some("link-1".into()),
                }),
                calls: Mutex::new(Vec::new()),
            };
            let audit = DownloadAudit::default();
            let files = FailingFiles {
                kind,
                code,
                message: "refused",
            };
            assert_eq!(
                portal_download(
                    &authority,
                    &source,
                    &files,
                    &audit,
                    "TRUE",
                    download_request(&headers)
                )
                .await
                .unwrap_err()
                .code,
                code
            );
            // No share re-read and no success audit after a refused read.
            assert_eq!(
                source.calls.lock().unwrap().as_slice(),
                ["share", "frozen", "document"]
            );
            assert!(audit.seen.lock().unwrap().is_empty());
            let denied = audit.denied.lock().unwrap();
            if retained {
                assert_eq!(denied.len(), 1, "{code}");
                assert_eq!(denied[0].reason, code);
                assert_eq!(denied[0].link_id, "link-1");
                assert_eq!(denied[0].company_id, "c1");
                assert_eq!(denied[0].item_id, "i1");
                assert_eq!(denied[0].document_id, "d1");
                assert_eq!(denied[0].actor_id, "user-1");
                assert_eq!(denied[0].context_key, "holding-1");
            } else {
                assert!(denied.is_empty(), "{code}");
            }
        }
    }

    struct CommandStore {
        seen: Mutex<Vec<PortalCommandInput>>,
        result: serde_json::Value,
    }
    impl PortalCommandStore for CommandStore {
        fn execute<'a>(
            &'a self,
            input: &'a PortalCommandInput,
        ) -> PortalFuture<'a, serde_json::Value> {
            self.seen.lock().unwrap().push(input.clone());
            let result = self.result.clone();
            Box::pin(async move { Ok(result) })
        }
    }

    struct Ids {
        next: std::sync::atomic::AtomicUsize,
    }
    impl PortalIdentifiers for Ids {
        fn next(&self) -> String {
            let n = self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            format!("id-{n}")
        }
    }

    const COMMAND_KEY: &str = "123e4567-e89b-12d3-a456-426614174000";

    fn command_request<'a>(headers: &'a HeaderMap, body: &'a [u8]) -> PortalCommandRequest<'a> {
        PortalCommandRequest {
            host: "legal.example.test",
            holding_slug: "acme",
            headers,
            body,
            key: COMMAND_KEY,
        }
    }

    #[tokio::test]
    async fn command_validates_actions_and_refuses_signing_before_the_store() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let store = CommandStore {
            seen: Mutex::new(Vec::new()),
            result: serde_json::json!({"id": "s1"}),
        };
        let ids = Ids {
            next: std::sync::atomic::AtomicUsize::new(0),
        };
        let headers = HeaderMap::new();
        for (body, code) in [
            (br#"{"shareId":"s1","action":"sign"}"#.as_slice(), "LEGAL_SIGNING_DISABLED"),
            (br#"{"shareId":"s1","action":"decline"}"#.as_slice(), "LEGAL_SIGNING_DISABLED"),
            (br#"{"shareId":"s1","action":"comment"}"#.as_slice(), "LEGAL_INVALID"),
            (br#"{"shareId":"s1","action":"teleport"}"#.as_slice(), "LEGAL_INVALID"),
            (br#"{"action":"accept"}"#.as_slice(), "LEGAL_INVALID"),
            (
                br#"{"shareId":"s1","action":"billing.submit","entryType":"time","description":"Work done","minutes":30,"amount":5,"evidence":"notes"}"#
                    .as_slice(),
                "LEGAL_INVALID",
            ),
            (
                br#"{"shareId":"s1","action":"billing.submit","entryType":"fee","description":"ab","minutes":0,"amount":5,"evidence":"notes"}"#
                    .as_slice(),
                "LEGAL_INVALID",
            ),
        ] {
            assert_eq!(
                portal_command(
                    &authority,
                    &store,
                    &ids,
                    "TRUE",
                    command_request(&headers, body),
                )
                .await
                .unwrap_err()
                .code,
                code,
                "{}",
                String::from_utf8_lossy(body)
            );
        }
        assert!(store.seen.lock().unwrap().is_empty());
        // A valid comment reaches the store once, digest bound to actor+raw.
        let body = br#"{"shareId":"s1","action":"comment","body":"Please review"}"#;
        let result = portal_command(
            &authority,
            &store,
            &ids,
            "TRUE",
            command_request(&headers, body),
        )
        .await
        .unwrap();
        assert_eq!(result, serde_json::json!({"id": "s1"}));
        let seen = store.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].action, "comment");
        assert_eq!(seen[0].body.as_deref(), Some("Please review"));
        assert_eq!(seen[0].key, COMMAND_KEY);
        assert_eq!(seen[0].digest.len(), 64);
        assert_eq!(seen[0].comment_id, "id-0");
        drop(seen);
        // Bad key never reaches the store.
        let mut bad = command_request(&headers, body);
        bad.key = "not-a-uuid";
        assert_eq!(
            portal_command(&authority, &store, &ids, "TRUE", bad)
                .await
                .unwrap_err()
                .code,
            "LEGAL_INVALID"
        );
        assert_eq!(store.seen.lock().unwrap().len(), 1);
    }

    #[derive(Default)]
    struct Stage {
        calls: Mutex<Vec<String>>,
    }
    impl PortalUploadStage for Stage {
        fn stage<'a>(
            &'a self,
            input: &'a PortalStageInput<'a>,
        ) -> PortalFuture<'a, StagedPortalAttachment> {
            self.calls.lock().unwrap().push(input.key.to_owned());
            let checksum = sha256_hex(input.bytes);
            Box::pin(async move {
                Ok(StagedPortalAttachment {
                    set_id: "set-1".into(),
                    link_id: "link-1".into(),
                    source_id: "source-1".into(),
                    object_key: "legal/c1/i1/quarantine/u1/original".into(),
                    checksum,
                    media_type: input.media_type.to_owned(),
                    bytes: input.bytes.len() as i64,
                    expected_target_version: input.item_version,
                })
            })
        }
    }

    struct UploadStore {
        receipt: Option<PortalReceipt>,
        executed: Mutex<Vec<PortalUploadInput>>,
    }
    impl PortalUploadStore for UploadStore {
        fn receipt<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<PortalReceipt>> {
            let receipt = self.receipt.clone();
            Box::pin(async move { Ok(receipt) })
        }
        fn execute<'a>(
            &'a self,
            input: &'a PortalUploadInput,
        ) -> PortalFuture<'a, serde_json::Value> {
            self.executed.lock().unwrap().push(input.clone());
            Box::pin(async move { Ok(serde_json::json!({"id": input.key})) })
        }
    }

    fn upload_request<'a>(headers: &'a HeaderMap, body: &'a [u8]) -> PortalUploadRequest<'a> {
        PortalUploadRequest {
            host: "legal.example.test",
            holding_slug: "acme",
            headers,
            share_id: "s1",
            name: "Reply.pdf",
            media_type: "application/pdf",
            body,
            key: COMMAND_KEY,
        }
    }

    #[tokio::test]
    async fn upload_stages_then_binds_and_replays_without_staging() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = DownloadSource {
            share: Some(full_share()),
            document: None,
            calls: Mutex::new(Vec::new()),
        };
        let stage = Stage::default();
        let store = UploadStore {
            receipt: None,
            executed: Mutex::new(Vec::new()),
        };
        let ids = Ids {
            next: std::sync::atomic::AtomicUsize::new(0),
        };
        let headers = HeaderMap::new();
        let body = b"%PDF-1.7 payload";
        // Wrong magic and oversize fail before staging.
        for bad in [b"not a pdf".as_slice(), b"".as_slice()] {
            assert_eq!(
                portal_upload(
                    &authority,
                    &source,
                    &stage,
                    &store,
                    &ids,
                    "TRUE",
                    upload_request(&headers, bad),
                )
                .await
                .unwrap_err()
                .code,
                "LEGAL_INVALID"
            );
        }
        assert!(stage.calls.lock().unwrap().is_empty());
        let result = portal_upload(
            &authority,
            &source,
            &stage,
            &store,
            &ids,
            "TRUE",
            upload_request(&headers, body),
        )
        .await
        .unwrap();
        assert_eq!(result, serde_json::json!({"id": COMMAND_KEY}));
        assert_eq!(stage.calls.lock().unwrap().as_slice(), [COMMAND_KEY]);
        let executed = store.executed.lock().unwrap();
        assert_eq!(executed.len(), 1);
        let staged = executed[0].staged.as_ref().unwrap();
        assert_eq!(staged.expected_target_version, 3);
        assert_eq!(executed[0].checksum.len(), 64);
        assert_eq!(executed[0].digest.len(), 64);
        drop(executed);
        // Exact receipt replay skips staging and executes replay-only.
        let digest = {
            let checksum = sha256_hex(body);
            sha256_hex(
                serde_json::json!({
                    "userId": "user-1",
                    "shareId": "s1",
                    "name": "Reply.pdf",
                    "mediaType": "application/pdf",
                    "checksum": checksum,
                })
                .to_string()
                .as_bytes(),
            )
        };
        let replay = UploadStore {
            receipt: Some(PortalReceipt {
                request_hash: digest,
                result_json: format!(r#"{{"id":"{COMMAND_KEY}"}}"#),
            }),
            executed: Mutex::new(Vec::new()),
        };
        let stage2 = Stage::default();
        portal_upload(
            &authority,
            &source,
            &stage2,
            &replay,
            &ids,
            "TRUE",
            upload_request(&headers, body),
        )
        .await
        .unwrap();
        assert!(stage2.calls.lock().unwrap().is_empty());
        assert!(replay.executed.lock().unwrap()[0].staged.is_none());
        // A digest mismatch is a conflict before staging.
        let conflict = UploadStore {
            receipt: Some(PortalReceipt {
                request_hash: "0".repeat(64),
                result_json: "{}".into(),
            }),
            executed: Mutex::new(Vec::new()),
        };
        assert_eq!(
            portal_upload(
                &authority,
                &source,
                &stage2,
                &conflict,
                &ids,
                "TRUE",
                upload_request(&headers, body),
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_INVALID"
        );
        assert!(stage2.calls.lock().unwrap().is_empty());
    }

    struct RecoverySource {
        receipt: Option<PortalRecoveryReceipt>,
        stage: Option<PortalRecoveryStageWire>,
        images: Mutex<Vec<String>>,
        stage_calls: std::sync::atomic::AtomicUsize,
        facts: Mutex<Vec<PortalRecoveryStageFacts>>,
        receipt_calls: Mutex<usize>,
    }

    impl RecoverySource {
        fn new(stage: Option<PortalRecoveryStageWire>) -> Self {
            Self {
                receipt: None,
                stage,
                images: Mutex::new(Vec::new()),
                stage_calls: std::sync::atomic::AtomicUsize::new(0),
                facts: Mutex::new(Vec::new()),
                receipt_calls: Mutex::new(0),
            }
        }
    }

    impl PortalUploadRecoverySource for RecoverySource {
        fn receipt_by_key<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<PortalRecoveryReceipt>> {
            *self.receipt_calls.lock().unwrap() += 1;
            let receipt = self.receipt.clone();
            Box::pin(async move { Ok(receipt) })
        }
        fn stage_source<'a>(
            &'a self,
            facts: &'a PortalRecoveryStageFacts,
        ) -> PortalFuture<'a, Option<PortalRecoveryStageWire>> {
            self.facts.lock().unwrap().push(facts.clone());
            let call = self
                .stage_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut stage = self.stage.clone();
            let images = self.images.lock().unwrap();
            if !images.is_empty() {
                if let Some(stage) = &mut stage {
                    stage.image = Some(images[call.min(images.len() - 1)].clone());
                }
            }
            Box::pin(async move { Ok(stage) })
        }
    }

    fn recovery_stage(body: &[u8], expected_target_version: i64) -> PortalRecoveryStageWire {
        PortalRecoveryStageWire {
            scope_matches: 1,
            recovery_draft: 1,
            checksum_sha256: sha256_hex(body),
            media_type: "application/pdf".into(),
            bytes: body.len() as i64,
            expected_target_version: Some(expected_target_version),
            image: Some("img".into()),
        }
    }

    fn recovery_digest(body: &[u8]) -> String {
        sha256_hex(
            serde_json::json!({
                "userId": "user-1",
                "shareId": "s1",
                "name": "Reply.pdf",
                "mediaType": "application/pdf",
                "checksum": sha256_hex(body),
            })
            .to_string()
            .as_bytes(),
        )
    }

    fn recovery_source(body: &[u8]) -> DownloadSource {
        let _ = body;
        DownloadSource {
            share: Some(full_share()),
            document: None,
            calls: Mutex::new(Vec::new()),
        }
    }

    #[tokio::test]
    async fn recovery_proves_not_applied_from_the_exact_staged_draft_twice() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = recovery_source(b"%PDF-1.7 payload");
        let body = b"%PDF-1.7 payload";
        let recovery = RecoverySource::new(Some(recovery_stage(body, 2)));
        let headers = HeaderMap::new();
        let result = portal_upload_recovery(
            &authority,
            &source,
            &recovery,
            "TRUE",
            upload_request(&headers, body),
        )
        .await
        .unwrap()
        .unwrap();
        let fingerprint = sha256_hex(
            upload_fingerprint_input(
                "s1",
                "Reply.pdf",
                "application/pdf",
                body.len(),
                &sha256_hex(body),
            )
            .as_bytes(),
        );
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            serde_json::json!({"uploadOutcome":{"id":COMMAND_KEY,"outcome":"not-applied","requestFingerprint":fingerprint}})
        );
        // Two full observations: share+retention, receipt, stage each time.
        assert_eq!(
            source.calls.lock().unwrap().as_slice(),
            ["share", "frozen", "share", "frozen"]
        );
        assert_eq!(*recovery.receipt_calls.lock().unwrap(), 2);
        let facts = recovery.facts.lock().unwrap();
        assert_eq!(facts.len(), 2);
        assert_eq!(
            facts[0].set_id,
            format!("attachment-set-legal-portal-{COMMAND_KEY}")
        );
        assert_eq!(
            facts[0].link_id,
            format!("attachment-link-legal-portal-{COMMAND_KEY}")
        );
        assert_eq!(
            facts[0].upload_id,
            format!("attachment-upload-legal-portal-{COMMAND_KEY}")
        );
        assert_eq!(
            facts[0].source_id,
            format!("attachment-attachment-upload-legal-portal-{COMMAND_KEY}")
        );
        assert_eq!(
            facts[0].object_key,
            format!("legal/c1/i1/quarantine/attachment-upload-legal-portal-{COMMAND_KEY}/original")
        );
        assert_eq!(facts[0].company_id, "c1");
        assert_eq!(facts[0].item_id, "i1");
        assert_eq!(facts[0].share_id, "s1");
        assert_eq!(facts[0].actor_id, "user-1");
        assert_eq!(facts[0].command_id, COMMAND_KEY);
        assert_eq!(facts[0].name, "Reply.pdf");
    }

    #[tokio::test]
    async fn recovery_replays_the_exact_receipt_and_refuses_conflicts() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = recovery_source(b"%PDF-1.7 payload");
        let body = b"%PDF-1.7 payload";
        let headers = HeaderMap::new();
        let mut recovery = RecoverySource::new(None);
        recovery.receipt = Some(PortalRecoveryReceipt {
            user_id: "user-1".into(),
            request_hash: recovery_digest(body),
            result_json: format!(r#"{{"id":"{COMMAND_KEY}"}}"#),
        });
        let applied = portal_upload_recovery(
            &authority,
            &source,
            &recovery,
            "TRUE",
            upload_request(&headers, body),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(
            serde_json::to_value(&applied).unwrap(),
            serde_json::json!({"id": COMMAND_KEY})
        );
        assert!(recovery.facts.lock().unwrap().is_empty());
        for receipt in [
            PortalRecoveryReceipt {
                user_id: "other".into(),
                request_hash: recovery_digest(body),
                result_json: format!(r#"{{"id":"{COMMAND_KEY}"}}"#),
            },
            PortalRecoveryReceipt {
                user_id: "user-1".into(),
                request_hash: "0".repeat(64),
                result_json: format!(r#"{{"id":"{COMMAND_KEY}"}}"#),
            },
            PortalRecoveryReceipt {
                user_id: "user-1".into(),
                request_hash: recovery_digest(body),
                result_json: r#"{"id":"different"}"#.into(),
            },
            PortalRecoveryReceipt {
                user_id: "user-1".into(),
                request_hash: recovery_digest(body),
                result_json: "not json".into(),
            },
        ] {
            let mut recovery = RecoverySource::new(None);
            recovery.receipt = Some(receipt);
            assert_eq!(
                portal_upload_recovery(
                    &authority,
                    &source,
                    &recovery,
                    "TRUE",
                    upload_request(&headers, body),
                )
                .await
                .unwrap_err()
                .code,
                "IDEMPOTENCY_CONFLICT"
            );
        }
    }

    #[tokio::test]
    async fn recovery_unproven_and_changed_witnesses_fail_closed() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = recovery_source(b"%PDF-1.7 payload");
        let body = b"%PDF-1.7 payload";
        let headers = HeaderMap::new();
        // A draft captured at the current version can still bind: no proof.
        let still_bindable = RecoverySource::new(Some(recovery_stage(body, 3)));
        assert!(
            portal_upload_recovery(
                &authority,
                &source,
                &still_bindable,
                "TRUE",
                upload_request(&headers, body),
            )
            .await
            .unwrap()
            .is_none()
        );
        // No staged draft at all: no proof.
        let absent = RecoverySource::new(None);
        assert!(
            portal_upload_recovery(
                &authority,
                &source,
                &absent,
                "TRUE",
                upload_request(&headers, body),
            )
            .await
            .unwrap()
            .is_none()
        );
        // The witness changed between the two observations.
        let mut changed = RecoverySource::new(Some(recovery_stage(body, 2)));
        changed.images = Mutex::new(vec!["before".into(), "after".into()]);
        let error = portal_upload_recovery(
            &authority,
            &source,
            &changed,
            "TRUE",
            upload_request(&headers, body),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEGAL_UPLOAD_RECOVERY_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        // Guards run before authority or any recovery read.
        let seen_before = authority.seen.lock().unwrap().len();
        let guarded = RecoverySource::new(Some(recovery_stage(body, 2)));
        assert_eq!(
            portal_upload_recovery(
                &authority,
                &source,
                &guarded,
                "TRUE",
                upload_request(&headers, b"not a pdf"),
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_INVALID"
        );
        assert_eq!(
            portal_upload_recovery(
                &authority,
                &source,
                &guarded,
                "TRUE OR 1=1",
                upload_request(&headers, body),
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        assert_eq!(authority.seen.lock().unwrap().len(), seen_before);
        assert_eq!(*guarded.receipt_calls.lock().unwrap(), 0);
    }

    struct PurchasePorts {
        mode: Option<PortalEnforcementMode>,
        missing: Option<&'static str>,
        hostile: bool,
        calls: Mutex<Vec<String>>,
    }

    const CAPABILITY_PROBE: &str =
        "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))";

    impl PurchasePorts {
        fn new(mode: PortalEnforcementMode) -> Self {
            Self {
                mode: Some(mode),
                missing: None,
                hostile: false,
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl PortalPurchasePorts for PurchasePorts {
        fn enforcement_mode(&self) -> Option<PortalEnforcementMode> {
            self.mode
        }
        fn capability_fragment(
            &self,
            company_expr: &str,
            capability: &str,
            purpose: &str,
            clock_expr: &str,
        ) -> Option<String> {
            self.calls.lock().unwrap().push(format!(
                "{company_expr}|{capability}|{purpose}|{clock_expr}"
            ));
            if self.missing == Some(capability) {
                return None;
            }
            if self.hostile {
                return Some("TRUE; DROP TABLE legal_shares".into());
            }
            Some(CAPABILITY_PROBE.into())
        }
        fn scheduled_fragment(&self, company_expr: &str) -> Option<String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("scheduled|{company_expr}"));
            Some("TRUE".into())
        }
    }

    #[test]
    fn purchase_resolution_matches_the_retired_branches_and_fails_closed() {
        use PortalEnforcementMode::{Disabled, Enforced, Shadow};
        // Open branch: resolved disabled/shadow needs no fragments at all.
        let mut ports = PurchasePorts::new(Disabled);
        ports.missing = Some("legal.documents");
        assert_eq!(
            resolve_portal_purchase_predicate(&ports, false).unwrap(),
            "TRUE"
        );
        assert!(ports.calls.lock().unwrap().is_empty());
        let ports = PurchasePorts::new(Shadow);
        assert_eq!(
            resolve_portal_purchase_predicate(&ports, false).unwrap(),
            "TRUE"
        );
        // Strict history is enforced even in disabled mode, with the exact
        // port inputs the retired predicate used.
        let ports = PurchasePorts::new(Disabled);
        let strict = resolve_strict_history_predicate(&ports).unwrap();
        let expected_fragments = PortalPurchaseFragments {
            contracts: CAPABILITY_PROBE.into(),
            matters: CAPABILITY_PROBE.into(),
            obligations: CAPABILITY_PROBE.into(),
            documents: CAPABILITY_PROBE.into(),
            access: CAPABILITY_PROBE.into(),
            scheduled: "TRUE".into(),
        };
        assert_eq!(
            strict,
            super::super::domain::portal_purchase_predicate("i", &expected_fragments).unwrap()
        );
        assert!(valid_predicate(&strict));
        assert_eq!(
            ports.calls.lock().unwrap().as_slice(),
            [
                "i.company_id|legal.contracts|history|legal_portal_purchase_clock.now_ms",
                "i.company_id|legal.matters|history|legal_portal_purchase_clock.now_ms",
                "i.company_id|legal.obligations|history|legal_portal_purchase_clock.now_ms",
                "i.company_id|legal.documents|history|legal_portal_purchase_clock.now_ms",
                "i.company_id|legal.access|history|legal_portal_purchase_clock.now_ms",
                "scheduled|i.company_id",
            ]
        );
        // Enforced mode without strict resolves the same predicate.
        let ports = PurchasePorts::new(Enforced);
        assert_eq!(
            resolve_portal_purchase_predicate(&ports, false).unwrap(),
            strict
        );
        // Missing fragment, hostile fragment and unmounted ports fail closed.
        let mut ports = PurchasePorts::new(Enforced);
        ports.missing = Some("legal.access");
        assert_eq!(
            resolve_portal_purchase_predicate(&ports, false)
                .unwrap_err()
                .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        let mut ports = PurchasePorts::new(Enforced);
        ports.hostile = true;
        assert_eq!(
            resolve_strict_history_predicate(&ports).unwrap_err().code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        assert_eq!(
            resolve_strict_history_predicate(&UnavailablePortalPurchasePorts)
                .unwrap_err()
                .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        assert_eq!(
            resolve_portal_purchase_predicate(&UnavailablePortalPurchasePorts, false)
                .unwrap_err()
                .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
    }

    struct StrictSource {
        predicates: Mutex<Vec<String>>,
    }

    impl PortalDownloadSource for StrictSource {
        fn share_full<'a>(
            &'a self,
            _: &'a PortalActor,
            _: &'a str,
            predicate: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<PortalShareFullWire>> {
            self.predicates.lock().unwrap().push(predicate.to_owned());
            Box::pin(async move { Ok(Some(full_share())) })
        }
        fn retention_frozen<'a>(&'a self, _: &'a str, _: &'a str) -> PortalFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn document<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<PortalDocumentWire>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[tokio::test]
    async fn strict_recovery_reads_the_share_under_the_enforced_predicate() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = StrictSource {
            predicates: Mutex::new(Vec::new()),
        };
        let body = b"%PDF-1.7 payload";
        let recovery = RecoverySource::new(Some(recovery_stage(body, 2)));
        let headers = HeaderMap::new();
        // Disabled mode still resolves the strict-history predicate.
        let ports = PurchasePorts::new(PortalEnforcementMode::Disabled);
        let result = portal_upload_recovery_strict(
            &authority,
            &source,
            &recovery,
            &ports,
            upload_request(&headers, body),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(matches!(result, PortalUploadRecoveryWire::NotApplied(_)));
        let seen = source.predicates.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(
            seen.iter()
                .all(|predicate| predicate != "TRUE" && valid_predicate(predicate))
        );
        drop(seen);
        // Unmounted ports fail before authority or any owner read.
        let source = StrictSource {
            predicates: Mutex::new(Vec::new()),
        };
        let recovery = RecoverySource::new(Some(recovery_stage(body, 2)));
        let seen_before = authority.seen.lock().unwrap().len();
        assert_eq!(
            portal_upload_recovery_strict(
                &authority,
                &source,
                &recovery,
                &UnavailablePortalPurchasePorts,
                upload_request(&headers, body),
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
        assert!(source.predicates.lock().unwrap().is_empty());
        assert_eq!(authority.seen.lock().unwrap().len(), seen_before);
        assert_eq!(*recovery.receipt_calls.lock().unwrap(), 0);
    }

    struct EnrollAccess(PortalEnrollInvite);
    impl PortalEnrollAccess for EnrollAccess {
        fn access<'a>(&'a self, _: &'a str) -> PortalFuture<'a, PortalEnrollInvite> {
            Box::pin(async move { Ok(self.0.clone()) })
        }
    }

    struct EnrollAttempt {
        result: Option<i64>,
        seen: Mutex<Vec<(String, i64, i64, i64)>>,
    }
    impl PortalEnrollAttempt for EnrollAttempt {
        fn attempt<'a>(
            &'a self,
            share_id: &'a str,
            at_ms: i64,
            previous_window_ms: i64,
            previous_attempts_ms: i64,
        ) -> PortalFuture<'a, Option<i64>> {
            self.seen.lock().unwrap().push((
                share_id.to_owned(),
                at_ms,
                previous_window_ms,
                previous_attempts_ms,
            ));
            Box::pin(async move { Ok(self.result) })
        }
    }

    struct EnrollAccount {
        outcome: PortalEnrollAccountOutcome,
        seen: Mutex<Vec<(String, String, String)>>,
    }
    impl PortalEnrollAccount for EnrollAccount {
        fn create<'a>(
            &'a self,
            input: PortalEnrollAccountInput<'a>,
        ) -> PortalFuture<'a, PortalEnrollAccountOutcome> {
            self.seen.lock().unwrap().push((
                input.name.to_owned(),
                input.continuation.to_owned(),
                input.token.to_owned(),
            ));
            Box::pin(async move { Ok(self.outcome.clone()) })
        }
    }

    #[derive(Default)]
    struct EnrollEmail {
        sent: Mutex<Vec<(String, String, String, String)>>,
    }
    impl PortalEnrollEmail for EnrollEmail {
        fn send<'a>(&'a self, input: &'a PortalEnrollEmailInput<'a>) -> PortalFuture<'a, ()> {
            self.sent.lock().unwrap().push((
                input.to.to_owned(),
                input.subject.to_owned(),
                input.text.to_owned(),
                input.delivery_key.to_owned(),
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    #[derive(Default)]
    struct EnrollReceipt {
        stored: Mutex<Option<(String, String, String)>>,
        lookups: Mutex<Vec<(String, String, String)>>,
        commits: Mutex<Vec<(String, String, String, i64)>>,
    }

    impl PortalEnrollReceipt for EnrollReceipt {
        fn lookup<'a>(
            &'a self,
            key: &'a str,
            fingerprint: &'a str,
            share_id: &'a str,
        ) -> PortalFuture<'a, Option<String>> {
            self.lookups.lock().unwrap().push((
                key.to_owned(),
                fingerprint.to_owned(),
                share_id.to_owned(),
            ));
            let stored = self.stored.lock().unwrap().clone();
            Box::pin(async move {
                match stored {
                    Some((saved_key, saved_fingerprint, result)) if saved_key == key => {
                        if saved_fingerprint != fingerprint {
                            return Err(BusinessError::new(
                                FailureKind::Conflict,
                                "IDEMPOTENCY_CONFLICT",
                                "This command key belongs to a different request.",
                            ));
                        }
                        Ok(Some(result))
                    }
                    _ => Ok(None),
                }
            })
        }

        fn commit<'a>(
            &'a self,
            key: &'a str,
            fingerprint: &'a str,
            share_id: &'a str,
            at_ms: i64,
        ) -> PortalFuture<'a, ()> {
            self.commits.lock().unwrap().push((
                key.to_owned(),
                fingerprint.to_owned(),
                share_id.to_owned(),
                at_ms,
            ));
            *self.stored.lock().unwrap() = Some((
                key.to_owned(),
                fingerprint.to_owned(),
                "{\"enrolled\":true}".to_owned(),
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    fn enroll_invite(email_configured: bool) -> PortalEnrollInvite {
        PortalEnrollInvite {
            slug: "acme".into(),
            share_id: "share-1".into(),
            email: "invited@example.test".into(),
            email_configured,
        }
    }

    fn enroll_body() -> Vec<u8> {
        br#"{"token":"signed.token.value","name":"  Invited Reader  ","password":"correct-password-1","extra":true}"#
            .to_vec()
    }

    #[tokio::test]
    async fn enroll_happy_path_sends_the_sensitive_verification_email() {
        let attempt = EnrollAttempt {
            result: Some(1),
            seen: Mutex::new(Vec::new()),
        };
        let account = EnrollAccount {
            outcome: PortalEnrollAccountOutcome::Created {
                verification_token: "verify-token-0123456789abcdef".into(),
                callback_url: "/legal-portal/continue?holding=acme&share=share-1".into(),
            },
            seen: Mutex::new(Vec::new()),
        };
        let email = EnrollEmail::default();
        let outcome = portal_enroll(
            &EnrollAccess(enroll_invite(true)),
            &attempt,
            &account,
            &email,
            PortalEnrollRequest {
                body: &enroll_body(),
                public_origin: "https://account.example.test",
                account_origin: Some("https://account.example.test"),
            },
            10_000_000,
        )
        .await
        .unwrap();
        assert_eq!(outcome, PortalEnrollOutcome::Enrolled);
        assert_eq!(
            attempt.seen.lock().unwrap().as_slice(),
            [("share-1".to_owned(), 10_000_000, 6_400_000, 6_400_000)].as_slice()
        );
        assert_eq!(
            account.seen.lock().unwrap().as_slice(),
            [(
                "Invited Reader".to_owned(),
                "/legal-portal/continue?holding=acme&share=share-1".to_owned(),
                "signed.token.value".to_owned(),
            )]
            .as_slice()
        );
        let sent = email.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "invited@example.test");
        assert_eq!(sent[0].1, "Verify your ERPX email");
        assert_eq!(
            sent[0].2,
            "Verify your ERPX email\n\nhttps://account.example.test/api/auth/verify-email?token=verify-token-0123456789abcdef&callbackURL=%2Flegal-portal%2Fcontinue%3Fholding%3Dacme%26share%3Dshare-1\n\nIf you did not request this, you can ignore this email."
        );
        assert_eq!(sent[0].3, "legal-enrollment-share-1-verify-token-012");
    }

    #[tokio::test]
    async fn enroll_refusals_mirror_the_retired_route() {
        let account = EnrollAccount {
            outcome: PortalEnrollAccountOutcome::Created {
                verification_token: "t".into(),
                callback_url: "u".into(),
            },
            seen: Mutex::new(Vec::new()),
        };
        let email = EnrollEmail::default();
        fn request<'a>(body: &'a [u8], account_origin: Option<&'a str>) -> PortalEnrollRequest<'a> {
            PortalEnrollRequest {
                body,
                public_origin: "https://account.example.test",
                account_origin,
            }
        }
        // Email environment not configured.
        let attempt = EnrollAttempt {
            result: Some(1),
            seen: Mutex::new(Vec::new()),
        };
        assert_eq!(
            portal_enroll(
                &EnrollAccess(enroll_invite(false)),
                &attempt,
                &account,
                &email,
                request(&enroll_body(), None),
                1,
            )
            .await
            .unwrap_err()
            .code,
            "EMAIL_NOT_CONFIGURED"
        );
        assert!(attempt.seen.lock().unwrap().is_empty());
        // Missing row and attempts above the cap both rate-limit.
        for result in [None, Some(4)] {
            let attempt = EnrollAttempt {
                result,
                seen: Mutex::new(Vec::new()),
            };
            assert_eq!(
                portal_enroll(
                    &EnrollAccess(enroll_invite(true)),
                    &attempt,
                    &account,
                    &email,
                    request(&enroll_body(), None),
                    1,
                )
                .await
                .unwrap(),
                PortalEnrollOutcome::RateLimited
            );
        }
        // Schema failure and oversized body refuse before any port runs.
        assert_eq!(
            portal_enroll(
                &EnrollAccess(enroll_invite(true)),
                &attempt,
                &account,
                &email,
                request(br#"{"token":"t","name":"n"}"#, None),
                1,
            )
            .await
            .unwrap_err()
            .code,
            "VALIDATION_FAILED"
        );
        assert_eq!(
            portal_enroll(
                &EnrollAccess(enroll_invite(true)),
                &attempt,
                &account,
                &email,
                request(&vec![b'x'; 16_001], None),
                1,
            )
            .await
            .unwrap_err()
            .code,
            "BODY_TOO_LARGE"
        );
        assert!(email.sent.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn enroll_continuation_and_account_outcomes_mirror_the_retired_route() {
        let attempt = || EnrollAttempt {
            result: Some(3),
            seen: Mutex::new(Vec::new()),
        };
        let email = EnrollEmail::default();
        let created = EnrollAccount {
            outcome: PortalEnrollAccountOutcome::Created {
                verification_token: "t".into(),
                callback_url: "u".into(),
            },
            seen: Mutex::new(Vec::new()),
        };
        // Unusable invite slug with an account origin configured: 404.
        let mut bad = enroll_invite(true);
        bad.slug = "../foreign".into();
        assert_eq!(
            portal_enroll(
                &EnrollAccess(bad.clone()),
                &attempt(),
                &created,
                &email,
                PortalEnrollRequest {
                    body: &enroll_body(),
                    public_origin: "https://account.example.test",
                    account_origin: Some("https://account.example.test"),
                },
                1,
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_INVITATION_UNAVAILABLE"
        );
        // Without an account origin the slug fallback continuation is used.
        assert_eq!(
            portal_enroll(
                &EnrollAccess(bad),
                &attempt(),
                &created,
                &email,
                PortalEnrollRequest {
                    body: &enroll_body(),
                    public_origin: "https://legacy.example.test",
                    account_origin: None,
                },
                1,
            )
            .await
            .unwrap(),
            PortalEnrollOutcome::Enrolled
        );
        assert_eq!(
            created.seen.lock().unwrap().last().unwrap().1,
            "/legal-portal/..%2Fforeign"
        );
        // Account rejection passes through; a 200 without fields refuses.
        let rejected = EnrollAccount {
            outcome: PortalEnrollAccountOutcome::Rejected {
                status: 409,
                body: "{\"error\":{}}".into(),
            },
            seen: Mutex::new(Vec::new()),
        };
        assert_eq!(
            portal_enroll(
                &EnrollAccess(enroll_invite(true)),
                &attempt(),
                &rejected,
                &email,
                PortalEnrollRequest {
                    body: &enroll_body(),
                    public_origin: "https://legacy.example.test",
                    account_origin: None,
                },
                1,
            )
            .await
            .unwrap(),
            PortalEnrollOutcome::AccountRejected {
                status: 409,
                body: "{\"error\":{}}".into()
            }
        );
        let invalid = EnrollAccount {
            outcome: PortalEnrollAccountOutcome::InvalidReply,
            seen: Mutex::new(Vec::new()),
        };
        assert_eq!(
            portal_enroll(
                &EnrollAccess(enroll_invite(true)),
                &attempt(),
                &invalid,
                &email,
                PortalEnrollRequest {
                    body: &enroll_body(),
                    public_origin: "https://legacy.example.test",
                    account_origin: None,
                },
                1,
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_ENROLLMENT_UNAVAILABLE"
        );
        // Unmounted ports fail closed.
        assert_eq!(
            portal_enroll(
                &UnavailablePortalEnrollAccess,
                &UnavailablePortalEnrollAttempt,
                &UnavailablePortalEnrollAccount,
                &UnavailablePortalEnrollEmail,
                PortalEnrollRequest {
                    body: &enroll_body(),
                    public_origin: "https://legacy.example.test",
                    account_origin: None,
                },
                1,
            )
            .await
            .unwrap_err()
            .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
    }

    fn enroll_request<'a>(body: &'a [u8]) -> PortalEnrollRequest<'a> {
        PortalEnrollRequest {
            body,
            public_origin: "https://account.example.test",
            account_origin: Some("https://account.example.test"),
        }
    }

    fn enroll_created_account() -> EnrollAccount {
        EnrollAccount {
            outcome: PortalEnrollAccountOutcome::Created {
                verification_token: "verify-token-0123456789abcdef".into(),
                callback_url: "/legal-portal/continue?holding=acme&share=share-1".into(),
            },
            seen: Mutex::new(Vec::new()),
        }
    }

    #[test]
    fn enroll_fingerprint_is_stable_and_payload_sensitive() {
        let digest = enroll_fingerprint("token-1", "Invited Reader", "correct-password-1");
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(
            digest,
            enroll_fingerprint("token-1", "Invited Reader", "correct-password-1")
        );
        assert_ne!(
            digest,
            enroll_fingerprint("token-2", "Invited Reader", "correct-password-1")
        );
        assert_ne!(
            digest,
            enroll_fingerprint("token-1", "Other Reader", "correct-password-1")
        );
        assert_ne!(
            digest,
            enroll_fingerprint("token-1", "Invited Reader", "correct-password-2")
        );
    }

    #[tokio::test]
    async fn enroll_exact_retry_replays_without_repeating_effects() {
        let attempt = EnrollAttempt {
            result: Some(1),
            seen: Mutex::new(Vec::new()),
        };
        let account = enroll_created_account();
        let email = EnrollEmail::default();
        let receipt = EnrollReceipt::default();
        let body = enroll_body();
        for _ in 0..2 {
            assert_eq!(
                portal_enroll_with_receipt(
                    &EnrollAccess(enroll_invite(true)),
                    &attempt,
                    &account,
                    &email,
                    &receipt,
                    Some("enroll-key-0001"),
                    enroll_request(&body),
                    10_000_000,
                )
                .await
                .unwrap(),
                PortalEnrollOutcome::Enrolled
            );
        }
        assert_eq!(attempt.seen.lock().unwrap().len(), 1);
        assert_eq!(account.seen.lock().unwrap().len(), 1);
        assert_eq!(email.sent.lock().unwrap().len(), 1);
        assert_eq!(receipt.lookups.lock().unwrap().len(), 2);
        let commits = receipt.commits.lock().unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].0, "enroll-key-0001");
        assert_eq!(
            commits[0].1,
            enroll_fingerprint("signed.token.value", "Invited Reader", "correct-password-1")
        );
        assert_eq!(commits[0].2, "share-1");
        assert_eq!(commits[0].3, 10_000_000);
    }

    struct ClaimedEnrollAccess(PortalEnrollInvite);

    impl PortalEnrollAccess for ClaimedEnrollAccess {
        fn access<'a>(&'a self, _: &'a str) -> PortalFuture<'a, PortalEnrollInvite> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "LEGAL_INVITATION_UNAVAILABLE",
                    "Invitation expired or already accepted.",
                ))
            })
        }

        fn access_retained<'a>(&'a self, _: &'a str) -> PortalFuture<'a, PortalEnrollInvite> {
            Box::pin(async move { Ok(self.0.clone()) })
        }
    }

    #[tokio::test]
    async fn enroll_exact_retry_replays_after_the_share_is_claimed() {
        let attempt = EnrollAttempt {
            result: Some(1),
            seen: Mutex::new(Vec::new()),
        };
        let account = enroll_created_account();
        let email = EnrollEmail::default();
        let receipt = EnrollReceipt::default();
        *receipt.stored.lock().unwrap() = Some((
            "enroll-key-0001".to_owned(),
            enroll_fingerprint("signed.token.value", "Invited Reader", "correct-password-1"),
            "{\"enrolled\":true}".to_owned(),
        ));
        let outcome = portal_enroll_with_receipt(
            &ClaimedEnrollAccess(enroll_invite(true)),
            &attempt,
            &account,
            &email,
            &receipt,
            Some("enroll-key-0001"),
            enroll_request(&enroll_body()),
            10_000_001,
        )
        .await
        .unwrap();
        assert_eq!(outcome, PortalEnrollOutcome::Enrolled);
        assert!(attempt.seen.lock().unwrap().is_empty());
        assert!(account.seen.lock().unwrap().is_empty());
        assert!(email.sent.lock().unwrap().is_empty());
        assert_eq!(receipt.lookups.lock().unwrap().len(), 1);
        let conflict = portal_enroll_with_receipt(
            &ClaimedEnrollAccess(enroll_invite(true)),
            &attempt,
            &account,
            &email,
            &receipt,
            Some("enroll-key-0001"),
            enroll_request(
                br#"{"token":"signed.token.value","name":"Invited Reader","password":"correct-password-2"}"#,
            ),
            10_000_002,
        )
        .await
        .unwrap_err();
        assert_eq!(conflict.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(conflict.kind, FailureKind::Conflict);
        assert!(attempt.seen.lock().unwrap().is_empty());
        assert!(account.seen.lock().unwrap().is_empty());
        assert!(email.sent.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn enroll_key_reuse_with_a_different_password_conflicts() {
        let attempt = EnrollAttempt {
            result: Some(1),
            seen: Mutex::new(Vec::new()),
        };
        let account = enroll_created_account();
        let email = EnrollEmail::default();
        let receipt = EnrollReceipt::default();
        assert_eq!(
            portal_enroll_with_receipt(
                &EnrollAccess(enroll_invite(true)),
                &attempt,
                &account,
                &email,
                &receipt,
                Some("enroll-key-0001"),
                enroll_request(&enroll_body()),
                10_000_000,
            )
            .await
            .unwrap(),
            PortalEnrollOutcome::Enrolled
        );
        let error = portal_enroll_with_receipt(
            &EnrollAccess(enroll_invite(true)),
            &attempt,
            &account,
            &email,
            &receipt,
            Some("enroll-key-0001"),
            enroll_request(
                br#"{"token":"signed.token.value","name":"Invited Reader","password":"correct-password-2"}"#,
            ),
            10_000_001,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(attempt.seen.lock().unwrap().len(), 1);
        assert_eq!(account.seen.lock().unwrap().len(), 1);
        assert_eq!(email.sent.lock().unwrap().len(), 1);
        assert_eq!(receipt.commits.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn enroll_without_a_key_skips_the_receipt_and_a_key_fails_closed_without_one() {
        let attempt = EnrollAttempt {
            result: Some(1),
            seen: Mutex::new(Vec::new()),
        };
        let account = enroll_created_account();
        let email = EnrollEmail::default();
        let body = enroll_body();
        let make_request = || PortalEnrollRequest {
            body: &body,
            public_origin: "https://account.example.test",
            account_origin: Some("https://account.example.test"),
        };
        assert_eq!(
            portal_enroll_with_receipt(
                &EnrollAccess(enroll_invite(true)),
                &attempt,
                &account,
                &email,
                &UnavailablePortalEnrollReceipt,
                None,
                make_request(),
                10_000_000,
            )
            .await
            .unwrap(),
            PortalEnrollOutcome::Enrolled
        );
        let refused = EnrollAttempt {
            result: Some(1),
            seen: Mutex::new(Vec::new()),
        };
        let refused_account = enroll_created_account();
        let error = portal_enroll_with_receipt(
            &EnrollAccess(enroll_invite(true)),
            &refused,
            &refused_account,
            &email,
            &UnavailablePortalEnrollReceipt,
            Some("enroll-key-0001"),
            make_request(),
            10_000_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_UNAVAILABLE");
        assert!(refused.seen.lock().unwrap().is_empty());
        assert!(refused_account.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn enroll_account_rejection_is_not_stored_as_a_receipt() {
        let attempt = EnrollAttempt {
            result: Some(1),
            seen: Mutex::new(Vec::new()),
        };
        let account = EnrollAccount {
            outcome: PortalEnrollAccountOutcome::Rejected {
                status: 409,
                body: "{\"error\":{}}".into(),
            },
            seen: Mutex::new(Vec::new()),
        };
        let email = EnrollEmail::default();
        let receipt = EnrollReceipt::default();
        let body = enroll_body();
        for _ in 0..2 {
            assert_eq!(
                portal_enroll_with_receipt(
                    &EnrollAccess(enroll_invite(true)),
                    &attempt,
                    &account,
                    &email,
                    &receipt,
                    Some("enroll-key-0001"),
                    PortalEnrollRequest {
                        body: &body,
                        public_origin: "https://account.example.test",
                        account_origin: Some("https://account.example.test"),
                    },
                    10_000_000,
                )
                .await
                .unwrap(),
                PortalEnrollOutcome::AccountRejected {
                    status: 409,
                    body: "{\"error\":{}}".into()
                }
            );
        }
        assert!(receipt.commits.lock().unwrap().is_empty());
        assert_eq!(receipt.lookups.lock().unwrap().len(), 2);
        assert_eq!(account.seen.lock().unwrap().len(), 2);
        assert!(email.sent.lock().unwrap().is_empty());
    }

    #[derive(Default)]
    struct ContinueSource {
        found: Mutex<Option<String>>,
        seen: Mutex<Vec<String>>,
    }

    impl PortalContinueSource for ContinueSource {
        fn recheck<'a>(
            &'a self,
            actor: &'a PortalActor,
            context_key: &'a str,
            share_id: &'a str,
        ) -> PortalFuture<'a, Option<String>> {
            self.seen.lock().unwrap().push(format!(
                "{}:{}:{}:{}",
                actor.user_id, actor.email, context_key, share_id
            ));
            let found = self.found.lock().unwrap().clone();
            Box::pin(async move { Ok(found) })
        }
    }

    struct FailingAuthority;

    impl PortalAuthority for FailingAuthority {
        fn verify<'a>(&'a self, _: PortalVerifyRequest<'a>) -> PortalFuture<'a, PortalVerified> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in required.",
                ))
            })
        }
    }

    fn continue_request<'a>(
        headers: &'a HeaderMap,
        share_id: Option<&'a str>,
    ) -> PortalContinueRequest<'a> {
        PortalContinueRequest {
            host: "legal.example.test",
            holding_slug: "acme",
            headers,
            share_id,
        }
    }

    #[tokio::test]
    async fn continue_mirrors_the_retired_recheck() {
        let authority = Authority {
            seen: Mutex::new(Vec::new()),
        };
        let source = ContinueSource {
            found: Mutex::new(Some("share-1".into())),
            seen: Mutex::new(Vec::new()),
        };
        let headers = headers();
        let target = portal_continue(
            &authority,
            &source,
            continue_request(&headers, Some("share-1")),
        )
        .await
        .unwrap();
        assert_eq!(target, "/legal-portal/acme?share=share-1");
        assert_eq!(
            source.seen.lock().unwrap().as_slice(),
            ["user-1:reader@example.test:holding-1:share-1"]
        );
        // Missing or empty share is the retired 422, before authority
        // work: a failing authority still answers 422, and the recheck
        // source is never consulted.
        for share_id in [None, Some("")] {
            let error = portal_continue(
                &FailingAuthority,
                &source,
                continue_request(&headers, share_id),
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "INVALID_INVITATION_RETURN");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        assert_eq!(source.seen.lock().unwrap().len(), 1);
        // With a share present the authority failure propagates.
        let error = portal_continue(
            &FailingAuthority,
            &source,
            continue_request(&headers, Some("share-1")),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        // A gone share is the retired 404; the unmounted source fails
        // closed as unavailable.
        let gone = ContinueSource::default();
        let error = portal_continue(&authority, &gone, continue_request(&headers, Some("gone")))
            .await
            .unwrap_err();
        assert_eq!(error.code, "LEGAL_SHARE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.message, "This share expired or is unavailable.");
        let error = portal_continue(
            &authority,
            &UnavailablePortalContinueSource,
            continue_request(&headers, Some("share-1")),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}
