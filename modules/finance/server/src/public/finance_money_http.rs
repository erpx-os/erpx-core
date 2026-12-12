//! Owner-local Finance holdings money HTTP ingress.
pub use crate::adapters::finance_money_http::{
    FinanceMoneyHttpBackend, FinanceMoneyHttpFuture, FinanceMoneyHttpRequest,
    FinanceMoneyHttpState, FinanceMoneyHttpTarget, FinanceMoneyMethod, FinanceMoneyOriginPolicy,
    ResolvedFinanceMoneyActor, finance_money_http_router,
    finance_money_http_router_with_origin_policy,
};
