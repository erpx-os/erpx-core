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
    DOWNLOAD_SQL, ENVELOPES_SQL, FILE_ALLOWED_SQL, FILE_DENIED_ATTACHMENT_SQL, FILE_DENIED_SQL,
    FILE_READABLE_SQL, LIST_OPERATION, MAX_SHARE_ID_UNITS, PURCHASE_PORT_BLOCKERS,
    PURCHASE_PREDICATE_OPEN, PgPortalCommandStore, PgPortalDetailAudit, PgPortalDetailSource,
    PgPortalDownloadAudit, PgPortalDownloadSource, PgPortalFileBytes, PgPortalPreferences,
    PgPortalPurchasePorts, PgPortalSnapshotSource, PgPortalSource, PgPortalUploadRecoverySource,
    PgPortalUploadStage, PgPortalUploadStore, PortalActionPorts, PortalActor, PortalAuthority,
    PortalByteStore, PortalCapabilityCandidate, PortalCapabilityCatalogPort, PortalCommandStore,
    PortalDetailAudit, PortalDetailRequest, PortalDetailSource, PortalDetailWire,
    PortalDownloadDeniedFacts, PortalFileBytes, PortalFuture, PortalIdentifiers,
    PortalPackageDependency, PortalPreferenceStore, PortalPreferences, PortalPurchaseControlStore,
    PortalPurchaseWire, PortalReadRequest, PortalRecoveryReceipt, PortalRecoveryStageFacts,
    PortalSaveInput, PortalSaveRequest, PortalScanNow, PortalScanReadiness, PortalScanState,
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
    UnavailablePortalCapabilityCatalog, UnavailablePortalScanNow, UnavailablePortalScheduledShapes,
    command_scope, portal_detail, portal_list, portal_quick_access_get, portal_quick_access_post,
    portal_snapshot, router, router_with_detail, router_with_snapshot, snapshot_image_sql,
    valid_body, valid_key, valid_predicate, valid_share_id, valid_slug,
};
