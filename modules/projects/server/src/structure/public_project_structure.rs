//! Native Projects work-structure and handoff command interface.
pub use crate::structure::application_project_structure::{
    ProjectStructureCommandRepository, ProjectStructureFuture, execute_structure_command,
};
pub use crate::structure::adapters_project_structure::PgProjectStructureCommands;
pub use crate::structure::domain_project_structure::{
    ActualSourceKind, ApprovedCost, ApprovedTime, ProjectHandoffFact, ProjectPackageFact,
    ProjectStructureActor, ProjectStructureCommand, ProjectStructureReceipt, ProjectStructureTask,
    ProjectTaskBinding, StoredStructureReceipt, StructurePlan, StructurePlanAction,
    structure_fingerprint,
};
