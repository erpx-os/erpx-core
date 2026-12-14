//! Public owner port for the bounded native Legal portal slice.
//!
//! Composition mounts the router and supplies the verified external actor, the
//! share reader and the existing quick-access preference owner. For the
//! detail read (`router_with_detail`) composition also supplies the detail
//! reader and the `portal.view` audit write (`PgPortalDetailAudit`, the
//! legal-owned writer over the same per-Holding pools). For the atomic
//! presentation snapshot (`router_with_snapshot`) composition additionally
//! supplies the snapshot transaction source (`PgPortalSnapshotSource`), the
//! purchase ports and the commercial purchase-control store. No session is
//! resolved or widened in the owner crate.

pub use crate::adapters::native_r3_legal_portal::{
    BILLING_SQL, BODY_LIMIT, COMMENTS_SQL, DETAIL_OPERATION, DETAIL_VIEW_SQL, DOCUMENT_SUMMARY_SQL,
    DOWNLOAD_SQL, ENROLL_ATTEMPT_WINDOW_MS, ENROLL_BODY_LIMIT, ENROLL_MAX_ATTEMPTS,
    ENROLL_OPERATION, ENROLLMENT_AUDIENCE, ENVELOPES_SQL, FILE_ALLOWED_SQL,
    FILE_DENIED_ATTACHMENT_SQL, FILE_DENIED_SQL, FILE_READABLE_SQL, LIST_OPERATION,
    MAX_ENROLL_NAME_UNITS, MAX_ENROLL_PASSWORD_UNITS, MAX_ENROLL_TOKEN_UNITS,
    MAX_RETURN_HOLDING_CHARS, MAX_RETURN_PATH_CHARS, MAX_RETURN_SHARE_CHARS, MAX_SHARE_ID_UNITS,
    MIN_ENROLL_PASSWORD_UNITS, PURCHASE_PORT_BLOCKERS, PURCHASE_PREDICATE_OPEN,
    PgPortalCommandStore, PgPortalDetailAudit, PgPortalDetailSource, PgPortalDownloadAudit,
    PgPortalDownloadSource, PgPortalFileBytes, PgPortalPreferences, PgPortalPurchasePorts,
    PgPortalSnapshotSource, PgPortalSource, PgPortalUploadRecoverySource, PgPortalUploadStage,
    PgPortalUploadStore, PortalActionPorts, PortalActor, PortalAuthority, PortalByteStore,
    PortalCapabilityCandidate, PortalCapabilityCatalogPort, PortalCommandStore,
    PortalContinueRequest, PortalContinueSource, PortalDetailAudit, PortalDetailRequest,
    PortalDetailSource, PortalDetailWire, PortalDownloadDeniedFacts, PortalEnrollAccess,
    PortalEnrollAccount, PortalEnrollAccountInput, PortalEnrollAccountOutcome, PortalEnrollAttempt,
    PortalEnrollBody, PortalEnrollConfig, PortalEnrollEmail, PortalEnrollEmailInput,
    PortalEnrollInvite, PortalEnrollOutcome, PortalEnrollPorts, PortalEnrollRequest,
    PortalFileBytes, PortalFuture, PortalIdentifiers, PortalPackageDependency,
    PortalPreferenceStore, PortalPreferences, PortalPurchaseControlStore, PortalPurchaseWire,
    PortalReadRequest, PortalRecoveryReceipt, PortalRecoveryStageFacts, PortalSaveInput,
    PortalSaveRequest, PortalScanNow, PortalScanReadiness, PortalScanState,
    PortalScheduledShapePort, PortalShareFactsWire, PortalShareWire, PortalSnapshotDetailWire,
    PortalSnapshotInput, PortalSnapshotRequest, PortalSnapshotSource, PortalSnapshotUnitWire,
    PortalSnapshotWire, PortalSource, PortalStageByteStore, PortalStageInput,
    PortalStagePutOutcome, PortalTarget, PortalUploadRecoverySource, PortalUploadStage,
    PortalUploadStore, PortalVerified, PortalVerifyRequest, PortalViewFacts,
    QUICK_ACCESS_OPERATION, QUICK_ACCESS_SURFACE, QuickAccessBody, QuickAccessPreferenceWire,
    RETENTION_FROZEN_SQL, SHARE_DETAIL_SQL, SHARES_SQL, SNAPSHOT_IMAGE_SQL, SNAPSHOT_OPERATION,
    STAGE_DRAFT_LINK_SQL, STAGE_DRAFT_SET_SQL, STAGE_LINK_UPLOAD_SQL, STAGE_PENDING_SCAN_SQL,
    STAGE_QUARANTINE_EVENT_SQL, STAGE_QUARANTINED_SOURCE_SQL, STAGE_STORED_ORIGINAL_SQL,
    STAGE_UPLOADED_INTENT_SQL, STAGED_PENDING_STORAGE_SQL, STAGED_SOURCE_SQL,
    STAGED_USED_STORAGE_SQL, STORAGE_ALLOWANCE_SQL, StagedPortalAttachment,
    UnavailablePortalCapabilityCatalog, UnavailablePortalContinueSource,
    UnavailablePortalEnrollAccess, UnavailablePortalEnrollAccount, UnavailablePortalEnrollAttempt,
    UnavailablePortalEnrollEmail, UnavailablePortalScanNow, UnavailablePortalScheduledShapes,
    command_scope, continue_router, encode_uri_component, enroll_router, legal_enroll_continuation,
    legal_enrollment_return_path, portal_context_check, portal_continue, portal_continue_target,
    portal_detail, portal_enroll, portal_list, portal_quick_access_get, portal_quick_access_post,
    portal_snapshot, router, router_with_detail, router_with_snapshot, snapshot_image_sql,
    valid_body, valid_enroll_body, valid_key, valid_predicate, valid_share_id, valid_slug,
};
