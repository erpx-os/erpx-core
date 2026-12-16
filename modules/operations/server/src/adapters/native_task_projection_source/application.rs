//! Application port and handler for the native task projection source read.
//!
//! The owner reader executes the statement and returns typed rows. No
//! TypeScript caller receives SQL text, and no caller-side fallback exists.

use super::domain::TaskProjectionSourceRow;
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// The owner read future for one projection source row.
pub type TaskProjectionSourceReadFuture<'a> = Pin<
    Box<dyn Future<Output = Result<Option<TaskProjectionSourceRow>, BusinessError>> + Send + 'a>,
>;

/// Owner reader port. Implementations execute the SQL and return typed rows.
pub trait TaskProjectionSourceRead: Send + Sync {
    fn read<'a>(&'a self, id: &'a str) -> TaskProjectionSourceReadFuture<'a>;
}

/// Validation and response assembly stay in the HTTP layer; the handler only
/// transports the resulting rows.
#[derive(Clone)]
pub struct TaskProjectionSourceReadHandler {
    reader: Arc<dyn TaskProjectionSourceRead>,
}

impl TaskProjectionSourceReadHandler {
    pub fn new(reader: Arc<dyn TaskProjectionSourceRead>) -> Self {
        Self { reader }
    }

    pub fn read<'a>(&'a self, id: &'a str) -> TaskProjectionSourceReadFuture<'a> {
        self.reader.read(id)
    }
}
