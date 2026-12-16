//! Owner-local Finance tax-identity command HTTP ingress.
pub use crate::adapters::finance_tax_identity_command_http::{
    FinanceTaxIdentityCommandHttpBackend, FinanceTaxIdentityCommandHttpFuture,
    FinanceTaxIdentityCommandHttpState, FinanceTaxIdentityCommandHttpTarget,
    FinanceTaxIdentityCommandOriginPolicy, FinanceTaxIdentityCommandResponse,
    FinanceTaxIdentityDecideRequest, FinanceTaxIdentityPrepareRequest,
    finance_tax_identity_command_http_router,
    finance_tax_identity_command_http_router_with_origin_policy,
};
