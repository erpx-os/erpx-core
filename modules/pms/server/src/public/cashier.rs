//! Native PMS staff-receipt cashier ports and the PostgreSQL owner adapter.
//! Composition supplies the current Account/assignment authority and the
//! serializable unit; this module mints no authority. Finance journal
//! posting and receipt-document issuance are declarative effects posted by
//! composition through the Finance owner port on the same unit.
pub use crate::adapters::cashier_http::{
    PmsCashierHttpBackend, PmsCashierHttpCommandRequest, PmsCashierHttpContext,
    PmsCashierHttpFuture, PmsCashierHttpResponse, PmsCashierHttpTarget,
    decode_command as decode_cashier_command, pms_cashier_router,
};
pub use crate::adapters::cashier_postgres::{
    PgPmsCashierRepository, lock_cashier_sources,
};
pub use crate::application::cashier::{
    PmsCashierEffectsOut, PmsCashierOutcome, PmsCashierProperty, PmsCashierRepository,
    cashier_request_hash, pms_cashier,
};
pub use crate::application::room_board::PmsBoardFuture;
pub use crate::domain::cashier::{
    MAX_ENTRIES, MAX_HOLDS, MAX_ID, MAX_MONEY, MAX_REFUNDS, MAX_TEXT, PmsCashierActor,
    PmsCashierCommand, PmsCashierDocument, PmsCashierEffects, PmsCashierFacts, PmsCashierInput,
    PmsCashierMethod, PmsCashierOperation, PmsCashierPlan, PmsCashierPosting,
    PmsCashierPostingLine, PmsCashierResult, invalid as cashier_invalid, plan_cashier,
    proportion, read_limit as cashier_read_limit, receipt_credit_required,
    record_invalid as cashier_record_invalid,
};
