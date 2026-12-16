//! Owner-local Finance calculation-run detail HTTP ingress.
pub use crate::adapters::finance_calculation_run_detail_http::{
    FinanceCalculationRunDetailHttpBackend, FinanceCalculationRunDetailHttpFuture,
    FinanceCalculationRunDetailHttpRequest, FinanceCalculationRunDetailHttpState,
    FinanceCalculationRunDetailHttpTarget, FinanceCalculationRunDetailOriginPolicy,
    finance_calculation_run_detail_http_router,
    finance_calculation_run_detail_http_router_with_origin_policy,
};
