//! Public surface for the Finance-owned Assets accounting commands.
//!
//! Composition mounts the backend on the Assets router target
//! (`erpx_assets_server::public::asset_accounting_http::AssetAccountingTarget`
//! with `backend: Arc::new(FinanceAssetAccountingBackend::new(auth, ports,
//! prerequisites))`). Until Postgres authority/ports are wired, use
//! `FinanceAssetAccountingBackend::fail_closed()`.
pub use crate::adapters::asset_accounting_backend::{
    FinanceAssetAccountingBackend, UnavailableAssetAccountingAuthority,
    UnavailableAssetAccountingPorts, UnavailableAssetPostingPrerequisites, unavailable,
};
pub use crate::adapters::asset_accounting_memory::InMemoryAssetAccountingPorts;
pub use crate::adapters::asset_accounting_postgres::{
    AssetAuthorizationPort, AssetDecisionPort, AssetDecisionRecord, AssetJournalPort, AssetMoneyPort,
    AssetPolicyDisposalPort, PgAssetAccountingPorts, PgAssetAccountingPortsOptions,
};
pub use crate::application::assets_accounting::{
    AssetAccountingActor, AssetAccountingAuthorityPort, AssetAccountingPorts,
    AssetAccountingService, AssetPermission, AssetPortFuture, AssetPostingPrerequisitePort,
    CommitActivate, CommitCancel, CommitCreate, CommitDepreciation, CommitDisposal, CommitEdit,
    CommitPrepareDisposal, DepreciationHistoryRow, DisposalAction, JournalPreparationInput,
    JournalPreparationLine, MoneySnapshotInput, PolicyDisposalStatus, PreparedJournal,
};
pub use crate::domain::assets_accounting::{
    Asset, AssetAccount, AssetActivationInput, AssetDecisionInput, AssetDepreciationInput,
    AssetDisposalInput, AssetEditInput, AssetInput, AssetPolicyDisposal, AssetPolicyDisposalInput,
    Disposal, DisposalAccount,
};
pub use crate::domain::assets_posting_setup::{AssetPostingSetupKind, AssetPostingSetupRequest};
