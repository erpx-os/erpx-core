//! Stable owner surface for the Projects handoff work-queue read.
//!
//! Work Projection binds this port on its serializable Holding
//! transaction: construct [`PgProjectHandoffWork`] over the caller's
//! connection, resolve the actor and the `projects.handover` purchase
//! facts on that same connection, call [`project_handoff_work`], and map
//! each [`ProjectHandoffWorkRow`] with its retained presentation facts.
//!
//! Binding contract for composition's `projectHandoffWork` source:
//! - Job construction stays with Work Projection: the source is skipped
//!   entirely for beta actors and, in production, when the `projects`
//!   module is not enabled (the retained snapshot job semantics). The
//!   owner port itself denies to empty without `records.read`, the
//!   `projects` module, or a current selected-work authority — it never
//!   errors for those denials.
//! - Build [`ProjectHandoffWorkActor`] from the authorized work context:
//!   Company/user from the current selection, permissions and modules as
//!   admitted, `current_authority` from the current-work-authority witness
//!   resolved on the caller's connection (non-null selected assignment for
//!   this user/role), and the IAM same-person predicate for the actor.
//!   Branch/department may be carried but must not be expected to scope
//!   rows: the retained read has no branch/department predicate — Company,
//!   recipient-or-preparer and project owner-or-member scope is enforced
//!   by the `HANDOFF_WORK` owner SQL.
//! - Resolve the `projects.handover` capability facts on the same
//!   connection and pass them as the purchase: `history == false`
//!   contributes no rows without a read; apply
//!   [`ProjectHandoffWorkRow::purchase_can_act`]/
//!   [`ProjectHandoffWorkRow::purchase_queue`] when mapping (the base
//!   [`ProjectHandoffWorkRow::presentation`] facts predate the overlay).
//!   Pass `None` only when package enforcement is disabled.
//! - Map each row as `type:'project_handoff'`, `actionKind:'approval'`,
//!   `source:{kind:'project_handoff', id, version, label:'Project
//!   handoff', href}` from the row, with title/detail/status/updatedAt/
//!   queue/canAct/nextAction/responsibleQueue/relationship from the
//!   presentation (queue/canAct purchase-redacted).
//! - Once bound, remove `projectHandoffWork` from the unavailable-source
//!   list: owner denials arrive as an empty row list, never as an
//!   unavailable source; malformed rows still fail closed as unavailable.

pub use crate::handoffs::adapters_project_handoff_work::PgProjectHandoffWork;
pub use crate::handoffs::application_project_handoff_work::{
    ProjectHandoffWorkFuture, ProjectHandoffWorkRead, project_handoff_work,
};
pub use crate::handoffs::domain_project_handoff_work::{
    NEXT_ACTION_AWAIT, NEXT_ACTION_REVIEW, ProjectHandoffWorkActor, ProjectHandoffWorkPresentation,
    ProjectHandoffWorkRow, ProjectsHandoverPurchase, RESPONSIBLE_QUEUE, SOURCE_LABEL,
    purchase_visible, source_invalid,
};
