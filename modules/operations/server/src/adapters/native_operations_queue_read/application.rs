//! Application port and handler for the native Operations queue reads.
//!
//! The owner reader executes the statements and returns typed rows. No
//! TypeScript caller receives SQL text, and no caller-side fallback exists.

use super::domain::{ExceptionEventRow, QueuePolicyRow};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// The owner read future for one bounded row list.
pub type OperationsQueueReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reader port. Implementations execute the SQL and return typed rows.
pub trait OperationsQueueRead: Send + Sync {
    /// The published queue policies of one Company, excluding the
    /// Field-only policies the legacy queue never showed.
    fn policies<'a>(
        &'a self,
        company_id: &'a str,
    ) -> OperationsQueueReadFuture<'a, Vec<QueuePolicyRow>>;

    /// The evidence history of one exception, ordered by version.
    fn events<'a>(
        &'a self,
        exception_id: &'a str,
    ) -> OperationsQueueReadFuture<'a, Vec<ExceptionEventRow>>;
}

/// Validation and response assembly stay in the HTTP layer; the handler only
/// transports the resulting rows.
#[derive(Clone)]
pub struct OperationsQueueReadHandler {
    reader: Arc<dyn OperationsQueueRead>,
}

impl OperationsQueueReadHandler {
    pub fn new(reader: Arc<dyn OperationsQueueRead>) -> Self {
        Self { reader }
    }

    pub fn policies<'a>(
        &'a self,
        company_id: &'a str,
    ) -> OperationsQueueReadFuture<'a, Vec<QueuePolicyRow>> {
        self.reader.policies(company_id)
    }

    pub fn events<'a>(
        &'a self,
        exception_id: &'a str,
    ) -> OperationsQueueReadFuture<'a, Vec<ExceptionEventRow>> {
        self.reader.events(exception_id)
    }
}
