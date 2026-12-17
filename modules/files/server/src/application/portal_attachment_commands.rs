//! Files-owned command port for the customer-portal attachment routes.
//!
//! The customer-360 crate owns the portal HTTP router and the verified
//! session/binding resolution, and defines its
//! `application::PortalAttachmentCommands` trait over the synthetic work
//! actor below. That crate must not depend on Files, and Files must not
//! depend on it, so this module is the Files-side mirror of that exact port:
//! identical method names and arguments, with Files-local body/actor types
//! that are field-for-field the customer-360 shapes. Composition binds the
//! two with a thin field-copy adapter (see `public::portal_attachment_commands`).
//!
//! Semantics mirror the retired TS portal flow
//! (`portalAttachmentCommandForRequest`, `portalAttachmentMetadataReadForRequest`,
//! `completeAttachmentUploadForRequest` on the generic Files service, plus the
//! portal route's reservation re-read in `customerPortalUploadRequest`):
//! `reserve_file` replies carry `uploadIntentId`; `upload` resolves the
//! reservation first (`UPLOAD_NOT_FOUND`), requires the exact reserved media
//! type (`UPLOAD_TYPE`, from both the content type and the detected bytes)
//! and the exact declared size (`UPLOAD_SIZE`); create/reserve/withdraw
//! honor the idempotency key; withdraw records the trimmed reason. Every
//! malformed work actor, body or reservation fact fails closed.
use crate::domain::attachment_read::AttachmentTargetScope;
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type PortalAttachmentCommandsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub const PORTAL_TARGET_TYPE: &str = "customer_access_binding";
pub const PORTAL_PURPOSE_KEY: &str = "customer_support_evidence";
pub const PORTAL_COMPONENT_KIND: &str = "action";
pub const UPLOAD_MAX_BYTES: i64 = 10 * 1024 * 1024;
pub const CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE: &str =
    "CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE";

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE,
        "The customer file backend is unavailable.",
    )
}

/// The synthetic external-customer work actor for one verified binding,
/// field-for-field the customer-360 `PortalAttachmentWorkActor` subset the
/// retired `customerPortalWorkContext` produced: the session user, the
/// lowercased email, the binding company, and assignment
/// `customer-portal:{binding_id}` with role `external_customer`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalAttachmentWorkActor {
    pub user_id: String,
    pub email: String,
    pub company_id: String,
    pub binding_id: String,
    pub assignment_id: String,
    pub role: String,
}

fn scalars(value: &str) -> usize {
    value.chars().count()
}

fn bounded_id(value: &str, maximum: usize) -> bool {
    (1..=maximum).contains(&scalars(value)) && !value.chars().any(char::is_control)
}

/// Fail-closed shape check for a synthetic work actor. Composition must
/// already have rechecked the verified session and binding scope; this
/// check only refuses actors that cannot be the synthetic customer actor
/// for the named binding (staff actors, foreign assignments, drifted
/// company/identity fields), never converts one into authority.
pub fn valid_work_actor(work: &PortalAttachmentWorkActor) -> Result<(), BusinessError> {
    let valid = bounded_id(&work.user_id, 200)
        && bounded_id(&work.company_id, 200)
        && bounded_id(&work.binding_id, 180)
        && !work.email.is_empty()
        && work.email.chars().count() <= 320
        && !work.email.chars().any(char::is_control)
        && work.email == work.email.to_lowercase()
        && work.assignment_id == format!("customer-portal:{}", work.binding_id)
        && work.role == "external_customer";
    if valid {
        Ok(())
    } else {
        Err(BusinessError::invalid(
            "ATTACHMENT_ACTOR_INVALID",
            "Use the verified customer file actor.",
        ))
    }
}

/// Strict create-set body, field-for-field the customer-360
/// `PortalCreateSetBody` (serde field names already match the wire).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortalCreateSetBody {
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
}

/// The retired create-set literals and bounds, rechecked at the Files
/// boundary exactly as the router checked them.
pub fn valid_create_set_body(body: &PortalCreateSetBody) -> bool {
    body.target_type == PORTAL_TARGET_TYPE
        && body.purpose_key == PORTAL_PURPOSE_KEY
        && body.component_kind == PORTAL_COMPONENT_KIND
        && bounded_id(&body.target_id, 180)
        && body
            .component_ref
            .as_ref()
            .is_none_or(|value| scalars(value) <= 180)
        && (1..=9_007_199_254_740_991).contains(&body.expected_target_version)
}

