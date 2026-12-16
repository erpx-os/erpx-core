//! Generic bare-upload decisions for Stage 1 (design Slices A+B, starter
//! owners only): reservation facts, intake gates, byte preflight, the
//! compatibility plan, reply shaping and the scan-now gate, mirroring the
//! retained TS bare `PUT /uploads/{id}/content` route branches 4 and 5a-5c
//! and `completeAttachmentUpload` / `scanAttachmentNow` in
//! `application/attachments/service.ts`.
//!
//! Execution stays behind the composition ports below: owning-record
//! read/write authorization, the conditional quarantine put
//! (`onlyIf: etagDoesNotMatch: "*"`) and the scan drain are supplied by
//! composition (the serializable unit, the Holding object store and the
//! scan settlement pattern). This module mints no session, actor, scope,
//! version or storage authority. The Postgres execution adapter binding
//! these ports is `adapters::generic_attachment_upload` (Stage 2);
//! composition implementations of the ports remain a later slice —
//! deferred owners (leave, finance-version, non-compatibility brand
//! publications) fail closed here and remain on the retained TS handler;
//! brand-publication compatibility binds plan the compat-bind outcome the
//! executor hands to composition.
use crate::domain::attachment_legacy_policy::{
    LegacyAttachmentPolicy, is_brand_publication, is_generic_upload_starter,
    legacy_attachment_policy, legacy_context_matches,
};
use crate::domain::attachment_read::AttachmentTargetScope;
use crate::domain::field_visit_upload::{FIELD_UPLOAD_MAX_BYTES, validate_field_upload_bytes};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;
use std::{future::Future, pin::Pin};

pub type GenericUploadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The universal-reservation facts the bare route loads before any body
/// read (`RD_FILES_APP_UNIVERSAL_RESERVATION`): presence is the 404
/// `UPLOAD_NOT_FOUND` gate, cross-user/cross-company denial is the read's.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GenericUploadReservation<'a> {
    pub declared_bytes: i64,
    pub media_type: &'a str,
    pub attachment_set_id: &'a str,
    pub owner_type: &'a str,
    pub purpose: &'a str,
    pub component_kind: &'a str,
    pub component_ref: Option<&'a str>,
    pub purpose_key: &'a str,
    pub expected_target_version: i64,
    pub compatibility_adapter: bool,
}

/// Composition-supplied intake verdicts for one request (retained env rules
/// plus the scanner/preview readiness probes composition computes).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GenericUploadEnvironment {
    pub v2_enabled: bool,
    pub v2_read_only: bool,
    pub uploads_frozen: bool,
    pub scanner_enabled: bool,
    pub scanner_ready: bool,
    pub preview_ready: bool,
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

/// The storage-full refusal. The quarantine writer port returns this code
/// when its provider reports a full store (MinIO `XMinioStorageFull`
/// analogue); the HTTP layer maps the code to 507 `UPLOAD_STORAGE_FULL`.
pub fn storage_full() -> BusinessError {
    unavailable(
        "UPLOAD_STORAGE_FULL",
        "File storage is temporarily full. Your draft is saved; try the upload again later.",
    )
}

fn compatibility_context_changed() -> BusinessError {
    conflict(
        "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED",
        "This legacy upload no longer matches an approved domain binding context.",
    )
}

/// Stage-pending refusal for owners outside the Stage-1 starter set. The
/// retained TS handler stays authoritative for these branches.
fn upload_stage_pending() -> BusinessError {
    unavailable(
        "ATTACHMENT_UPLOAD_UNAVAILABLE",
        "This upload owner is not yet served by the native generic upload.",
    )
}

