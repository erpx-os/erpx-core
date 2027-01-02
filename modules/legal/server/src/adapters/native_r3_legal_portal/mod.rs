//! Native migration slice for the bounded Legal portal surface.
//!
//! `GET /api/legal-portal/{holdingSlug}` executes this owner's share-list SQL
//! in Rust. `GET,POST .../{holdingSlug}/quick-access` uses the existing owner
//! preference SQL through composition-supplied ports.
//! `GET .../{holdingSlug}/{shareId}` (`router_with_detail`) reads the detail
//! aggregate owner SQL in Rust and audits the view through the
//! composition-supplied `PortalDetailAudit` port; the legal-owned
//! `PgPortalDetailAudit` executes the retired collaboration access-event
//! insert on the verified Holding's pool.
//! `router_with_actions` additionally mounts the download read, the
//! accept/comment/view/billing command and the upload binding continuation
//! when their complete port sets are supplied: owner SQL runs in
//! `postgres.rs`, including `PgPortalFileBytes` (readable source, verified
//! bytes, allowed audit) and `PgPortalDownloadAudit` (`portal.download` and
//! denied-audit writes, the denied audit recorded by `portal_download` for
//! retained refusals only), while the verified byte store, Files staging
//! and identifier minting stay composition-supplied ports. The
//! upload recovery witness (`portal_upload_recovery`, the
//! `X-Legal-Upload-Recovery: status-v1` continuation on a version conflict)
//! is read-only: its receipt read is owner SQL, its staged-source read is
//! the Files port, and it serves nothing without that port.
//! Enforced purchase predicates are composed in `domain` from
//! legal-owned kind groups plus cross-owner fragments resolved through
//! the `PortalPurchasePorts` port (fail-closed `UnavailablePortalPurchasePorts`
//! until composition mounts real builders; see
//! `ENFORCED_PREDICATE_BLOCKERS`). The strict-history recovery share
//! (`portal_upload_recovery_strict`) always resolves the enforced branch.
//! `router_with_snapshot` additionally mounts the atomic presentation
//! snapshot (`GET .../{holdingSlug}/presentation-snapshot?share=`): the
//! retired `legalPortalPresentationSnapshot` unit in Rust — preferences
//! first, then one Holding transaction (`PgPortalSnapshotSource`) holding
//! the source image, list, selected detail with its `portal.view` audit
//! and purchase controls, and the session re-assertion before commit —
//! plus `commandScope` over the verified binding, user and session. The
//! retired cross-owner read locks and finance flush stay censused
//! composition blockers; this module never falls back to TypeScript.
//! Unmatched `{holdingSlug}/{...path}` continuations refuse through the
//! fallback (`portal_context_check` then the retired unknown
//! resource/action 404s), `enroll_router` mounts
//! `POST /api/legal-portal/enroll` behind composition-supplied access,
//! attempt, account and sensitive-email ports, and `continue_router`
//! mounts `GET /api/legal-portal/{holdingSlug}/continue?share=` behind
//! the verified authority and a composition-supplied continuation
//! recheck source (`portal_continue`; the literal segment wins over
//! the detail `{shareId}`).

mod application;
pub(crate) mod domain;
mod http;
mod postgres;
mod purchase_ports;
mod sandbox_scan;

