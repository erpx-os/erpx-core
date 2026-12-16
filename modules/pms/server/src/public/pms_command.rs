//! Native PMS command ledger port (executeCommand retirement slice).
//!
//! Composition supplies the current actor and one serializable Holding unit.
//! The owner crate owns the receipt/audit/outbox SQL; replay and assertions stay
//! in the TypeScript caller.
pub use crate::adapters::pms_command_http::{
    PmsCommandBackend, PmsCommandFuture as PmsCommandHttpFuture, PmsCommandRequest,
    PmsCommandTarget, pms_command_company_router, pms_command_router,
};
pub use crate::adapters::pms_command_postgres::{
    PgPmsCommandLedger, business as pms_command_business,
};
pub use crate::application::pms_command::{
    PmsCommandFuture as PmsCommandUseCaseFuture, PmsCommandRepository, commit as commit_pms_command,
};
pub use crate::domain::pms_command::{PmsCommandLedger, PmsEventScope};
