//! Native CRM lead-create / qualify intake and identity command surface.
//!
//! Composition mounts the intake and account HTTP routers with a thin
//! delegate: resolve the current Account session and selected
//! Company/branch/department scope, build the [`IntakeDescriptor`] from
//! the validated plan, run the Workflow ledger with the descriptor's
//! operation/record/purpose/capabilities/permissions and canonical input,
//! and call the owner prepare/apply functions in the retained unit
//! (`PgCrmLeadCommands::prepare_lead_create` /
//! `apply_lead_create_retained`, `PgCrmIdentityFamily::prepare_*` and the
//! existing account/identity apply functions). Purchase admission,
//! authority and replay disposition stay in composition; the descriptor
//! is the exact contract they consume.
pub use crate::adapters::intake::{
    prepare_lead_create, require_account_source, require_contact_source,
    require_guest_link_source,
};
pub use crate::domain::intake::{
    CREATE_LEAD_OPERATION, CrmPurpose, CrmTargetKind, IntakeDescriptor, require_selected_branch,
};
