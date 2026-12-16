//! Owner-local Finance chart accounts backend: session port, permission
//! and Company-scope gates, and the serializable owner unit.
pub use crate::adapters::finance_chart_accounts_backend::{
    BridgeFinanceChartAccountsSessionPort, FinanceChartAccountsBackend,
    FinanceChartAccountsSession, FinanceChartAccountsSessionContext,
    FinanceChartAccountsSessionFuture, FinanceChartAccountsSessionPort,
    FinanceChartAccountsSessionResolver, UnavailableFinanceChartAccountsSessionPort,
};
