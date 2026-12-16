//! Owner-local Finance asset command HTTP ingress.
pub use crate::adapters::finance_asset_command_http::{
    FinanceAssetActivateRequest, FinanceAssetCommandHttpBackend, FinanceAssetCommandHttpFuture,
    FinanceAssetCommandHttpState, FinanceAssetCommandHttpTarget, FinanceAssetCommandOriginPolicy,
    FinanceAssetCommandResponse, FinanceAssetCreateRequest, FinanceAssetDecideDisposalRequest,
    FinanceAssetDecisionRequest, FinanceAssetDepreciateRequest, FinanceAssetEditRequest,
    FinanceAssetPrepareDisposalRequest, finance_asset_command_http_router,
    finance_asset_command_http_router_with_origin_policy,
};
