//! Application port for the native department override pending-request read.
//!
//! The owner reader executes the statement and returns typed rows. No
//! TypeScript caller receives SQL text, and no caller-side fallback exists.

use super::domain::PendingRequest;
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// The owner read future for the pending-request rows of one company.
pub type PendingRequestsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<PendingRequest>, BusinessError>> + Send + 'a>>;

/// Owner reader port. Implementations execute the owner statement.
pub trait PendingRequestsRead: Send + Sync {
    fn read<'a>(&'a self, company_id: &'a str) -> PendingRequestsFuture<'a>;
}

/// Validation and response assembly stay in the HTTP layer; the handler only
/// transports the resulting rows.
#[derive(Clone)]
pub struct PendingRequestsHandler {
    reader: Arc<dyn PendingRequestsRead>,
}

impl PendingRequestsHandler {
    pub fn new(reader: Arc<dyn PendingRequestsRead>) -> Self {
        Self { reader }
    }

    pub fn read<'a>(&'a self, company_id: &'a str) -> PendingRequestsFuture<'a> {
        self.reader.read(company_id)
    }
}
