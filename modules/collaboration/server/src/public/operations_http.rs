//! Operations workspace HTTP ingress (collaboration slice). No session,
//! Company or member authority here; every port defaults fail-closed
//! until composition binds the operations/field owners. G-O1: this path
//! collides with the operations-owner router — mount exactly one (this
//! router replaces the owner merge at the lead landing, never both).
pub const CONTRACT_VERSION: &str = "collaboration.operations.http.v1";

pub use crate::adapters::operations_http::{
    OperationsFieldClass, OperationsHttpBackend, OperationsHttpCommandRequest,
    OperationsHttpFieldCommandRequest, OperationsHttpFieldDetailRequest, OperationsHttpFuture,
    OperationsHttpReadRequest, OperationsHttpState, OperationsHttpTarget, OperationsReadKind,
    command_operations, operations_entity, operations_field_class, operations_router,
    read_operations, unavailable,
};