/// Strict reserve-file body, field-for-field the customer-360
/// `PortalReserveFileBody`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortalReserveFileBody {
    pub filename: String,
    pub media_type: String,
    pub bytes: i64,
    pub caption: Option<String>,
}

/// The retired reserve-file bounds, rechecked at the Files boundary.
pub fn valid_reserve_file_body(body: &PortalReserveFileBody) -> bool {
    (1..=255).contains(&scalars(&body.filename))
        && (1..=100).contains(&scalars(&body.media_type))
        && (1..=UPLOAD_MAX_BYTES).contains(&body.bytes)
        && body
            .caption
            .as_ref()
            .is_none_or(|value| scalars(value) <= 1000)
}

/// Files-owned command port for the set/link/upload portal routes. Each
/// method receives the already-resolved synthetic work actor (binding
/// authority was rechecked by the customer-360 use cases) and returns the
/// Files DTO as JSON, exactly like the retired routes forwarded the Files
/// service result.
pub trait PortalAttachmentCommands: Send + Sync {
    fn sets_metadata<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        target_id: &'a str,
        expected_target_version: Option<i64>,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value>;

    fn link_status<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        link_id: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value>;

    fn create_set<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        body: &'a PortalCreateSetBody,
        key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value>;

    fn reserve_file<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        set_id: &'a str,
        body: &'a PortalReserveFileBody,
        key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value>;

    fn withdraw<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value>;

    fn upload<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value>;
}

/// Fail-closed [`PortalAttachmentCommands`] for owners that have no Files
/// store bound: every command is the 503 backend-unavailable error and
/// nothing is written.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailablePortalAttachmentCommands;

impl PortalAttachmentCommands for UnavailablePortalAttachmentCommands {
    fn sets_metadata<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _target_id: &'a str,
        _expected_target_version: Option<i64>,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn link_status<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _link_id: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn create_set<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _body: &'a PortalCreateSetBody,
        _key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn reserve_file<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _set_id: &'a str,
        _body: &'a PortalReserveFileBody,
        _key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn withdraw<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _link_id: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn upload<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _upload_id: &'a str,
        _content_type: Option<&'a str>,
        _bytes: &'a [u8],
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
}

/// Exact owning-record facts presented to the composition authority port.
/// The binding id is the target id for every portal command (sets are
/// created on the binding itself; set/link/upload were already resolved
/// to their owning binding by the customer-360 use cases).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalAttachmentTargetFacts<'a> {
    pub user_id: &'a str,
    pub email: &'a str,
    pub company_id: &'a str,
    pub binding_id: &'a str,
    pub assignment_id: &'a str,
    pub role: &'a str,
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub purpose_key: &'a str,
    pub component_kind: &'a str,
}

/// Exact Facts presented to the composition withdraw authority. Mirrors
/// the generic `WithdrawTarget` the Files withdraw adapter already uses,
/// plus the synthetic customer identity it must recheck.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalWithdrawFacts<'a> {
    pub user_id: &'a str,
    pub email: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub binding_id: &'a str,
    pub assignment_id: &'a str,
    pub role: &'a str,
    pub link_id: &'a str,
    pub set_id: &'a str,
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub purpose_key: &'a str,
    pub component_kind: &'a str,
    pub expected_target_version: i64,
    pub created_by: &'a str,
}

/// Composition-owned authority for the portal commands, called on the
/// caller's serializable unit. The production binding is the Files
/// dispatcher (`authorize_attachment_target`) with the portal-binding
/// facts port; it must recheck the verified binding (user, lowercased
/// email, binding id, company, live window) and fail closed with the
/// owner error, never a guessed scope.
pub trait PortalAttachmentAuthority: Send + Sync {
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a PortalAttachmentTargetFacts<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError>;

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a PortalAttachmentTargetFacts<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError>;

    /// Withdraw authority, invoked before the Files row lock and again
    /// while the link/set rows are locked (the stale-authority fence),
    /// exactly like the generic withdraw port.
    fn authorize_withdraw<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a PortalWithdrawFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    /// Company storage ceiling in bytes for the reserve quota
    /// (`readBetaPolicy20`); `None` means no recorded ceiling, matching
    /// the TS `?? Number.MAX_SAFE_INTEGER` fallback.
    fn storage_limit<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<i64>, BusinessError> {
        let _ = (c, company_id);
        Box::pin(async move { Ok(None) })
    }

