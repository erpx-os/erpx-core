//! Public surface for the native R3 RFQ owner slice.
//!
//! Composition mounts the router, supplies the backend that resolves the
//! Account session, Company scope, purchased-package admission, workflow
//! write and workflow command, and runs the owner SQL on the caller's
//! Holding unit. Consumers never import adapter internals.
pub use crate::adapters::native_r3_rfq_http::{
    rfq_act_in_transaction, rfq_create_in_transaction, rfq_router, PgRfqHttpBackend,
    RfqActorOf, RfqHttpBackend, RfqHttpFuture, RfqHttpRequest, RfqHttpResponse, RfqHttpTarget,
};
pub use crate::adapters::native_r3_rfq_read::{rfq_read_in_unit, PgRfqRead, DETAIL_SQL, WORKSPACE_SQL};
pub use crate::adapters::rfq_write_staging::{
    pg_rfq_http_backend_with_staging, PgRfqWriteStaging, RfqEvidenceBindingFactory,
};
pub use crate::adapters::native_r3_rfq_write::{
    PgRfqWrite, CONFIGURATION_SQL, PRODUCT_GUARD_SQL, PRODUCT_SQL, REQUEST_APPROVAL_GUARD_SQL,
    SUPPLIER_GUARD_SQL, SUPPLIER_SQL, VERSION_GUARD_SQL, WAREHOUSE_GUARD_SQL, WAREHOUSE_SQL,
};
pub use crate::application::native_r3_rfq::{
    rfq_act, rfq_create, rfq_detail, rfq_workspace, RfqCommitPlan, RfqEventInsert,
    RfqEvidenceBinding, RfqEvidenceBindingPort, RfqFuture, RfqInsertPlan, RfqOfferInsertPlan,
    RfqOfferLineInsert, RfqNoticePort, RfqReadRepository, RfqSourceAuthority,
    RfqWriteRepository, RfqWriteStaging, StoredRfqReceipt,
};
pub use crate::domain::native_r3_rfq::{
    assert_rfq_setup, current_offers, current_request_version, exact_conversion, fingerprint, idempotency_conflict,
    incomplete_receipt, independent_rfq_reviewer, invalid_receipt, map_rfq_demand, not_found,
    operation_for_action, prepare_rfq_offer, receipt_value, rfq_changed, rfq_demand,
    source_blocked, today, validate_detail, validate_workspace, RfqActionCommand, RfqActor,
    RfqAuthority, RfqConfigFact, RfqCreateCommand, RfqCreateLineInput, RfqDemand,
    RfqMapping, RfqOfferCommand, RfqOfferLineInput, RfqProductFact, RfqRecordReceipt,
    RfqSource, RfqSourceItem, RfqSourceRequest, RfqSupplierFact, RfqTransitionCommand,
    RfqWarehouseFact, Row, OPERATION_CREATE,
};
