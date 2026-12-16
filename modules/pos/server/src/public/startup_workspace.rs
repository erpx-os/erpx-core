//! Public owner port for the native POS startup workspace assembler.
//!
//! Stable re-exports for composition: the assembler, its actor/role types,
//! its ports trait and raw read rows. The settings/registers port fits the
//! pool-backed `PgStartupFactsRead` through the `From` conversions below;
//! every other port is bound by composition on the caller's Holding unit.

pub use crate::adapters::native_r3_l10_startup_facts::{Register, Settings, StartupFacts};
pub use crate::application::startup_workspace::{
    BootstrapRefs, CAPABILITIES, EffectiveFinance, FinanceMasterSource, MasterChoices,
    PurchasedAccess, PurchasedAccesses, RawOrgNode, RawProduct, RawWarehouse, StartupRole,
    StartupWorkspaceActor, StartupWorkspaceFuture, StartupWorkspacePorts, WorkspaceFacts,
    WorkspaceSettings, authority_image, permission, pos_startup_workspace, same_person,
};
pub use crate::domain::startup::StartupRegister;

impl From<Settings> for WorkspaceSettings {
    fn from(row: Settings) -> Self {
        Self {
            version: row.version,
            accounting_prepared_by: row.accounting_prepared_by,
            accounting_approved_by: row.accounting_approved_by,
        }
    }
}

impl From<Register> for StartupRegister {
    fn from(row: Register) -> Self {
        Self {
            id: row.id,
            branch_id: row.branch_id,
            warehouse_id: row.warehouse_id,
            name: row.name,
            mode: row.mode,
            active: row.active,
            version: row.version,
        }
    }
}

impl From<StartupFacts> for WorkspaceFacts {
    fn from(facts: StartupFacts) -> Self {
        Self {
            settings: facts.settings.map(WorkspaceSettings::from),
            registers: facts
                .registers
                .into_iter()
                .map(StartupRegister::from)
                .collect(),
        }
    }
}
