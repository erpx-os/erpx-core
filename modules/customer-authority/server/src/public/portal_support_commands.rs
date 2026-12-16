//! Native staff portal-support commands.
pub use crate::adapters::portal_support_commands::{
    PgPortalSupportCommands, ResponseRow, SourceRow,
};
pub use crate::adapters::portal_support_commands_http::{
    CustomerAckBackend, CustomerAckRequest, CustomerTarget, StaffBackend, StaffCommand,
    StaffRequest, SupportFuture, SupportReply, SupportTarget, portal_support_customer_router,
    portal_support_staff_router, staff_browser_command,
};
pub use crate::domain::portal_support_commands::*;