    /// Scanner/preview intake readiness for the effective V2 flag, as the
    /// generic create port requires. Composition computes it from the
    /// retained probes; a port that cannot prove readiness must refuse.
    fn intake_readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<
        'a,
        crate::adapters::attachment_create_set_use_cases::AttachmentIntakeReadiness,
        BusinessError,
    >;
}

/// Outcome of one exclusive quarantine put.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalAttachmentPutOutcome {
    /// The object did not exist and was stored.
    Stored,
    /// The identical bytes (same checksum) were already stored.
    AlreadyStored,
}

/// Quarantine object writer port. `put_once` stores only when the key is
/// absent (`onlyIf: etagDoesNotMatch: "*"`) and succeeds as
/// [`PortalAttachmentPutOutcome::AlreadyStored`] only when the existing
/// object's checksum equals the supplied one; any other existing bytes
/// are an error, never an overwrite.
pub trait PortalAttachmentQuarantineWriter: Send + Sync {
    fn put_once<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        media_type: &'a str,
        checksum_sha256: &'a str,
        now: i64,
    ) -> PortalAttachmentCommandsFuture<'a, PortalAttachmentPutOutcome>;
}

/// The portal upload preflight, in the retired order: the request content
/// type must exactly match the reserved media type (the portal route
/// compared the first `content-type` segment, trimmed and lowercased;
/// an absent header never matches), then the exact declared size, then
/// the detected signature type. Returns the sha256 checksum on success.
pub fn upload_preflight(
    reserved_media_type: &str,
    declared_bytes: i64,
    content_type: Option<&str>,
    bytes: &[u8],
) -> Result<String, BusinessError> {
    let header_media = content_type.map(|value| {
        value
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_lowercase()
    });
    if header_media.as_deref() != Some(reserved_media_type) {
        return Err(BusinessError::invalid(
            "UPLOAD_TYPE",
            "Content-Type must match the reserved file type.",
        ));
    }
    crate::domain::field_visit_upload::validate_field_upload_bytes(
        reserved_media_type,
        declared_bytes,
        bytes,
    )
}

/// The reserve reply DTO. The customer-360 router requires a non-empty
/// `uploadIntentId` and inserts the portal `uploadUrl` itself; the
/// generic TS service also returned `attachmentLinkId` and `expiresAt`.
pub fn reserve_reply(
    upload_intent_id: &str,
    attachment_link_id: &str,
    expires_at: i64,
) -> serde_json::Value {
    serde_json::json!({
        "uploadIntentId": upload_intent_id,
        "attachmentLinkId": attachment_link_id,
        "expiresAt": expires_at,
    })
}

