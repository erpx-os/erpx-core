//! Stable owner surface for the Benefits election work-queue read.
//!
//! Work Projection binds this port on its serializable Holding
//! transaction: construct `PgBenefitsWorkspaceRead` over the caller's
//! connection, supply the current People worker/name port and the
//! `people.benefits` entitlement port from composition, call
//! [`benefit_work`] with the selected-context [`BenefitsActor`], and
//! feed the returned [`BenefitWorkRows`] to the retained mapper
//! (field-for-field: `rows` are the active
//! [`BenefitWorkElectionRow`]s with their per-election
//! `acknowledged_by`, `settle_existing` is the workspace purchase fact
//! the retained redaction consumes). Authorization and owner 403/404
//! refusals arrive as empty rows (see the application module); the
//! `benefits` module job gate and any `!beta` handling remain Work
//! Projection binding concerns inspected before this read is invoked.
//! The caller reads the actor's Person from its own authorized context
//! and passes it to the row mapping helpers
//! ([`BenefitWorkElectionRow::can_act`]/[`BenefitWorkElectionRow::queue`]/
//! [`BenefitWorkElectionRow::relationships`]); bindings that supply
//! purchase controls directly can instead use the `purchase_*` helpers
//! and skip the source when [`purchase_visible`] is false.
//!
//! The dependent leg ([`benefit_dependents_work`]) is the retained
//! workspace dependents read on the same binding shape: always the
//! actor's current worker dependents (never reviewer-widened, every
//! status retained), deny-to-empty on owner 403/404 refusals, and the
//! workspace purchase settle-existing fact for the retained redaction.
//! [`dependent_actor_person_id`] reproduces the retained `actorPerson`
//! dependents leg (`dependents[0].person_id`) for a binding that still
//! derives its Person that way; bindings with an authorized Person
//! should prefer it, as the Work Projection probe does.
pub use crate::adapters::workspace::PgBenefitsWorkspaceRead;
pub use crate::application::benefit_work::{
    benefit_dependents_work, benefit_work, BenefitsDependentWorkRepository, BenefitsWorkRepository,
};
pub use crate::domain::benefit_work::{
    dependent_actor_person_id, is_work_status, purchase_visible, settle_existing_of,
    validate_dependent_work_rows, validate_work_rows, BenefitDependentWorkPresentation,
    BenefitDependentWorkRows, BenefitWorkDependentRow, BenefitWorkElectionRow,
    BenefitWorkPresentation, BenefitWorkRows,
};
