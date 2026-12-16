//! Files-owned Project attachment policy and composition port.
//!
//! Pure decisions live in `domain::project_policy`; the owner fact
//! read is the application port below, supplied by composition on
//! the caller's connection. Nothing here grants authority by itself:
//! the port implementation must execute the registered Projects owner
//! read (`RD_ATTACHMENT_PROJECT_OWNER`) with its exact binds and
//! retain the owner/member visibility predicate, and the caller must
//! still validate the registered Files policy entry.
//! `authorize_project_attachment_target` returns `Ok(None)` outside
//! `project` so composition can fall through to the next branch,
//! exactly as in TypeScript.
pub use crate::application::project_policy::{
    ProjectFactsPort, authorize_project_attachment_target,
};
pub use crate::domain::project_policy::Operation as ProjectOperation;
pub use crate::domain::project_policy::{
    ProjectActor, ProjectFacts, ProjectScope, ProjectTargetKind, project_required_permission,
    project_scope, target_kind,
};
