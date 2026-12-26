//! Public surface for the native Manufacturing production order command.
//!
//! Composition mounts the router, supplies the backend that resolves the
//! Account session and Company/branch scope, runs replay/commit and the
//! owner writes inside the caller Holding transaction, and executes the
//! owner SQL through [`PgProductionOrderRead`] and the executor
//! prepare/apply/retain core. Consumers never import adapter internals.
pub use crate::adapters::production_order_command_executor::{
    AccountingProfileFacts, CommercialProductionOrderPurchaseGate, DenyProductionOrderActorSource,
    DenyProductionOrderPurchaseGate, DenyProductionOrderReportPostingPort, ExecError, Field,
    GUARD_APPROVED_PROFILE_SQL, GUARD_COMPLETED_ROUTING_SQL, GUARD_FUNCTIONAL_CURRENCY_RAW,
    GUARD_FUNCTIONAL_CURRENCY_SQL, GUARD_INDEPENDENT_QC_SQL, GUARD_ORDER_VERSION_SQL,
    GUARD_ROUTING_SEQUENCE_SQL, HoldingProductionOrderIdentityPort, LOCK_ORDER_SQL,
    LOCK_SOURCES_SQL, PROFILE_APPROVED_SQL, PgProductionOrderBackend, ProductionOrderActorSource,
    ProductionOrderAuthority, ProductionOrderDisposition, ProductionOrderEffects,
    ProductionOrderGateFuture, ProductionOrderIdentityFacts, ProductionOrderIdentityPort,
    ProductionOrderIdentityRequest, ProductionOrderPostingFuture, ProductionOrderPurchaseGate,
    ProductionOrderReportPostingPort, ReportPostingPrepared, ReportPostingRequest, ResolvedActor,
    STOCK_AVAILABILITY_GUARD_RAW, STOCK_AVAILABILITY_GUARD_SQL, STOCK_LOCK_SQL,
    SessionProductionOrderActorSource, WorkAuthorityFacts, fingerprint_preimage, lock_sources,
    order_id_from_input, outbox_payload_json, purchase_purpose, receipt_authority_json,
    resolved_actor_from_facts, to_pg_binds, valid_command_key, validate_resolved,
};
pub use crate::adapters::production_order_command_http::{
    ProductionOrderHttpBackend, ProductionOrderHttpFuture, ProductionOrderHttpRequest,
    ProductionOrderHttpResponse, ProductionOrderHttpTarget, production_order_command_router,
};
pub use crate::adapters::production_order_command_postgres::{
    ATTACHMENT_SETS_SQL, OPERATION_SQL, PgProductionOrderRead, REPORT_ACTOR_SQL, SCOPED_ORDER_SQL,
    SPECIFICATION_LINES_SQL,
};
pub use crate::application::production_order_command::{
    AttachmentBindingPlan, AttachmentSetRow, MaterialRequirement, OperationEventPlan,
    OrderCommandPlan, OutputReportPlan, PostingPlan, ProductionOrderFuture,
    ProductionOrderRepository, RoutingOperation, ScopedOrder, SpecificationLine,
    change_manufacturing_order,
};
pub use crate::domain::production_order_command::{
    MaterialLotAllocation, OperationInput, OrderAction, OrderCommand, OutputLotAllocation,
    ProductionOrderActor, ReportInput, money_to_minor, parse_order_command, qty_to_milli, utc_date,
};
