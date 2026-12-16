//! Files-owned social-draft attachment policy and composition port.
//!
//! Pure decisions live in `domain::social_draft_policy`; the owner
//! upload guard is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must run the retained
//! two-stage Collaboration order (`createSocialUploadRead` draft /
//! author / edit guards over the `social_upload_draft`,
//! `social_source_published_post[_with_assignment]` and
//! `social_upload_published_comment` plans, then
//! `requireWorkSocialDraftRead` over `work_social_draft_target` with
//! the mapped purpose, current-actor fence, purchased-capability and
//! PMS-scope checks, and linked-post readability) on the caller's
//! unit, and the caller must still validate the registered Files
//! policy entry (`social_draft` / `post_image` / `record`).
//! `authorize_social_draft_attachment_target` returns `Ok(None)`
//! outside `social_draft` so composition can fall through to the next
//! branch, exactly as in TypeScript.
pub use crate::application::social_draft_policy::{
    SocialDraftFactsPort, SocialDraftQuery, authorize_social_draft_attachment_target,
    social_draft_query,
};
pub use crate::domain::social_draft_policy::Operation as SocialDraftOperation;
pub use crate::domain::social_draft_policy::{
    SocialDraftActor, SocialDraftFacts, SocialDraftScope, SocialDraftTargetKind,
    social_draft_editable, social_draft_read_purpose, social_draft_scope, target_kind,
};
