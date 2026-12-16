//! Owner-local Finance ownership-edition command HTTP ingress.
pub use crate::adapters::finance_ownership_edition_command_http::{
    FinanceOwnershipEditionCommandHttpBackend, FinanceOwnershipEditionCommandHttpFuture,
    FinanceOwnershipEditionCommandHttpState, FinanceOwnershipEditionCommandHttpTarget,
    FinanceOwnershipEditionCommandResponse,
    FinanceOwnershipEditionDecideRequest, FinanceOwnershipEditionPrepareRequest,
    finance_ownership_edition_command_http_router,
    finance_ownership_edition_command_http_router_with_origin_policy,
};
