//! Owner-local Finance acquisition-edition command HTTP ingress.
pub use crate::adapters::finance_acquisition_edition_command_http::{
    FinanceAcquisitionEditionCommandHttpBackend, FinanceAcquisitionEditionCommandHttpFuture,
    FinanceAcquisitionEditionCommandHttpState, FinanceAcquisitionEditionCommandHttpTarget,
    FinanceAcquisitionEditionCommandResponse,
    FinanceAcquisitionEditionDecideRequest, FinanceAcquisitionEditionPrepareRequest,
    finance_acquisition_edition_command_http_router,
    finance_acquisition_edition_command_http_router_with_origin_policy,
};
