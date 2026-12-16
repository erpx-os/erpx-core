//! Native Finance asset commands for the catch-all surface.
pub use crate::adapters::finance_asset_command::{
    AssetActivateInput, AssetCancelInput, AssetCommandFacts, AssetCreateInput,
    AssetDepreciateInput, AssetEditInputMirror, AssetPrepareDisposalInput,
    activate_financial_asset, cancel_financial_asset, create_financial_asset,
    decide_financial_asset_disposal, depreciate_financial_asset, edit_financial_asset,
    prepare_financial_asset_disposal,
};
