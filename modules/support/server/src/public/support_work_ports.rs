//! PostgreSQL ticket/incident/session work ports.
//!
//! Composition binds these to `TicketPorts` / `IncidentPorts` /
//! `SessionPorts` on the snapshot connection: construct each port
//! with the caller connection plus the actor's current
//! `assignment_id`, `role` (predicate binds + receipt-hash inputs)
//! and snapshot `now`, project the authorized context onto the
//! domain actors (scope, permission booleans
//! `can_read`/`can_create`/`can_write`/`can_manage`/`can_work` from
//! `support.read`/`records.read`/`support.create`/`support.write`/
//! `support.manage`/`support.work` as the retained reads resolve
//! them, same-person ids), and call the application `work()`.
//! Reads execute the registered owner plans verbatim; `replay`
//! reads the retained command receipts; `commit_*` fail loud
//! `Unavailable` (command execution stays with the native command
//! bindings — these ports never fake a commit).
pub use crate::adapters::support_work_ports::{
    PgIncidentPorts, PgSessionPorts, PgTicketPorts,
};