/// Intake gates in retained `completeAttachmentUpload` order: the write
/// gate (compatibility read-only / V2-enabled), scanner+preview readiness,
/// then the storage-reconciliation freeze. Failures are 503s, never a
/// silent pass.
pub fn require_upload_intake(
    environment: &GenericUploadEnvironment,
    compatibility_adapter: bool,
) -> Result<(), BusinessError> {
    if compatibility_adapter {
        if environment.v2_read_only {
            return Err(unavailable(
                "ATTACHMENTS_READ_ONLY",
                "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
            ));
        }
    } else if !environment.v2_enabled {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENTS_DISABLED",
            "The attachment platform is not enabled for this release.",
        ));
    }
    if !environment.scanner_ready || !environment.scanner_enabled || !environment.preview_ready {
        return Err(unavailable(
            "ATTACHMENT_SCANNER_UNAVAILABLE",
            "File intake is unavailable until the malware scanner and current signatures are ready.",
        ));
    }
    if environment.uploads_frozen {
        return Err(unavailable(
            "ATTACHMENT_UPLOAD_FREEZE",
            "File intake is briefly paused for storage reconciliation.",
        ));
    }
    Ok(())
}

/// Byte preflight in retained bare-route order: the request `Content-Type`
/// (first segment, trimmed, lowercased) must equal the reserved media type
/// (422 `UPLOAD_TYPE`), `Content-Length` must exactly match the bounded
/// reservation (422 `UPLOAD_SIZE`), then the service size check and the
/// detected media signature (422 `UPLOAD_SIZE` / `UPLOAD_TYPE`). Returns
/// the sha256 checksum the metadata transaction persists.
pub fn upload_preflight(
    reservation: &GenericUploadReservation<'_>,
    content_type: Option<&str>,
    content_length: Option<&str>,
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
    if header_media.as_deref() != Some(reservation.media_type) {
        return Err(invalid(
            "UPLOAD_TYPE",
            "Content-Type must match the reserved file type.",
        ));
    }
    let declared = reservation.declared_bytes;
    let length_matches = content_length
        .and_then(|value| value.trim().parse::<i64>().ok())
        .is_some_and(|value| value == declared);
    if !(1..=FIELD_UPLOAD_MAX_BYTES).contains(&declared) || !length_matches {
        return Err(invalid(
            "UPLOAD_SIZE",
            "Content-Length must exactly match the bounded file reservation.",
        ));
    }
    validate_field_upload_bytes(reservation.media_type, declared, bytes)
}

/// What the generic upload executes for one reservation, after the
/// project and starter gates. `CompatibilityBind` is planned (the legacy
/// mapping is `bind_immediately`); [`require_stage1_plan`] still refuses
/// it for callers that cannot execute the bind. `Direct` is the
/// server-side direct completion (POS product images): planned only by
/// [`plan_direct_upload`], never by the bare-route planner, and still
/// refused by [`require_stage1_plan`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GenericUploadPlan {
    NonCompatibility,
    CompatibilityStage { policy: LegacyAttachmentPolicy },
    CompatibilityBind { policy: LegacyAttachmentPolicy },
    /// Server-side direct completion only (D1-i): composition callers
    /// that already own the reservation in their unit, mirroring TS
    /// `completeAttachmentUploadInternal` direct callers which have no
    /// legacy-mapping gate (service.ts complete path; POS passes
    /// `compatibilityAdapter:true`, pos-images.ts:161).
    Direct,
}

