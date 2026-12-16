//! Rust port of the retained TypeScript `domain/attachments/feature.ts`
//! (`createAttachmentFeatures`): env-driven attachment feature verdicts
//! with no database access.
//!
//! Semantics mirror TS exactly (strict `"true"` string equality):
//! * `attachmentsV2Enabled` — `ERPX_ATTACHMENTS_V2 === "true"`;
//! * `attachmentsV2ReadOnly` — not enabled and
//!   `ERPX_ATTACHMENTS_READ_ONLY === "true"` (emergency rollback keeps
//!   immutable, clean, bound evidence readable while every creating
//!   command stays off);
//! * `attachmentsV2Readable` — enabled or read-only;
//! * `attachmentUploadsFrozen` — `ERPX_ATTACHMENT_UPLOAD_FREEZE === "true"`,
//!   independent of the v2 flags;
//! * `requireAttachmentsV2` / `requireAttachmentsV2Read` — throw the
//!   retained 404 `ATTACHMENTS_DISABLED` when the corresponding
//!   verdict is false. The TS error factory (HTTP `ApiError` 404) maps
//!   to `FailureKind::NotFound` here, as in the composition ports.
//! * `requireAttachmentUploadsNotFrozen{Intake,Binding,Publication}` —
//!   the retained application freeze throws
//!   (`application/attachments/service.ts`): when frozen, throw 503
//!   `Unavailable` `ATTACHMENT_UPLOAD_FREEZE` with the operation-specific
//!   intake/binding/publication message. TS exposes
//!   only the boolean verdict in `feature.ts`; these helpers encapsulate
//!   the exact call-site throws so composition gates need no inline
//!   env read or error literal. They gate on the freeze flag alone,
//!   independent of the v2 flags (callers compose the enabled check
//!   first where the retained flow requires it).
//!
//! The environment is injected as a lookup closure (the TS
//! `AttachmentEnvironment` record); the process-env wrappers live in
//! the adapters layer, exactly as TS `adapters/attachments/feature.ts`.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Retained upload ceiling (10 MiB).
pub const ATTACHMENT_MAX_BYTES: usize = 10 * 1024 * 1024;
/// Retained upload reservation window (15 minutes).
pub const ATTACHMENT_RESERVATION_MS: i64 = 15 * 60_000;
/// Retained draft lifetime (7 days).
pub const ATTACHMENT_DRAFT_MS: i64 = 7 * 24 * 60 * 60_000;

/// TS `AttachmentEnvironment`: a read-only string record. Rust
/// precedent (platform-administration engineering context) injects
/// the same lookup as a closure so tests never mutate process env.
pub type AttachmentEnvironment<'a> = &'a dyn Fn(&str) -> Option<String>;

fn disabled() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENTS_DISABLED",
        "The attachment platform is not enabled for this release.",
    )
}

/// `ERPX_ATTACHMENTS_V2 === "true"`.
pub fn attachments_v2_enabled(environment: AttachmentEnvironment) -> bool {
    environment("ERPX_ATTACHMENTS_V2").as_deref() == Some("true")
}

/// Emergency rollback: readable evidence, no creating commands.
pub fn attachments_v2_read_only(environment: AttachmentEnvironment) -> bool {
    !attachments_v2_enabled(environment)
        && environment("ERPX_ATTACHMENTS_READ_ONLY").as_deref() == Some("true")
}

/// Enabled, or in the read-only rollback posture.
pub fn attachments_v2_readable(environment: AttachmentEnvironment) -> bool {
    attachments_v2_enabled(environment) || attachments_v2_read_only(environment)
}

/// `ERPX_ATTACHMENT_UPLOAD_FREEZE === "true"`, independent of v2.
pub fn attachment_uploads_frozen(environment: AttachmentEnvironment) -> bool {
    environment("ERPX_ATTACHMENT_UPLOAD_FREEZE").as_deref() == Some("true")
}

/// Retained `requireAttachmentsV2` throw.
pub fn require_attachments_v2(environment: AttachmentEnvironment) -> Result<(), BusinessError> {
    if attachments_v2_enabled(environment) {
        Ok(())
    } else {
        Err(disabled())
    }
}

/// Retained `requireAttachmentsV2Read` throw.
pub fn require_attachments_v2_read(
    environment: AttachmentEnvironment,
) -> Result<(), BusinessError> {
    if attachments_v2_readable(environment) {
        Ok(())
    } else {
        Err(disabled())
    }
}

