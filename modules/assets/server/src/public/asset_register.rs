//! Native physical Asset register, condition, placement, maintenance
//! lifecycle and retirement contract. Consumers use these named exports; no
//! SQL relation or adapter-private type escapes the crate.
pub use crate::register::postgres::{
    AcquisitionCostProvider, AcquisitionCostEffect, RetainedAcquisitionCostProvider, AssetChangeReceipt, PgAssetRegister,
};
pub use crate::register::application::{
    AcquisitionCostPort, Asset, AssetActor, AssetChangeOutcome, AssetChangeResult, AssetCurrencyCatalogue,
    AssetCommandLedger, AssetDetail, AssetEvent, AssetFuture, AssetRegisterFilter, AssetRepository, AssetWorkspace,
    AssetWorkspaceData, CreateAssetInput, FinanceAsset, FinanceCandidate, MaintenanceReference, NoCommandLedger,
    NodeOption, PersonOption, asset_detail, asset_workspace, asset_workspace_filtered, change_asset, create_asset,
    create_asset_in_unit, validate_registration_currency, asset_create_purchase_requirements, asset_action_purchase_requirements,
};
pub use crate::register::domain::{
    AssetAction, AssetChange, AssetChangeInput, AssetState, AssetTransition, NewAsset, asset_after,
    AssetPurchaseDisposition, AssetPurchasePurpose, AssetPurchaseRequirements,
    require_expected_version, require_independent_retirement_review, validate_currency,
    validate_date, validate_reason,
};