/// Plan one starter-owner upload. Project targets keep the retained 503
/// `NATIVE_PROJECT_FILES_REQUIRED`; deferred owners fail closed with the
/// stage-pending refusal — except brand-publication compatibility
/// reservations whose legacy mapping binds immediately, which plan the
/// compat-bind outcome. Compatibility reservations must still match
/// their legacy mapping exactly (409
/// `ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED`).
pub fn plan_generic_upload(
    reservation: &GenericUploadReservation<'_>,
) -> Result<GenericUploadPlan, BusinessError> {
    if reservation.owner_type == "project" {
        return Err(unavailable(
            "NATIVE_PROJECT_FILES_REQUIRED",
            "Project files are served by the native project file service.",
        ));
    }
    // Brand-publication compatibility reservations are the one starter
    // carve-out: the legacy mapping is evaluated before the starter
    // refusal (a missing/drifted mapping is the 409 context refusal),
    // and only a `bind_immediately` mapping plans the compat-bind.
    // Non-compatibility brand publications and every other deferred
    // owner stay refused below.
    if reservation.compatibility_adapter
        && is_brand_publication(reservation.owner_type, reservation.component_kind)
    {
        let mapped = legacy_attachment_policy(reservation.owner_type, reservation.purpose)
            .filter(|mapped| {
                legacy_context_matches(
                    mapped,
                    reservation.owner_type,
                    reservation.purpose_key,
                    reservation.component_kind,
                    reservation.component_ref,
                )
            })
            .ok_or_else(compatibility_context_changed)?;
        if mapped.completion
            == crate::domain::attachment_legacy_policy::LegacyCompletion::BindImmediately
        {
            return Ok(GenericUploadPlan::CompatibilityBind { policy: mapped });
        }
    }
    if !is_generic_upload_starter(reservation.owner_type, reservation.component_kind) {
        return Err(upload_stage_pending());
    }
    if !reservation.compatibility_adapter {
        return Ok(GenericUploadPlan::NonCompatibility);
    }
    let mapped = legacy_attachment_policy(reservation.owner_type, reservation.purpose)
        .filter(|mapped| {
            legacy_context_matches(
                mapped,
                reservation.owner_type,
                reservation.purpose_key,
                reservation.component_kind,
                reservation.component_ref,
            )
        })
        .ok_or_else(compatibility_context_changed)?;
    Ok(match mapped.completion {
        crate::domain::attachment_legacy_policy::LegacyCompletion::BindImmediately => {
            GenericUploadPlan::CompatibilityBind { policy: mapped }
        }
        crate::domain::attachment_legacy_policy::LegacyCompletion::StageForDomain => {
            GenericUploadPlan::CompatibilityStage { policy: mapped }
        }
    })
}

/// Plan a server-side direct completion (D1-i): composition callers that
/// already own the reservation inside their unit (POS product images,
/// TS `completeAttachmentUpload` with `compatibilityAdapter:true` from
/// `pos-images.ts:161`) bypass the bare-route legacy-mapping gate. The
/// only retained direct-caller target gate is `requireGenericFileTarget`
/// (TS service.ts:29-31): project owners stay on the native project
/// file service. Starter ownership and legacy context are deliberately
/// NOT rechecked here — the bare route keeps `plan_generic_upload`
/// unchanged, so this plan can never be reached from `PUT content`.
pub fn plan_direct_upload(
    reservation: &GenericUploadReservation<'_>,
) -> Result<GenericUploadPlan, BusinessError> {
    if reservation.owner_type == "project" {
        return Err(unavailable(
            "NATIVE_PROJECT_FILES_REQUIRED",
            "Project files are served by the native project file service.",
        ));
    }
    Ok(GenericUploadPlan::Direct)
}

/// Refuse every plan member Stage 1 does not execute (compatibility bind
/// or direct server-side plans).
pub fn require_stage1_plan(plan: GenericUploadPlan) -> Result<GenericUploadPlan, BusinessError> {
    match plan {
        GenericUploadPlan::CompatibilityBind { .. } | GenericUploadPlan::Direct => {
            Err(upload_stage_pending())
        }
        other => Ok(other),
    }
}

/// Replay fence: identical bytes replay the existing source; different
/// bytes under the same intent are a 409 `UPLOAD_CONFLICT`.
pub fn require_replay_checksum(stored_checksum: &str, checksum: &str) -> Result<(), BusinessError> {
    if stored_checksum != checksum {
        return Err(conflict(
            "UPLOAD_CONFLICT",
            "This upload already contains different bytes.",
        ));
    }
    Ok(())
}

/// The non-compatibility 202 payload, field-for-field the TS
/// `completeAttachmentUpload` result.
pub fn generic_upload_reply(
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

/// The post-scan gate (retained bare route, compatibility branch): only
/// `available` proceeds; anything else is 423 `ATTACHMENT_NOT_AVAILABLE`.
/// The HTTP layer maps this code to 423 Locked.
pub fn require_scanned_available(state: &str) -> Result<(), BusinessError> {
    if state != "available" {
        return Err(conflict(
            "ATTACHMENT_NOT_AVAILABLE",
            "The file did not pass security scanning.",
        ));
    }
    Ok(())
}

/// The compatibility-stage 202 payload: the completed upload widened with
/// `id: sourceId`, the scanned `state` and the set id, exactly as the
/// retained route shapes branches 3/5c.
pub fn compatibility_stage_reply(
    upload_intent_id: &str,
    attachment_link_id: &str,
    source_id: &str,
    scanned_state: &str,
    attachment_set_id: &str,
) -> Result<serde_json::Value, BusinessError> {
    require_scanned_available(scanned_state)?;
    Ok(serde_json::json!({
        "uploadIntentId": upload_intent_id,
        "attachmentLinkId": attachment_link_id,
        "sourceId": source_id,
        "state": scanned_state,
        "status": "scan_pending",
        "id": source_id,
        "attachmentSetId": attachment_set_id,
    }))
}

/// The verified actor facts presentation. Composition resolves the current
/// session/work context; this struct only carries the resolved ids across
/// the port boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericUploadActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The set's owning record, loaded by the executing backend from the
/// reservation's set row before authorization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GenericUploadTarget<'a> {
    pub target_type: &'a str,
    pub target_id: &'a str,
}