fn frozen(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_UPLOAD_FREEZE",
        message,
    )
}

fn require_not_frozen(
    environment: AttachmentEnvironment,
    message: &'static str,
) -> Result<(), BusinessError> {
    if attachment_uploads_frozen(environment) {
        Err(frozen(message))
    } else {
        Ok(())
    }
}

/// Retained intake freeze throw (`service.ts` intake paths): frozen
/// intake fails 503 `ATTACHMENT_UPLOAD_FREEZE` with the intake message.
pub fn require_attachment_uploads_not_frozen_intake(
    environment: AttachmentEnvironment,
) -> Result<(), BusinessError> {
    require_not_frozen(
        environment,
        "File intake is briefly paused for storage reconciliation.",
    )
}

/// Retained binding freeze throw (`service.ts` binding path): frozen
/// binding fails 503 `ATTACHMENT_UPLOAD_FREEZE` with the binding message.
pub fn require_attachment_uploads_not_frozen_binding(
    environment: AttachmentEnvironment,
) -> Result<(), BusinessError> {
    require_not_frozen(
        environment,
        "File binding is briefly paused for storage reconciliation.",
    )
}

/// Retained publication freeze throw (`service.ts` publication path):
/// frozen publication fails 503 `ATTACHMENT_UPLOAD_FREEZE` with the
/// publication message, which differs from the intake/binding literals.
pub fn require_attachment_uploads_not_frozen_publication(
    environment: AttachmentEnvironment,
) -> Result<(), BusinessError> {
    require_not_frozen(
        environment,
        "File intake and publication are briefly paused for storage reconciliation.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn verdicts(map: &HashMap<String, String>) -> (bool, bool, bool, bool) {
        let lookup = |name: &str| map.get(name).cloned();
        (
            attachments_v2_enabled(&lookup),
            attachments_v2_read_only(&lookup),
            attachments_v2_readable(&lookup),
            attachment_uploads_frozen(&lookup),
        )
    }

    #[test]
    fn env_matrix_matches_typescript() {
        // (enabled, read_only, readable, uploads_frozen)
        let cases: Vec<(HashMap<String, String>, (bool, bool, bool, bool))> = vec![
            (env(&[]), (false, false, false, false)),
            (
                env(&[("ERPX_ATTACHMENTS_V2", "true")]),
                (true, false, true, false),
            ),
            (
                env(&[("ERPX_ATTACHMENTS_V2", "false")]),
                (false, false, false, false),
            ),
            (
                env(&[("ERPX_ATTACHMENTS_V2", "TRUE")]),
                (false, false, false, false),
            ),
            (
                env(&[("ERPX_ATTACHMENTS_V2", "1")]),
                (false, false, false, false),
            ),
            (
                env(&[("ERPX_ATTACHMENTS_V2", "")]),
                (false, false, false, false),
            ),
            (
                env(&[("ERPX_ATTACHMENTS_READ_ONLY", "true")]),
                (false, true, true, false),
            ),
            (
                env(&[
                    ("ERPX_ATTACHMENTS_V2", "true"),
                    ("ERPX_ATTACHMENTS_READ_ONLY", "true"),
                ]),
                (true, false, true, false),
            ),
            (
                env(&[
                    ("ERPX_ATTACHMENTS_V2", "false"),
                    ("ERPX_ATTACHMENTS_READ_ONLY", "true"),
                ]),
                (false, true, true, false),
            ),
            (
                env(&[("ERPX_ATTACHMENTS_READ_ONLY", "TRUE")]),
                (false, false, false, false),
            ),
            (
                env(&[("ERPX_ATTACHMENT_UPLOAD_FREEZE", "true")]),
                (false, false, false, true),
            ),
            (
                env(&[
                    ("ERPX_ATTACHMENTS_V2", "true"),
                    ("ERPX_ATTACHMENT_UPLOAD_FREEZE", "true"),
                ]),
                (true, false, true, true),
            ),
            (
                env(&[
                    ("ERPX_ATTACHMENTS_READ_ONLY", "true"),
                    ("ERPX_ATTACHMENT_UPLOAD_FREEZE", "false"),
                ]),
                (false, true, true, false),
            ),
        ];
        for (map, expected) in cases {
            assert_eq!(verdicts(&map), expected, "{map:?}");
        }
    }

    #[test]
    fn require_variants_throw_the_retained_404() {
        let disabled_error = BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENTS_DISABLED",
            "The attachment platform is not enabled for this release.",
        );

        let off = env(&[]);
        let lookup = |name: &str| off.get(name).cloned();
        assert_eq!(require_attachments_v2(&lookup), Err(disabled_error.clone()));
        assert_eq!(require_attachments_v2_read(&lookup), Err(disabled_error));

        // Read-only rollback satisfies Read but not plain V2.
        let read_only = env(&[("ERPX_ATTACHMENTS_READ_ONLY", "true")]);
        let lookup = |name: &str| read_only.get(name).cloned();
        assert!(require_attachments_v2(&lookup).is_err());
        assert_eq!(require_attachments_v2_read(&lookup), Ok(()));

        let enabled = env(&[("ERPX_ATTACHMENTS_V2", "true")]);
        let lookup = |name: &str| enabled.get(name).cloned();
        assert_eq!(require_attachments_v2(&lookup), Ok(()));
        assert_eq!(require_attachments_v2_read(&lookup), Ok(()));
    }

    #[test]
    fn freeze_require_variants_throw_the_retained_503() {
        let intake_error = BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENT_UPLOAD_FREEZE",
            "File intake is briefly paused for storage reconciliation.",
        );
        let binding_error = BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENT_UPLOAD_FREEZE",
            "File binding is briefly paused for storage reconciliation.",
        );
        let publication_error = BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENT_UPLOAD_FREEZE",
            "File intake and publication are briefly paused for storage reconciliation.",
        );

        // Frozen (strict "true"): every variant throws, each with its
        // operation-specific retained message.
        let frozen_env = env(&[("ERPX_ATTACHMENT_UPLOAD_FREEZE", "true")]);
        let lookup = |name: &str| frozen_env.get(name).cloned();
        assert_eq!(
            require_attachment_uploads_not_frozen_intake(&lookup),
            Err(intake_error.clone())
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_binding(&lookup),
            Err(binding_error.clone())
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_publication(&lookup),
            Err(publication_error.clone())
        );

        // Not frozen: absent, and every non-"true" spelling, passes; the
        // freeze helpers gate on the freeze flag alone.
        for map in [
            env(&[]),
            env(&[("ERPX_ATTACHMENT_UPLOAD_FREEZE", "false")]),
            env(&[("ERPX_ATTACHMENT_UPLOAD_FREEZE", "TRUE")]),
            env(&[("ERPX_ATTACHMENT_UPLOAD_FREEZE", "1")]),
            env(&[("ERPX_ATTACHMENT_UPLOAD_FREEZE", "")]),
        ] {
            let lookup = |name: &str| map.get(name).cloned();
            assert_eq!(
                require_attachment_uploads_not_frozen_intake(&lookup),
                Ok(()),
                "{map:?}"
            );
            assert_eq!(
                require_attachment_uploads_not_frozen_binding(&lookup),
                Ok(()),
                "{map:?}"
            );
            assert_eq!(
                require_attachment_uploads_not_frozen_publication(&lookup),
                Ok(()),
                "{map:?}"
            );
        }

        // Independence from the v2 flags: frozen throws even when v2 is
        // enabled, and unfrozen passes even when v2 is disabled (callers
        // compose require_attachments_v2 first where required, exactly as
        // the composition finance gate does).
        let enabled_frozen = env(&[
            ("ERPX_ATTACHMENTS_V2", "true"),
            ("ERPX_ATTACHMENT_UPLOAD_FREEZE", "true"),
        ]);
        let lookup = |name: &str| enabled_frozen.get(name).cloned();
        assert_eq!(
            require_attachment_uploads_not_frozen_intake(&lookup),
            Err(intake_error)
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_binding(&lookup),
            Err(binding_error)
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_publication(&lookup),
            Err(publication_error)
        );

        let disabled_unfrozen = env(&[("ERPX_ATTACHMENTS_V2", "false")]);
        let lookup = |name: &str| disabled_unfrozen.get(name).cloned();
        assert_eq!(
            require_attachment_uploads_not_frozen_intake(&lookup),
            Ok(())
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_binding(&lookup),
            Ok(())
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_publication(&lookup),
            Ok(())
        );
    }

    #[test]
    fn retained_constants_match_typescript() {
        assert_eq!(ATTACHMENT_MAX_BYTES, 10 * 1024 * 1024);
        assert_eq!(ATTACHMENT_RESERVATION_MS, 900_000);
        assert_eq!(ATTACHMENT_DRAFT_MS, 604_800_000);
    }
}
