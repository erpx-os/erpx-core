//! Public surface for the exact-path `GET|POST .../operations` route.
pub use crate::adapters::native_r3_operations::{
    FieldOperationsPort, FieldRoutingPort, NativeR3OperationsTarget, PgFieldRoutingPort,
    UnboundFieldOperationsPort, native_r3_operations_http_router,
};
pub use crate::adapters::native_field_operations_loopback::{
    FieldOperationsHolding, FieldOperationsReply, FieldOperationsRequest,
    FieldOperationsTransport, LoopbackFieldOperationsPort, ReqwestFieldOperationsTransport,
};
pub use crate::domain::native_r3_operations::{
    FIELD_SERVICE_ORDER, OPERATIONS_PATH, browser_envelope, classify_routing, expected_receipt,
    get_field_fallback, merge_field_detail, receipt_matches,
};
