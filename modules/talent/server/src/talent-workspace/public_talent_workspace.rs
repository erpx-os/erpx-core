//! Stable owner surface for the Talent workspace read.
//!
//! Composition binds this port on its serializable Holding
//! transaction: construct [`PgTalentWorkspace`] over the caller's
//! connection and call [`talent_workspace`] with the selected-context
//! [`TalentActor`]. The result is field-for-field the retained
//! `createTalentWorkspace` shape — `requisitions`, `candidates`,
//! `applications`, `people`, `actor_id`, `can_review` — and, unlike
//! the work queue, authorization denial and owner-read refusals
//! propagate as errors (see the application module).
//!
//! Binding-side gates the owner port deliberately does not
//! re-decide, mirroring the retained `talentWorkspace` wrapper:
//! the `talent` module gate, and the four-capability
//! purchased-history gate over `recruit.positions`,
//! `recruit.candidates`, `recruit.applications` and
//! `recruit.offers` (purpose `history`). The composition binding
//! applies that gate (plus the wrapper's `canWrite` selected-context
//! check and `purchases` controls) before invoking this read and
//! surface denial as an error, never as rows.

pub use crate::native_talent_read_sql::adapters_native_talent_read_sql::{
    RD_RECRUITER_REFERENCES, RD_WORKSPACE_APPLICATIONS, RD_WORKSPACE_CANDIDATES,
    RD_WORKSPACE_REQUISITIONS,
};
pub use crate::talent_workspace::adapters_talent_workspace::PgTalentWorkspace;
pub use crate::talent_workspace::application_talent_workspace::{
    TalentWorkspaceFuture, TalentWorkspaceRead, talent_workspace,
};
pub use crate::requisition::domain_requisition::RequisitionRow;
pub use crate::talent_workspace::domain_talent_workspace::{
    TalentWorkspace, WorkspaceApplicationRow, WorkspaceCandidateRow, WorkspacePersonRow,
    source_invalid,
};
