//! Process-env wrappers for the Files attachment feature verdicts
//! (retained TS `adapters/attachments/feature.ts`): every verdict
//! reads the environment at call time, exactly as the TS adapters
//! default `environment = process.env`. No database access.
//!
//! Composition binds `attachments_v2_readable()` (process env) as
//! the `attachments_v2_readable: bool` input of the people-payroll
//! expense full-approval port, selecting its v2 vs v1 requirements
//! plans exactly as retained `attachmentsV2Readable()` did.
use crate::adapters::attachment_create_set_use_cases::AttachmentCreateSetEnvironment;
use crate::adapters::attachment_link_use_cases::AttachmentLinkEnvironment;
use crate::domain::attachment_features as domain;
use erpx_platform_shared_server::public::BusinessError;

pub use crate::domain::attachment_features::{
    ATTACHMENT_DRAFT_MS, ATTACHMENT_MAX_BYTES, ATTACHMENT_RESERVATION_MS,
};

fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// `attachmentsV2Enabled()` over the process environment.
pub fn attachments_v2_enabled() -> bool {
    domain::attachments_v2_enabled(&process_env)
}

/// `attachmentsV2ReadOnly()` over the process environment.
pub fn attachments_v2_read_only() -> bool {
    domain::attachments_v2_read_only(&process_env)
}

/// `attachmentsV2Readable()` over the process environment.
pub fn attachments_v2_readable() -> bool {
    domain::attachments_v2_readable(&process_env)
}

/// `attachmentUploadsFrozen()` over the process environment.
pub fn attachment_uploads_frozen() -> bool {
    domain::attachment_uploads_frozen(&process_env)
}

/// `requireAttachmentsV2()` over the process environment.
pub fn require_attachments_v2() -> Result<(), BusinessError> {
    domain::require_attachments_v2(&process_env)
}

/// `requireAttachmentsV2Read()` over the process environment.
pub fn require_attachments_v2_read() -> Result<(), BusinessError> {
    domain::require_attachments_v2_read(&process_env)
}

/// Retained intake freeze throw over the process environment.
pub fn require_attachment_uploads_not_frozen_intake() -> Result<(), BusinessError> {
    domain::require_attachment_uploads_not_frozen_intake(&process_env)
}

/// Retained binding freeze throw over the process environment.
pub fn require_attachment_uploads_not_frozen_binding() -> Result<(), BusinessError> {
    domain::require_attachment_uploads_not_frozen_binding(&process_env)
}

/// Retained publication freeze throw over the process environment.
pub fn require_attachment_uploads_not_frozen_publication() -> Result<(), BusinessError> {
    domain::require_attachment_uploads_not_frozen_publication(&process_env)
}

/// Exact `AttachmentCreateSetEnvironment` snapshot over the process
/// environment (`domain::attachment_features` verdicts at call time),
/// so composition create bindings need no inline env reads.
pub fn create_set_environment() -> AttachmentCreateSetEnvironment {
    AttachmentCreateSetEnvironment {
        v2_enabled: attachments_v2_enabled(),
        v2_read_only: attachments_v2_read_only(),
        uploads_frozen: attachment_uploads_frozen(),
    }
}

/// Exact `AttachmentLinkEnvironment` snapshot over the process
/// environment, so composition link bindings need no inline env reads.
pub fn link_environment() -> AttachmentLinkEnvironment {
    AttachmentLinkEnvironment {
        v2_enabled: attachments_v2_enabled(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrappers_agree_with_domain_cores_over_process_env() {
        // No env mutation (parallel-safe): whatever the runner env
        // holds, each wrapper must equal its injected-env core.
        assert_eq!(
            attachments_v2_enabled(),
            domain::attachments_v2_enabled(&process_env)
        );
        assert_eq!(
            attachments_v2_read_only(),
            domain::attachments_v2_read_only(&process_env)
        );
        assert_eq!(
            attachments_v2_readable(),
            domain::attachments_v2_readable(&process_env)
        );
        assert_eq!(
            attachment_uploads_frozen(),
            domain::attachment_uploads_frozen(&process_env)
        );
        assert_eq!(require_attachments_v2(), domain::require_attachments_v2(&process_env));
        assert_eq!(
            require_attachments_v2_read(),
            domain::require_attachments_v2_read(&process_env)
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_intake(),
            domain::require_attachment_uploads_not_frozen_intake(&process_env)
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_binding(),
            domain::require_attachment_uploads_not_frozen_binding(&process_env)
        );
        assert_eq!(
            require_attachment_uploads_not_frozen_publication(),
            domain::require_attachment_uploads_not_frozen_publication(&process_env)
        );
        // Readable is exactly enabled-or-read-only in any env.
        assert_eq!(
            attachments_v2_readable(),
            attachments_v2_enabled() || attachments_v2_read_only()
        );
    }

    #[test]
    fn link_environment_mirrors_process_env_verdicts() {
        assert_eq!(
            link_environment(),
            AttachmentLinkEnvironment {
                v2_enabled: attachments_v2_enabled(),
            }
        );
    }

    #[test]
    fn create_set_environment_mirrors_process_env_verdicts() {
        assert_eq!(
            create_set_environment(),
            AttachmentCreateSetEnvironment {
                v2_enabled: attachments_v2_enabled(),
                v2_read_only: attachments_v2_read_only(),
                uploads_frozen: attachment_uploads_frozen(),
            }
        );
    }
}