/// The upload-completion reply DTO, field-for-field the generic TS
/// `completeAttachmentUpload` result.
pub fn upload_reply(
    upload_intent_id: &str,
    attachment_link_id: &str,
    source_id: &str,
    state: &str,
) -> serde_json::Value {
    serde_json::json!({
        "uploadIntentId": upload_intent_id,
        "attachmentLinkId": attachment_link_id,
        "sourceId": source_id,
        "state": state,
        "status": "scan_pending",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> PortalAttachmentWorkActor {
        PortalAttachmentWorkActor {
            user_id: "customer-1".into(),
            email: "customer@example.test".into(),
            company_id: "company-1".into(),
            binding_id: "binding-1".into(),
            assignment_id: "customer-portal:binding-1".into(),
            role: "external_customer".into(),
        }
    }

    #[test]
    fn work_actor_requires_the_synthetic_customer_shape() {
        assert!(valid_work_actor(&work()).is_ok());
        for mutate in [
            |actor: &mut PortalAttachmentWorkActor| actor.role = "staff".into(),
            |actor: &mut PortalAttachmentWorkActor| {
                actor.assignment_id = "customer-portal:binding-2".into()
            },
            |actor: &mut PortalAttachmentWorkActor| actor.assignment_id = "grant-1".into(),
            |actor: &mut PortalAttachmentWorkActor| actor.email = "Customer@Example.Test".into(),
            |actor: &mut PortalAttachmentWorkActor| actor.email = String::new(),
            |actor: &mut PortalAttachmentWorkActor| actor.user_id = String::new(),
            |actor: &mut PortalAttachmentWorkActor| actor.company_id = String::new(),
            |actor: &mut PortalAttachmentWorkActor| actor.binding_id = String::new(),
        ] {
            let mut actor = work();
            mutate(&mut actor);
            let error = valid_work_actor(&actor).unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_ACTOR_INVALID", "{actor:?}");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn create_and_reserve_bodies_recheck_the_retired_literals_and_bounds() {
        let create = PortalCreateSetBody {
            target_type: PORTAL_TARGET_TYPE.into(),
            target_id: "binding-1".into(),
            component_kind: PORTAL_COMPONENT_KIND.into(),
            component_ref: None,
            purpose_key: PORTAL_PURPOSE_KEY.into(),
            expected_target_version: 2,
        };
        assert!(valid_create_set_body(&create));
        let mut wrong = create.clone();
        wrong.purpose_key = "other".into();
        assert!(!valid_create_set_body(&wrong));
        let mut wrong = create;
        wrong.expected_target_version = 0;
        assert!(!valid_create_set_body(&wrong));

        let reserve = PortalReserveFileBody {
            filename: "a.txt".into(),
            media_type: "text/plain".into(),
            bytes: 4,
            caption: None,
        };
        assert!(valid_reserve_file_body(&reserve));
        let mut wrong = reserve.clone();
        wrong.bytes = UPLOAD_MAX_BYTES + 1;
        assert!(!valid_reserve_file_body(&wrong));
        let mut wrong = reserve;
        wrong.filename = String::new();
        assert!(!valid_reserve_file_body(&wrong));
    }

    #[test]
    fn upload_preflight_checks_content_type_size_then_detected_type() {
        let csv = b"a,b\n1,2\n";
        let checksum =
            upload_preflight("text/csv", csv.len() as i64, Some("text/csv"), csv).unwrap();
        assert_eq!(checksum.len(), 64);
        // A charset parameter is the same media type, as the route split it.
        assert!(
            upload_preflight(
                "text/csv",
                csv.len() as i64,
                Some("text/csv; charset=utf-8"),
                csv
            )
            .is_ok()
        );
        let error = upload_preflight("text/csv", csv.len() as i64, None, csv).unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");
        assert_eq!(
            error.message,
            "Content-Type must match the reserved file type."
        );
        let error =
            upload_preflight("text/csv", csv.len() as i64, Some("text/plain"), csv).unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");
        let error =
            upload_preflight("text/csv", csv.len() as i64 + 1, Some("text/csv"), csv).unwrap_err();
        assert_eq!(error.code, "UPLOAD_SIZE");
        // Bytes that do not carry the reserved signature never pass, even
        // when the header and size are exact.
        let error = upload_preflight(
            "application/pdf",
            csv.len() as i64,
            Some("application/pdf"),
            csv,
        )
        .unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");
        assert_eq!(
            error.message,
            "The file contents do not match the selected type."
        );
    }

    #[test]
    fn reserve_and_upload_replies_carry_the_retired_fields() {
        assert_eq!(
            reserve_reply("up-1", "link-1", 42),
            serde_json::json!({
                "uploadIntentId": "up-1",
                "attachmentLinkId": "link-1",
                "expiresAt": 42,
            })
        );
        assert_eq!(
            upload_reply("up-1", "link-1", "attachment-up-1", "quarantined"),
            serde_json::json!({
                "uploadIntentId": "up-1",
                "attachmentLinkId": "link-1",
                "sourceId": "attachment-up-1",
                "state": "quarantined",
                "status": "scan_pending",
            })
        );
    }

    #[tokio::test]
    async fn unavailable_commands_fail_closed_on_every_method() {
        let commands = UnavailablePortalAttachmentCommands;
        let work = work();
        let create = PortalCreateSetBody {
            target_type: PORTAL_TARGET_TYPE.into(),
            target_id: "binding-1".into(),
            component_kind: PORTAL_COMPONENT_KIND.into(),
            component_ref: None,
            purpose_key: PORTAL_PURPOSE_KEY.into(),
            expected_target_version: 2,
        };
        let reserve = PortalReserveFileBody {
            filename: "a.txt".into(),
            media_type: "text/plain".into(),
            bytes: 4,
            caption: None,
        };
        let errors = [
            commands.sets_metadata(&work, "binding-1", Some(2)).await,
            commands.link_status(&work, "link-1").await,
            commands.create_set(&work, &create, "cmd-0001").await,
            commands
                .reserve_file(&work, "set-1", &reserve, "cmd-0001")
                .await,
            commands
                .withdraw(&work, "link-1", "duplicate", "cmd-0001")
                .await,
            commands
                .upload(&work, "up-1", Some("text/plain"), b"data")
                .await,
        ];
        for result in errors {
            let error = result.unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(
                error.code,
                CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE
            );
            assert_eq!(error.message, "The customer file backend is unavailable.");
        }
    }
}
