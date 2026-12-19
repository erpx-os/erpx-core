//! Files-owned public seam for the atomic Finance attachment binding command.
//!
//! Composition implements `FinanceAttachmentVersionPort` with the Finance
//! owner functions on the caller's connection, then mounts one command route
//! and writes the shared receipt/audit/outbox in that same unit. No SQL, plan
//! or sequencing statement is part of this interface.
pub use crate::adapters::finance_attachment_command::{
    bind_finance_attachment, execute_on_unit, unit_error,
};
pub use crate::application::finance_attachment_command::{
    BumpVersion, FINANCE_BINDING_TYPE, FinanceAttachmentActor, FinanceAttachmentCommand,
    FinanceAttachmentResult, FinanceAttachmentVersionPort, FinanceVersionStep,
    NoFinanceAttachmentVersionPort, accept_step, validate,
};
