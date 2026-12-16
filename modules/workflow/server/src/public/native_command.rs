//! Owner-local native Workflow command router and serializable executor.
pub use crate::adapters::native_command::{
    NativeCommand, NativeCommandHttpBackend, NativeCommandHttpFuture, NativeCommandHttpRequest,
    NativeCommandHttpTarget, NativeReceipt, NativeStatement, admit, execute_native_command,
    native_command_router,
};