/// Composition-owned owning-record authority for the generic upload:
/// write for a pending intent, read for a replay, rechecked inside the
/// serializable unit by the execution adapter. The connection is the
/// caller's serializable unit (Stage-2 port fix): authorization must
/// read the locked target row on that same unit, never a side pool.
/// Composition implements this over the landed attachment dispatcher;
/// nothing here grants by itself.
pub trait GenericUploadAuthority: Send + Sync {
    fn authorize_write<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GenericUploadActor,
        reservation: &'a GenericUploadReservation<'a>,
        target: &'a GenericUploadTarget<'a>,
    ) -> GenericUploadFuture<'a, AttachmentTargetScope>;
    fn authorize_read<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GenericUploadActor,
        reservation: &'a GenericUploadReservation<'a>,
        target: &'a GenericUploadTarget<'a>,
    ) -> GenericUploadFuture<'a, AttachmentTargetScope>;
}

/// Outcome of one exclusive quarantine put.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GenericUploadPutOutcome {
    /// The object did not exist and was stored.
    Stored,
    /// The identical bytes (same checksum) were already stored.
    AlreadyStored,
}

/// Quarantine object writer port. `put_once` stores only when the key is
/// absent (`onlyIf: etagDoesNotMatch: "*"`) and succeeds as
/// [`GenericUploadPutOutcome::AlreadyStored`] only when the existing
/// object's checksum equals the supplied one; different existing bytes are
/// a 409 `UPLOAD_CONFLICT` ("This upload key already contains different
/// bytes."), and a full provider is the [`storage_full`] refusal — never
/// an overwrite and never a guessed success.
pub trait GenericUploadQuarantineWriter: Send + Sync {
    fn put_once<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        media_type: &'a str,
        checksum_sha256: &'a str,
    ) -> GenericUploadFuture<'a, GenericUploadPutOutcome>;
}

