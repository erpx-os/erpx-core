//! Native Finance asset commands for the catch-all surface.
pub use crate::adapters::asset_accounting_postgres::ScopedAssetAccountingPorts;
pub use crate::adapters::finance_asset_command::{
    AssetActivateInput, AssetCancelInput, AssetCommandFacts, AssetCreateInput,
    AssetDepreciateInput, AssetEditInputMirror, AssetPrepareDisposalInput,
    activate_financial_asset, activate_financial_asset_on, cancel_financial_asset,
    cancel_financial_asset_on, create_financial_asset, create_financial_asset_on,
    decide_financial_asset_disposal, decide_financial_asset_disposal_on,
    depreciate_financial_asset, depreciate_financial_asset_on, edit_financial_asset,
    edit_financial_asset_on, prepare_financial_asset_disposal,
    prepare_financial_asset_disposal_on,
};
