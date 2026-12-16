//! Native work-capability and href ports for Operations guided-intake.
pub use crate::adapters::work_capability_probes::read_guided_intake_capabilities;
pub use crate::domain::guided_intake_ports::{
    GuidedIntakeCapabilities, GuidedIntakeHrefs, GuidedIntakeTarget, GuidedIntakeWorkspaceScope,
    guided_intake_hrefs, guided_intake_workspace_base,
};
