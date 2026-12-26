//! Query port and handler for the lane-32 Workflow failed-metrics read.
//! No SQL is assembled here; the owner postgres adapter owns the statement.

use super::domain::FailedMetrics;
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FailedMetricsReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait FailedMetricsRead: Send + Sync {
    fn failed<'a>(&'a self, company_id: &'a str) -> FailedMetricsReadFuture<'a, i64>;
}

impl FailedMetricsRead for Arc<dyn FailedMetricsRead> {
    fn failed<'a>(&'a self, company_id: &'a str) -> FailedMetricsReadFuture<'a, i64> {
        (**self).failed(company_id)
    }
}

/// Bounded query handler. It owns the shape invariant; no caller can supply a
/// statement or widen the scope.
pub struct ReadFailedMetrics<R: FailedMetricsRead>(R);

impl<R: FailedMetricsRead> ReadFailedMetrics<R> {
    pub fn new(reader: R) -> Self {
        Self(reader)
    }

    pub fn reader(&self) -> &R {
        &self.0
    }

    pub async fn execute(&self, company_id: &str) -> Result<FailedMetrics, BusinessError> {
        if company_id.is_empty() || company_id.chars().count() > 200 {
            return Err(super::domain::unauthenticated());
        }
        let count = self.0.failed(company_id).await?;
        FailedMetrics::new(count)
    }
}