pub use application::{
    PortalActor, PortalAuthority, PortalBillingInput, PortalByteStore, PortalCommandInput,
    PortalCommandRequest, PortalCommandStore, PortalContinueRequest, PortalContinueSource,
    PortalDetailAudit, PortalDetailRequest, PortalDetailSource, PortalDownloadAudit,
    PortalDownloadDeniedFacts, PortalDownloadRequest, PortalDownloadResult, PortalDownloadSource,
    PortalEnrollAccess, PortalEnrollAccount, PortalEnrollAccountInput, PortalEnrollAccountOutcome,
    PortalEnrollAttempt, PortalEnrollEmail, PortalEnrollEmailInput, PortalEnrollInvite,
    PortalEnrollOutcome, PortalEnrollReceipt, PortalEnrollRequest, PortalFileBytes,
    PortalFileBytesWire,
    PortalFileReadFacts, PortalFuture, PortalIdentifiers, PortalPreferences, PortalPurchasePorts,
    PortalReadRequest, PortalReceipt, PortalRecoveryReceipt, PortalRecoveryStageFacts,
    PortalSaveInput, PortalSaveRequest, PortalScanNow, PortalScanReadiness, PortalScanState,
    PortalSnapshotInput, PortalSnapshotRequest, PortalSnapshotSource, PortalSource,
    PortalStageByteStore, PortalStageInput, PortalStagePutOutcome, PortalUploadInput,
    PortalUploadRecoverySource, PortalUploadRequest, PortalUploadStage, PortalUploadStore,
    PortalVerified, PortalVerifyRequest, PortalViewFacts, StagedPortalAttachment,
    UnavailablePortalContinueSource, UnavailablePortalEnrollAccess, UnavailablePortalEnrollAccount,
    UnavailablePortalEnrollAttempt, UnavailablePortalEnrollEmail,
    UnavailablePortalEnrollReceipt, UnavailablePortalPurchasePorts, UnavailablePortalScanNow,
    enroll_fingerprint, portal_command, portal_context_check, portal_continue, portal_detail,
    portal_download, portal_enroll, portal_enroll_with_receipt, portal_list,
    portal_quick_access_get, portal_quick_access_post,
    portal_snapshot, portal_upload, portal_upload_recovery, portal_upload_recovery_strict,
    resolve_portal_purchase_predicate, resolve_strict_history_predicate,
};
pub use domain::{
    BODY_LIMIT, COMMAND_BODY_LIMIT, COMMAND_OPERATION, CONTRACT_KINDS, DETAIL_OPERATION,
    DOWNLOAD_OPERATION, ENFORCED_PREDICATE_BLOCKERS, ENROLL_ATTEMPT_WINDOW_MS, ENROLL_BODY_LIMIT,
    ENROLL_MAX_ATTEMPTS, ENROLL_OPERATION, ENROLLMENT_AUDIENCE, LIST_OPERATION, MATTER_KINDS,
    MAX_ENROLL_NAME_UNITS, MAX_ENROLL_PASSWORD_UNITS, MAX_ENROLL_TOKEN_UNITS,
    MAX_RETURN_HOLDING_CHARS, MAX_RETURN_PATH_CHARS, MAX_RETURN_SHARE_CHARS, MAX_SHARE_ID_UNITS,
    MIN_ENROLL_PASSWORD_UNITS, OBLIGATION_KINDS, ORIGINAL_ENFORCED_KIND, ORIGINAL_ENG_KIND,
    ORIGINAL_OPEN_KIND, ORIGINAL_PROD_KIND, PORTAL_COMPANY_EXPR, PORTAL_ITEM_ALIAS,
    PORTAL_PURCHASE_CLOCK_EXPR, PORTAL_PURCHASE_CLOCK_NAME, PURCHASE_PREDICATE_OPEN,
    PortalDetailWire, PortalDocumentWire, PortalEnforcementMode, PortalEnrollBody,
    PortalOriginalPlan, PortalPurchaseFragments, PortalPurchaseWire, PortalRecoveryStageWire,
    PortalShareFactsWire, PortalShareFullWire, PortalShareWire, PortalSnapshotDetailWire,
    PortalSnapshotUnitWire, PortalSnapshotWire, PortalUploadAppliedWire,
    PortalUploadNotAppliedEnvelope, PortalUploadNotAppliedWire, PortalUploadRecoveryWire,
    QUICK_ACCESS_OPERATION, QUICK_ACCESS_SURFACE, QuickAccessBody, QuickAccessPreferenceWire,
    SNAPSHOT_OPERATION, UPLOAD_BODY_LIMIT, UPLOAD_OPERATION, UPLOAD_RECOVERY_HEADER,
    UPLOAD_RECOVERY_VALUE, command_scope, encode_uri_component, legal_enroll_continuation,
    legal_enrollment_return_path, legal_kind_capability, portal_continue_target,
    portal_item_predicate, portal_original_plan, portal_purchase_predicate,
    portal_purchase_predicate_for, stage_proves_not_applied, upload_fingerprint_input, valid_body,
    valid_enroll_body, valid_key, valid_origin, valid_portal_alias, valid_predicate,
    valid_purchase_fragment, valid_share_id, valid_slug, valid_upload_media, valid_uuid,
};
pub use http::{
    PortalActionPorts, PortalEnrollConfig, PortalEnrollPorts, PortalTarget, continue_router,
    enroll_router, router, router_with_actions, router_with_detail, router_with_snapshot,
};
pub use postgres::{
    ACCEPT_SQL, ACTIONABLE_ENVELOPE_SQL, ADVANCE_ITEM_SQL, ADVANCE_UPLOAD_SQL, AUDIT_SQL,
    BILLING_SQL, BIND_EVENT_SQL, BIND_LINK_SQL, BIND_SET_SQL, COMMAND_RECEIPT_SQL, COMMENT_SQL,
    COMMENTS_SQL, COUNSEL_ENTRY_SQL, COUNSEL_HISTORY_SQL, DETAIL_VIEW_SQL, DOCUMENT_SQL,
    DOCUMENT_SUMMARY_SQL, DOWNLOAD_SQL, ENABLED_SQL, ENVELOPES_SQL, EXTERNAL_UPLOAD_SQL,
    FILE_ALLOWED_SQL, FILE_DENIED_ATTACHMENT_SQL, FILE_DENIED_SQL, FILE_READABLE_SQL,
    INTERACTION_EVENT_SQL, ITEM_SQL, LOCK_SQL, OUTBOX_SQL, PgPortalCommandStore,
    PgPortalDetailAudit, PgPortalDetailSource, PgPortalDownloadAudit, PgPortalDownloadSource,
    PgPortalFileBytes, PgPortalPreferences, PgPortalSnapshotSource, PgPortalSource,
    PgPortalUploadRecoverySource, PgPortalUploadStage, PgPortalUploadStore, PortalPreferenceStore,
    PortalPurchaseControlStore, RECEIPT_INSERT_SQL, RETENTION_FROZEN_SQL, SHARE_DETAIL_SQL,
    SHARE_FULL_SQL, SHARES_SQL, SIGNER_VIEW_SQL, SNAPSHOT_IMAGE_SQL, STAGE_DRAFT_LINK_SQL,
    STAGE_DRAFT_SET_SQL, STAGE_LINK_UPLOAD_SQL, STAGE_PENDING_SCAN_SQL, STAGE_QUARANTINE_EVENT_SQL,
    STAGE_QUARANTINED_SOURCE_SQL, STAGE_STORED_ORIGINAL_SQL, STAGE_UPLOADED_INTENT_SQL,
    STAGED_PENDING_STORAGE_SQL, STAGED_SOURCE_SQL, STAGED_USED_STORAGE_SQL, STORAGE_ALLOWANCE_SQL,
    UPLOAD_EVENT_SQL, UPLOAD_RECEIPT_SQL, share_detail_sql, share_full_sql, shares_sql,
    snapshot_image_sql,
};
pub use purchase_ports::{
    PURCHASE_PORT_BLOCKERS, PgPortalCapabilityCatalog, PgPortalPurchasePorts,
    PgPortalScheduledShapes, PortalCapabilityCandidate, PortalCapabilityCatalogPort,
    PortalEngineeringAttestation, PortalEngineeringIdentity, PortalPackageDependency,
    PortalRosterEntry, PortalScheduledShapePort, UnavailablePortalCapabilityCatalog,
    UnavailablePortalScheduledShapes,
};
pub use sandbox_scan::{
    SANDBOX_CLAIM_SOURCE_SQL, SANDBOX_SCAN_ENGINE, SANDBOX_SETTLE_ATTEMPT_SQL,
    SANDBOX_SETTLE_INTENT_SQL, SANDBOX_SETTLE_SOURCE_SQL, SANDBOX_SOURCE_SQL, SandboxPortalScanNow,
    sandbox_scan_verdict, sandbox_scan_verdict_with_limit, sandbox_state_of,
};
