//! Owner ports and the bounded create flow for native media publications.
//!
//! The router never sees SQL or object-store keys. It parses the request, the
//! application resolves the source owner and replay identity, and the Postgres
//! adapter owns the transaction that stores bytes and writes publication rows.

use std::{future::Future, pin::Pin, sync::Arc};

use erpx_platform_shared_server::public::BusinessError;

use crate::domain::attachment_policy::attachment_policy;

use super::domain::{CreatePublicationInput, PublicationList, PublicationRow, stable_id};

pub type PublicationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The preview source row required to publish. Selected by the owner adapter in
/// one company-scoped statement; no caller can name a relation or predicate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceLink {
    pub id: String,
    pub attachment_id: String,
    pub preview_object_key: String,
    pub media_type: String,
    pub target_type: String,
    pub target_id: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub source_state: String,
}

/// A stored object returned by the FileStore port.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicationObject {
    pub bytes: Vec<u8>,
    pub media_type: String,
    /// Already-quoted HTTP ETag for the wire (`ETag` response header). This
    /// is the manifest `erpx-sha256` the store read at HEAD, quoted exactly
    /// as TS `httpEtag` (`minio.ts:57`): `"${etag}"` where `etag` is the
    /// `erpx-sha256` manifest value, not the S3 object ETag. The S3 ETag
    /// stays internal to the store's `If-Match` precondition.
    pub etag: String,
}

/// Object-store port. `put_once` has the retired `onlyIf.etagDoesNotMatch:"*"`
/// semantic: a key already holding identical bytes is a successful replay,
/// a key holding different bytes is a conflict. Implementations must enforce
/// this without trusting a caller-supplied key.
pub trait PublicationFileStore: Send + Sync {
    fn get(&self, key: &str) -> PublicationFuture<'_, Option<PublicationObject>>;
    fn put_once(
        &self,
        key: &str,
        bytes: &[u8],
        media_type: &str,
        checksum: &str,
    ) -> PublicationFuture<'_, ()>;
}

/// Owner database port. Every method is executed entirely inside this crate.
pub trait PublicationStore: Send + Sync {
    fn list(
        &self,
        company: &str,
        target_type: &str,
        target_id: &str,
        can_manage: bool,
    ) -> PublicationFuture<'_, PublicationList>;
    fn source(&self, company: &str, link_id: &str) -> PublicationFuture<'_, Option<SourceLink>>;
    fn publication(&self, company: &str, id: &str)
    -> PublicationFuture<'_, Option<PublicationRow>>;
    fn create(
        &self,
        files: std::sync::Arc<dyn PublicationFileStore>,
        request: &PreparedCreate,
    ) -> PublicationFuture<'_, PublicationRow>;
}

/// Bridge-derived actor facts for one publication list. Every field is extracted
/// by `http::list` from a unique bridge-injected header (the dev proxy strips all
/// browser `x-erpx-*`); no field is caller- or browser-supplied, and no privilege
/// is asserted by a header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicationActor {
    pub company_id: String,
    pub user_id: String,
    pub holding_id: String,
    pub assignment_id: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub modules: Vec<String>,
}

/// Per-request environment lookup (TS `process.env` default), injected so tests
/// never mutate process env.
pub type PublicationEnvironment = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Owner publish-probe port for `canManage` (retained
/// `publicationTargetPolicy(..., "publish")` inside `listAttachmentPublications`).
///
/// Contract:
/// * `Ok(true)` — publish authorization succeeds for this exact target.
/// * `Ok(false)` — publish authorization denies with Forbidden (403) only.
///   The 403→`false` mapping is owned by the adapter implementation, not here.
/// * `Err(e)` — any other failure (missing assignment, unsupported target,
///   unavailable); the caller propagates it and returns no rows.
pub trait PublicationManagePort: Send + Sync {
    fn can_manage<'a>(
        &'a self,
        actor: &'a PublicationActor,
        target_type: &'a str,
        target_id: &'a str,
        now: i64,
    ) -> PublicationFuture<'a, bool>;

    /// Read authorization for the list root (TS
    /// `publicationTargetPolicy(..., "read")` gate): an unauthorized
    /// reader is refused before any row is listed. The default delegates
    /// to `can_manage` (publish-authorized actors may read); composition
    /// overrides with the dispatcher read operation.
    fn can_read<'a>(
        &'a self,
        actor: &'a PublicationActor,
        target_type: &'a str,
        target_id: &'a str,
        now: i64,
    ) -> PublicationFuture<'a, bool> {
        self.can_manage(actor, target_type, target_id, now)
    }
}