/// Generic scan-now port: drain the pending scan for the exact completed
/// source through the scan-settlement pattern, then return its persisted
/// source state (`available` is the only state the stage gate accepts).
/// TS `scanAttachmentNow` refuses an empty source with 422
/// `ATTACHMENT_SOURCE_REQUIRED` and a missing source with 404
/// `ATTACHMENT_SOURCE_NOT_FOUND`; implementations keep those refusals.
/// The connection is the caller's serializable unit (Stage-2 port
/// fix): the just-completed source is uncommitted, so the drain must
/// claim/settle it on this same unit — never a side pool.
pub trait GenericUploadScanner: Send + Sync {
    fn scan_now<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        source_id: &'a str,
    ) -> GenericUploadFuture<'a, String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reservation<'a>() -> GenericUploadReservation<'a> {
        GenericUploadReservation {
            declared_bytes: 8,
            media_type: "text/csv",
            attachment_set_id: "set-1",
            owner_type: "expense_claim",
            purpose: "receipt",
            component_kind: "record",
            component_ref: Some("legacy-upload-adapter"),
            purpose_key: "receipt",
            expected_target_version: 3,
            compatibility_adapter: false,
        }
    }

    fn environment() -> GenericUploadEnvironment {
        GenericUploadEnvironment {
            v2_enabled: true,
            v2_read_only: false,
            uploads_frozen: false,
            scanner_enabled: true,
            scanner_ready: true,
            preview_ready: true,
        }
    }

    #[test]
    fn upload_intake_gates_match_retained_order() {
        let ready = environment();
        assert!(require_upload_intake(&ready, false).is_ok());
        assert!(require_upload_intake(&ready, true).is_ok());

        let mut read_only = ready;
        read_only.v2_read_only = true;
        // Compatibility intake refuses read-only; plain V2 intake still runs.
        let error = require_upload_intake(&read_only, true).unwrap_err();
        assert_eq!(error.code, "ATTACHMENTS_READ_ONLY");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert!(require_upload_intake(&read_only, false).is_ok());

        let mut disabled = ready;
        disabled.v2_enabled = false;
        let error = require_upload_intake(&disabled, false).unwrap_err();
        assert_eq!(error.code, "ATTACHMENTS_DISABLED");
        assert_eq!(error.kind, FailureKind::NotFound);

        let mut no_scanner = ready;
        no_scanner.scanner_ready = false;
        let error = require_upload_intake(&no_scanner, false).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_SCANNER_UNAVAILABLE");
        let mut no_preview = ready;
        no_preview.preview_ready = false;
        assert_eq!(
            require_upload_intake(&no_preview, false).unwrap_err().code,
            "ATTACHMENT_SCANNER_UNAVAILABLE"
        );

        let mut frozen = ready;
        frozen.uploads_frozen = true;
        let error = require_upload_intake(&frozen, true).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_UPLOAD_FREEZE");
    }

    #[test]
    fn upload_preflight_checks_header_length_size_then_signature() {
        let csv = b"a,b\n1,2\n";
        assert_eq!(csv.len() as i64, reservation().declared_bytes);
        let checksum = upload_preflight(&reservation(), Some("text/csv"), Some("8"), csv).unwrap();
        assert_eq!(checksum.len(), 64);
        // Parameters are stripped and case folds, as the retained route did.
        assert!(
            upload_preflight(
                &reservation(),
                Some("Text/CSV; charset=utf-8"),
                Some("8"),
                csv
            )
            .is_ok()
        );

        let error = upload_preflight(&reservation(), None, Some("8"), csv).unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");
        assert_eq!(
            error.message,
            "Content-Type must match the reserved file type."
        );
        let error =
            upload_preflight(&reservation(), Some("text/plain"), Some("8"), csv).unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");

        // Content-Length must equal the bounded reservation before size checks.
        for length in [None, Some("7"), Some("9"), Some("x")] {
            let error =
                upload_preflight(&reservation(), Some("text/csv"), length, csv).unwrap_err();
            assert_eq!(error.code, "UPLOAD_SIZE", "{length:?}");
            assert_eq!(
                error.message,
                "Content-Length must exactly match the bounded file reservation."
            );
        }

        // Exact length header but short body: the service size refusal.
        let error =
            upload_preflight(&reservation(), Some("text/csv"), Some("8"), b"a,b\n").unwrap_err();
        assert_eq!(error.code, "UPLOAD_SIZE");
        assert_eq!(
            error.message,
            "The uploaded bytes must exactly match the reserved size."
        );

        // Bytes that do not carry the reserved signature never pass.
        let mut pdf_reservation = reservation();
        pdf_reservation.media_type = "application/pdf";
        let error = upload_preflight(&pdf_reservation, Some("application/pdf"), Some("8"), csv)
            .unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");
        assert_eq!(
            error.message,
            "The file contents do not match the selected type."
        );
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn upload_plan_covers_stage_bind_and_deferred_owners() {
        // Generic non-compatibility completes without scan or bind.
        assert_eq!(
            plan_generic_upload(&reservation()),
            Ok(GenericUploadPlan::NonCompatibility)
        );

        // Compatibility stage_for_domain is the Stage-1 scan-now branch.
        let mut compat = reservation();
        compat.compatibility_adapter = true;
        let plan = plan_generic_upload(&compat).unwrap();
        assert!(matches!(plan, GenericUploadPlan::CompatibilityStage { .. }));
        assert!(require_stage1_plan(plan).is_ok());

        // staff_task keeps its task:-ref compatibility mapping.
        let mut staff = reservation();
        staff.owner_type = "staff_task";
        staff.purpose = "evidence";
        staff.purpose_key = "task_evidence";
        staff.component_kind = "action";
        staff.component_ref = Some("task:task-9");
        staff.compatibility_adapter = true;
        assert!(matches!(
            plan_generic_upload(&staff),
            Ok(GenericUploadPlan::CompatibilityStage { .. })
        ));

        // bind_immediately compatibility plans the bind branch, which
        // Stage 1 refuses fail-closed (Slice C).
        let mut bind = reservation();
        bind.owner_type = "employee_request";
        bind.purpose = "request_evidence";
        bind.purpose_key = "request_evidence";
        bind.component_kind = "action";
        bind.compatibility_adapter = true;
        let plan = plan_generic_upload(&bind).unwrap();
        assert!(matches!(plan, GenericUploadPlan::CompatibilityBind { .. }));
        let error = require_stage1_plan(plan).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_UPLOAD_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);

        // Context drift on a compatibility reservation is the 409.
        let mut drifted = compat;
        drifted.purpose_key = "merchant_receipt";
        let error = plan_generic_upload(&drifted).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        let mut unmapped = compat;
        unmapped.purpose = "receipt";
        unmapped.owner_type = "quality_hold";
        assert_eq!(
            plan_generic_upload(&unmapped).unwrap_err().code,
            "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED"
        );

        // Deferred owners never plan in Stage 1; project keeps its 503.
        for owner in [
            "leave_request",
            "invoice_payment",
            "supplier_bill",
            "support_ticket",
        ] {
            let mut deferred = reservation();
            deferred.owner_type = owner;
            assert_eq!(
                plan_generic_upload(&deferred).unwrap_err().code,
                "ATTACHMENT_UPLOAD_UNAVAILABLE",
                "{owner}"
            );
        }
        let mut brand = reservation();
        brand.owner_type = "holding_brand";
        brand.component_kind = "publication";
        assert_eq!(
            plan_generic_upload(&brand).unwrap_err().code,
            "ATTACHMENT_UPLOAD_UNAVAILABLE"
        );
        // Brand publication with a well-formed non-compatibility
        // reservation still refuses at the starter gate.
        let mut brand_plain = reservation();
        brand_plain.owner_type = "holding_brand";
        brand_plain.purpose = "primary";
        brand_plain.purpose_key = "primary";
        brand_plain.component_kind = "publication";
        assert_eq!(
            plan_generic_upload(&brand_plain).unwrap_err().code,
            "ATTACHMENT_UPLOAD_UNAVAILABLE"
        );

        // Brand-publication compatibility binds (the carve-out): every
        // legacy brand row is bind_immediately and plans CompatBind.
        for (owner, purpose) in [
            ("holding_brand", "primary"),
            ("holding_brand", "inverse"),
            ("branch_brand", "primary"),
            ("branch_brand", "inverse"),
            ("company_storefront_brand", "logo"),
        ] {
            let mut brand_bind = reservation();
            brand_bind.owner_type = owner;
            brand_bind.purpose = purpose;
            brand_bind.purpose_key = purpose;
            brand_bind.component_kind = "publication";
            brand_bind.compatibility_adapter = true;
            let plan = plan_generic_upload(&brand_bind).unwrap();
            assert!(
                matches!(plan, GenericUploadPlan::CompatibilityBind { .. }),
                "{owner}/{purpose}"
            );
        }
        // Nonexistent brand row / drifted context is the 409, evaluated
        // before the starter refusal for compat reservations.
        let mut brand_unmapped = reservation();
        brand_unmapped.owner_type = "holding_brand";
        brand_unmapped.purpose = "logo";
        brand_unmapped.purpose_key = "logo";
        brand_unmapped.component_kind = "publication";
        brand_unmapped.compatibility_adapter = true;
        let error = plan_generic_upload(&brand_unmapped).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        let mut brand_drifted = brand_plain;
        brand_drifted.component_ref = Some("other:adapter");
        brand_drifted.compatibility_adapter = true;
        assert_eq!(
            plan_generic_upload(&brand_drifted).unwrap_err().code,
            "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED"
        );

        // Deferred compat-stage owners get no carve-out: a well-formed
        // stage_for_domain mapping still refuses at the starter gate.
        let mut leave = reservation();
        leave.owner_type = "leave_request";
        leave.purpose = "medical_certificate";
        leave.purpose_key = "medical_certificate";
        leave.component_kind = "record";
        leave.component_ref = Some("leave-evidence:medical_certificate");
        leave.compatibility_adapter = true;
        assert_eq!(
            plan_generic_upload(&leave).unwrap_err().code,
            "ATTACHMENT_UPLOAD_UNAVAILABLE"
        );
        let mut invoice = reservation();
        invoice.owner_type = "invoice_payment";
        invoice.purpose = "payment_slip";
        invoice.purpose_key = "payment_slip";
        invoice.component_kind = "action";
        invoice.compatibility_adapter = true;
        assert_eq!(
            plan_generic_upload(&invoice).unwrap_err().code,
            "ATTACHMENT_UPLOAD_UNAVAILABLE"
        );
        let mut project = reservation();
        project.owner_type = "project";
        let error = plan_generic_upload(&project).unwrap_err();
        assert_eq!(error.code, "NATIVE_PROJECT_FILES_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn direct_plan_bypasses_legacy_gate_for_server_side_callers() {
        // POS-shaped reservation (product/record/product_image, compat,
        // dynamic pos-image-* ref): the bare plan keeps the 409 legacy
        // gate (no ("product","product_image") legacy row exists)...
        let mut pos = reservation();
        pos.owner_type = "product";
        pos.purpose = "product_image";
        pos.purpose_key = "product_image";
        pos.component_kind = "record";
        pos.component_ref = Some("pos-image-abc123");
        pos.compatibility_adapter = true;
        assert_eq!(
            plan_generic_upload(&pos).unwrap_err().code,
            "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED"
        );
        // ...while the direct server-side plan admits the same facts.
        assert_eq!(plan_direct_upload(&pos), Ok(GenericUploadPlan::Direct));
        // Stage-1 (bare-route) execution still refuses Direct.
        assert_eq!(
            require_stage1_plan(GenericUploadPlan::Direct)
                .unwrap_err()
                .code,
            "ATTACHMENT_UPLOAD_UNAVAILABLE"
        );
        // Project stays refused on the direct path too (TS
        // requireGenericFileTarget, service.ts:29-31).
        let mut project = pos;
        project.owner_type = "project";
        let error = plan_direct_upload(&project).unwrap_err();
        assert_eq!(error.code, "NATIVE_PROJECT_FILES_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn upload_replies_and_scan_gate_match_retained_shapes() {
        assert_eq!(
            generic_upload_reply("up-1", "link-1", "attachment-up-1", "quarantined"),
            serde_json::json!({
                "uploadIntentId": "up-1",
                "attachmentLinkId": "link-1",
                "sourceId": "attachment-up-1",
                "state": "quarantined",
                "status": "scan_pending",
            })
        );
        assert_eq!(
            compatibility_stage_reply("up-1", "link-1", "attachment-up-1", "available", "set-1")
                .unwrap(),
            serde_json::json!({
                "uploadIntentId": "up-1",
                "attachmentLinkId": "link-1",
                "sourceId": "attachment-up-1",
                "state": "available",
                "status": "scan_pending",
                "id": "attachment-up-1",
                "attachmentSetId": "set-1",
            })
        );
        for state in ["quarantined", "scanning", "malware_rejected", "scan_error"] {
            let error =
                compatibility_stage_reply("up-1", "link-1", "attachment-up-1", state, "set-1")
                    .unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_NOT_AVAILABLE", "{state}");
            assert_eq!(error.message, "The file did not pass security scanning.");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert!(require_scanned_available("available").is_ok());
    }

    #[test]
    fn upload_replay_and_storage_full_refusals() {
        assert!(require_replay_checksum("abc", "abc").is_ok());
        let error = require_replay_checksum("abc", "def").unwrap_err();
        assert_eq!(error.code, "UPLOAD_CONFLICT");
        assert_eq!(
            error.message,
            "This upload already contains different bytes."
        );
        assert_eq!(error.kind, FailureKind::Conflict);

        let error = storage_full();
        assert_eq!(error.code, "UPLOAD_STORAGE_FULL");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}
