//! Files-owned portal/collaboration attachment policy and composition ports.
//!
//! Pure decisions live in `domain::portal_collaboration_policy`; owner fact
//! reads and version guard/step execution are the application ports below,
//! supplied by composition on the caller's connection. Nothing here grants
//! authority by itself: each port implementation must retain its owner's
//! visibility/purchase witness, and the caller must still validate the
//! registered Files policy entry.
pub use crate::application::portal_collaboration_policy::{
    PortalBindingFactsPort, PortalBindingQuery, PortalCollaborationVersionPort, VersionGuard,
    ReadableSocialPostPort, SupportIncidentFactsPort,
    authorize_portal_collaboration_attachment_target, portal_binding_query,
    portal_collaboration_attachment_record_version_step,
    portal_collaboration_attachment_target_version_guard,
};
pub use crate::domain::portal_collaboration_policy::{
    Operation, PortalBindingFacts, PortalCollaborationActor, PortalCollaborationPolicy,
    PortalCollaborationScope, PortalTargetKind, SocialPostFacts, SupportIncidentFacts,
    expected_social_purpose, is_external_customer, owns_version_guard, owns_version_step,
    portal_binding_precheck, portal_binding_scope, portal_collaboration_policies,
    social_post_scope, support_incident_scope, target_kind,
};