/// Read probe for the list handler: no read-only short-circuit — TS runs
/// the read policy in every posture.
pub async fn resolve_can_read(
    port: &dyn PublicationManagePort,
    actor: &PublicationActor,
    target_type: &str,
    target_id: &str,
    now: i64,
) -> Result<bool, BusinessError> {
    port.can_read(actor, target_type, target_id, now).await
}

/// Retained derivation: read-only posture forces `false` without probing;
/// otherwise the port decides.
pub async fn resolve_can_manage(
    port: &dyn PublicationManagePort,
    actor: &PublicationActor,
    target_type: &str,
    target_id: &str,
    read_only: bool,
    now: i64,
) -> Result<bool, BusinessError> {
    if read_only {
        return Ok(false);
    }
    port.can_manage(actor, target_type, target_id, now).await
}

/// Transport facts collected by the HTTP adapter, already origin/key checked.
#[derive(Clone, Debug)]
pub struct CreateRequest {
    pub company: String,
    pub user: String,
    pub holding_id: String,
    pub input: CreatePublicationInput,
    pub key: String,
    pub now: i64,
}

/// Validated, replay-scoped facts handed to the transactional owner adapter.
#[derive(Clone, Debug)]
pub struct PreparedCreate {
    pub id: String,
    pub company: String,
    pub user: String,
    pub holding_id: String,
    pub input: CreatePublicationInput,
    pub key: String,
    pub now: i64,
    pub source: SourceLink,
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::NotFound,
        code,
        message,
    )
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Conflict,
        code,
        message,
    )
}

/// Publish denial after the source-target authorization probe. Mirrors the
/// retained TS `authorizeTarget(..., "publish")` Forbidden collapse for this
/// route (same code/message as the HTTP layer's `publish_forbidden`).
fn publish_forbidden() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Forbidden,
        "ATTACHMENT_FORBIDDEN",
        "Your current assignment cannot access files for this record.",
    )
}

/// Complete create flow without the publish-authorization probe (direct
/// owner callers and the Postgres integration test). The HTTP layer uses
/// [`create_publication_authorized`], which inserts the TS
/// `authorizeTarget(actor, policy, source_target_id, "publish")` step
/// between the policy check and the target-mismatch check.
pub async fn create_publication(
    store: &dyn PublicationStore,
    files: std::sync::Arc<dyn PublicationFileStore>,
    request: CreateRequest,
) -> Result<PublicationRow, BusinessError> {
    create_inner(store, files, None, request).await
}

/// Complete create flow with publish authorization on the SOURCE target,
/// in retained TS order: source read, policy resolution and publication
/// flag, `authorizeTarget("publish")`, target mismatch, replay, write.
pub async fn create_publication_authorized(
    store: &dyn PublicationStore,
    files: std::sync::Arc<dyn PublicationFileStore>,
    manage: &dyn PublicationManagePort,
    actor: &PublicationActor,
    request: CreateRequest,
) -> Result<PublicationRow, BusinessError> {
    create_inner(store, files, Some((manage, actor)), request).await
}

/// Retained create flow. Preconditions are external to the transaction; the
/// adapter repeats the idempotency check under the owner advisory lock.
async fn create_inner(
    store: &dyn PublicationStore,
    files: std::sync::Arc<dyn PublicationFileStore>,
    authorization: Option<(&dyn PublicationManagePort, &PublicationActor)>,
    request: CreateRequest,
) -> Result<PublicationRow, BusinessError> {
    let source = store
        .source(&request.company, &request.input.source_link_id)
        .await?
        .ok_or_else(|| {
            not_found(
                "PUBLICATION_SOURCE_NOT_FOUND",
                "Choose an available image with a sanitized preview.",
            )
        })?;
    if source.source_state != "available" || source.preview_object_key.is_empty() {
        return Err(not_found(
            "PUBLICATION_SOURCE_NOT_FOUND",
            "Choose an available image with a sanitized preview.",
        ));
    }
    // TS `attachmentPolicy(source triple)` + `policy.publication` gate: an
    // unregistered triple fails closed with `ATTACHMENT_POLICY_UNKNOWN`
    // from the registry lookup itself; a registered non-publishing purpose
    // answers `PUBLICATION_NOT_ALLOWED`. The full owner registry is the
    // single source for both outcomes (no hardcoded subset).
    let policy = attachment_policy(
        &source.target_type,
        &source.purpose_key,
        &source.component_kind,
    )?;
    if !policy.publication {
        return Err(invalid(
            "PUBLICATION_NOT_ALLOWED",
            "This file purpose cannot be published.",
        ));
    }
    // TS `authorizeTarget(actor, policy, source_target_id, "publish")`
    // runs here: after the policy gate, before the mismatch check, and
    // against the SOURCE target (never the caller-claimed input target).
    // Write posture was already enforced by the HTTP layer, so the
    // read-only short-circuit is `false`.
    if let Some((manage, actor)) = authorization {
        let can_manage = resolve_can_manage(
            manage,
            actor,
            &source.target_type,
            &source.target_id,
            false,
            request.now,
        )
        .await?;
        if !can_manage {
            return Err(publish_forbidden());
        }
    }
    if request.input.target_type != source.target_type
        || request.input.target_id != source.target_id
    {
        return Err(invalid(
            "PUBLICATION_TARGET_MISMATCH",
            "Published media must remain attached to its authorized source owner.",
        ));
    }
    let id = stable_id(&request.company, &request.user, &request.key);
    if let Some(existing) = store.publication(&request.company, &id).await? {
        if existing.source_link_id != request.input.source_link_id
            || existing.target_type != request.input.target_type
            || existing.target_id != request.input.target_id
            || existing.alt_text != request.input.alt_text
            || existing.ordinal != request.input.ordinal
        {
            return Err(conflict(
                "IDEMPOTENCY_CONFLICT",
                "This command key was already used for another publication.",
            ));
        }
        return Ok(existing);
    }
    store
        .create(
            files,
            &PreparedCreate {
                id,
                company: request.company,
                user: request.user,
                holding_id: request.holding_id,
                input: request.input,
                key: request.key,
                now: request.now,
                source,
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_media_publications::domain::CreatePublicationInput;

    fn inputs() -> CreateRequest {
        CreateRequest {
            company: "company-1".into(),
            user: "user-1".into(),
            holding_id: "holding-1".into(),
            input: CreatePublicationInput {
                source_link_id: "link-1".into(),
                target_type: "holding_brand".into(),
                target_id: "acme".into(),
                alt_text: "Acme mark".into(),
                ordinal: 0,
            },
            key: "key-00000001".into(),
            now: 1_760_000_000_000,
        }
    }

    fn source() -> SourceLink {
        SourceLink {
            id: "link-1".into(),
            attachment_id: "attachment-1".into(),
            preview_object_key: "holding-1/quarantine/upload-1/original".into(),
            media_type: "image/webp".into(),
            target_type: "holding_brand".into(),
            target_id: "acme".into(),
            purpose_key: "primary".into(),
            component_kind: "publication".into(),
            source_state: "available".into(),
        }
    }

    fn row(id: &str) -> PublicationRow {
        PublicationRow {
            id: id.into(),
            company_id: Some("company-1".into()),
            source_link_id: "link-1".into(),
            target_type: "holding_brand".into(),
            target_id: "acme".into(),
            derivative_object_key: "holding-1/published/pub-1/r1".into(),
            derivative_media_type: "image/webp".into(),
            derivative_checksum_sha256: "abc".into(),
            derivative_bytes: 8,
            alt_text: "Acme mark".into(),
            ordinal: 0,
            revision: 1,
            state: "draft".into(),
            created_by: "user-1".into(),
            created_at: 1_760_000_000_000,
            approved_by: None,
            approved_at: None,
            revoked_by: None,
            revoked_at: None,
            revocation_reason: None,
        }
    }

    struct Probe {
        source: Option<SourceLink>,
        publication: Option<PublicationRow>,
        created: std::sync::Arc<std::sync::Mutex<u32>>,
    }

    impl PublicationStore for Probe {
        fn list(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: bool,
        ) -> PublicationFuture<'_, PublicationList> {
            Box::pin(async { Err(BusinessError::invalid("UNUSED", "Unused.")) })
        }
        fn source(&self, _: &str, _: &str) -> PublicationFuture<'_, Option<SourceLink>> {
            let source = self.source.clone();
            Box::pin(async move { Ok(source) })
        }
        fn publication(&self, _: &str, _: &str) -> PublicationFuture<'_, Option<PublicationRow>> {
            let row = self.publication.clone();
            Box::pin(async move { Ok(row) })
        }
        fn create(
            &self,
            _: std::sync::Arc<dyn PublicationFileStore>,
            request: &PreparedCreate,
        ) -> PublicationFuture<'_, PublicationRow> {
            *self.created.lock().unwrap() += 1;
            let row = row(&request.id);
            Box::pin(async move { Ok(row) })
        }
    }

    struct Files;

    impl PublicationFileStore for Files {
        fn get(&self, _: &str) -> PublicationFuture<'_, Option<PublicationObject>> {
            Box::pin(async { Ok(None) })
        }
        fn put_once(&self, _: &str, _: &[u8], _: &str, _: &str) -> PublicationFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn replay_returns_existing_row_without_writing() {
        let id = stable_id("company-1", "user-1", "key-00000001");
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let store = Probe {
            source: Some(source()),
            publication: Some(row(&id)),
            created: created.clone(),
        };
        let result = create_publication(&store, std::sync::Arc::new(Files), inputs())
            .await
            .expect("replay succeeds");
        assert_eq!(result.id, id);
        assert_eq!(*created.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn mismatched_source_owner_fails_before_write() {
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let mut wrong = source();
        wrong.target_id = "other".into();
        let store = Probe {
            source: Some(wrong),
            publication: None,
            created: created.clone(),
        };
        let error = create_publication(&store, std::sync::Arc::new(Files), inputs())
            .await
            .expect_err("mismatch fails");
        assert_eq!(error.code, "PUBLICATION_TARGET_MISMATCH");
        assert_eq!(*created.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn cross_pair_source_fails_before_write() {
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let mut wrong = source();
        wrong.purpose_key = "product_image".into();
        let store = Probe {
            source: Some(wrong),
            publication: None,
            created: created.clone(),
        };
        let error = create_publication(&store, std::sync::Arc::new(Files), inputs())
            .await
            .expect_err("cross-pair fails");
        assert_eq!(error.code, "ATTACHMENT_POLICY_UNKNOWN");
        assert_eq!(*created.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn wrong_component_kind_fails_before_write() {
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let mut wrong = source();
        wrong.component_kind = "record".into();
        let store = Probe {
            source: Some(wrong),
            publication: None,
            created: created.clone(),
        };
        let error = create_publication(&store, std::sync::Arc::new(Files), inputs())
            .await
            .expect_err("wrong component fails");
        assert_eq!(error.code, "ATTACHMENT_POLICY_UNKNOWN");
        assert_eq!(*created.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn known_nonpublishable_source_fails_before_write() {
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let mut request = inputs();
        request.input.target_type = "product".into();
        request.input.target_id = "product-1".into();
        let mut wrong = source();
        wrong.target_type = "product".into();
        wrong.target_id = "product-1".into();
        wrong.purpose_key = "specification".into();
        wrong.component_kind = "record".into();
        let store = Probe {
            source: Some(wrong),
            publication: None,
            created: created.clone(),
        };
        let error = create_publication(&store, std::sync::Arc::new(Files), request)
            .await
            .expect_err("nonpublishable fails");
        assert_eq!(error.code, "PUBLICATION_NOT_ALLOWED");
        assert_eq!(*created.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn unavailable_source_fails_before_write() {
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let mut source = source();
        source.source_state = "quarantined".into();
        let store = Probe {
            source: Some(source),
            publication: None,
            created: created.clone(),
        };
        let error = create_publication(&store, std::sync::Arc::new(Files), inputs())
            .await
            .expect_err("unavailable source fails");
        assert_eq!(error.code, "PUBLICATION_SOURCE_NOT_FOUND");
        assert_eq!(*created.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn unregistered_triple_on_nonpublishable_target_is_policy_unknown() {
        // TS `attachmentPolicy` throws for unregistered triples on ANY
        // target; only registered non-publishing purposes answer
        // `PUBLICATION_NOT_ALLOWED`.
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let mut wrong = source();
        wrong.target_type = "leave_request".into();
        wrong.target_id = "leave-1".into();
        wrong.purpose_key = "medical_certificate".into();
        wrong.component_kind = "publication".into();
        let store = Probe {
            source: Some(wrong),
            publication: None,
            created: created.clone(),
        };
        let error = create_publication(&store, std::sync::Arc::new(Files), inputs())
            .await
            .expect_err("unregistered triple fails");
        assert_eq!(error.code, "ATTACHMENT_POLICY_UNKNOWN");
        assert_eq!(*created.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn registered_consent_purpose_on_marketing_asset_is_not_allowed() {
        // `marketing_asset/consent/record` is registered with
        // `publication: false` in the owner registry, so the TS flow
        // answers `PUBLICATION_NOT_ALLOWED` (not policy-unknown).
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let mut wrong = source();
        wrong.target_type = "marketing_asset".into();
        wrong.target_id = "asset-1".into();
        wrong.purpose_key = "consent".into();
        wrong.component_kind = "record".into();
        let store = Probe {
            source: Some(wrong),
            publication: None,
            created: created.clone(),
        };
        let mut request = inputs();
        request.input.target_type = "marketing_asset".into();
        request.input.target_id = "asset-1".into();
        let error = create_publication(&store, std::sync::Arc::new(Files), request)
            .await
            .expect_err("consent purpose fails");
        assert_eq!(error.code, "PUBLICATION_NOT_ALLOWED");
        assert_eq!(*created.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn authorized_denial_on_source_target_precedes_mismatch() {
        // TS order: authorize the SOURCE target before the mismatch check,
        // so a denied actor gets `ATTACHMENT_FORBIDDEN` even when the
        // claimed input target also mismatches the source owner.
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let store = Probe {
            source: Some(source()),
            publication: None,
            created: created.clone(),
        };
        let manage = ManageProbe::new(Ok(false));
        let mut request = inputs();
        request.input.target_id = "other".into();
        let error = create_publication_authorized(
            &store,
            std::sync::Arc::new(Files),
            &manage,
            &actor(),
            request,
        )
        .await
        .expect_err("denied publish fails");
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(*created.lock().unwrap(), 0);
        // The probe saw the SOURCE target (holding_brand/acme), not the
        // caller-claimed input target.
        let seen = manage.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            (seen[0].1.as_str(), seen[0].2.as_str()),
            ("holding_brand", "acme")
        );
    }

    #[tokio::test]
    async fn authorized_allowed_then_mismatch_fails_before_write() {
        let created = std::sync::Arc::new(std::sync::Mutex::new(0));
        let store = Probe {
            source: Some(source()),
            publication: None,
            created: created.clone(),
        };
        let manage = ManageProbe::new(Ok(true));
        let mut request = inputs();
        request.input.target_id = "other".into();
        let error = create_publication_authorized(
            &store,
            std::sync::Arc::new(Files),
            &manage,
            &actor(),
            request,
        )
        .await
        .expect_err("mismatch fails after authorization");
        assert_eq!(error.code, "PUBLICATION_TARGET_MISMATCH");
        assert_eq!(*created.lock().unwrap(), 0);
    }

    fn actor() -> PublicationActor {
        PublicationActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            holding_id: "holding-1".into(),
            assignment_id: "assignment-1".into(),
            branch_slug: None,
            department_slug: None,
            modules: vec!["marketing".into()],
        }
    }

    struct ManageProbe {
        result: Result<bool, BusinessError>,
        calls: std::sync::Arc<std::sync::Mutex<u32>>,
        seen: std::sync::Arc<std::sync::Mutex<Vec<(PublicationActor, String, String, i64)>>>,
    }

    impl ManageProbe {
        fn new(result: Result<bool, BusinessError>) -> Self {
            Self {
                result,
                calls: std::sync::Arc::new(std::sync::Mutex::new(0)),
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            }
        }
    }

    impl PublicationManagePort for ManageProbe {
        fn can_manage<'a>(
            &'a self,
            actor: &'a PublicationActor,
            target_type: &'a str,
            target_id: &'a str,
            now: i64,
        ) -> PublicationFuture<'a, bool> {
            *self.calls.lock().unwrap() += 1;
            self.seen.lock().unwrap().push((
                actor.clone(),
                target_type.to_owned(),
                target_id.to_owned(),
                now,
            ));
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn read_only_skips_manage_probe() {
        let probe = ManageProbe::new(Ok(true));
        let allowed = resolve_can_manage(&probe, &actor(), "holding_brand", "holding-1", true, 7)
            .await
            .expect("read-only resolves false");
        assert!(!allowed);
        assert_eq!(*probe.calls.lock().unwrap(), 0);
        let denied = ManageProbe::new(Err(BusinessError::invalid("UNUSED", "Unused.")));
        assert!(
            !resolve_can_manage(&denied, &actor(), "holding_brand", "holding-1", true, 7)
                .await
                .expect("read-only resolves false")
        );
        assert_eq!(*denied.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn manage_probe_result_passes_through_verbatim() {
        for expected in [Ok(true), Ok(false)] {
            let probe = ManageProbe::new(expected.clone());
            let got = resolve_can_manage(&probe, &actor(), "holding_brand", "holding-1", false, 7)
                .await
                .expect("probe resolves");
            assert_eq!(Ok(got), expected);
            assert_eq!(*probe.calls.lock().unwrap(), 1);
            assert_eq!(
                probe.seen.lock().unwrap().as_slice(),
                [(actor(), "holding_brand".into(), "holding-1".into(), 7)]
            );
        }
        let failure = BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The selected record was not found.",
        );
        let probe = ManageProbe::new(Err(failure.clone()));
        let error = resolve_can_manage(&probe, &actor(), "holding_brand", "holding-1", false, 7)
            .await
            .expect_err("probe error propagates");
        assert_eq!(error, failure);
    }
}
