//! Native Legal record-write HTTP contract (`settings`, `create`,
//! `update`).
//!
//! Composition mounts the router (or supplies the service to the
//! catch-all dispatcher), resolves the normal Account session to
//! `LegalAuxiliaryActor`, and calls `execute_records_write` with the
//! records hold notifier on the serializable Holding transaction unit.
pub use crate::adapters::legal_http_records_write::{
    LegalRecordsWriteActorFuture, LegalRecordsWriteCommandReply, LegalRecordsWriteHttpBackend,
    LegalRecordsWriteHttpCommandRequest, LegalRecordsWriteHttpFuture, LegalRecordsWriteHttpService,
    LegalRecordsWriteHttpSessionRequest, LegalRecordsWriteHttpTarget, RECORDS_WRITE_BODY_LIMIT,
    legal_records_write_router,
};
pub use crate::adapters::postgres_legal_records_write::{
    PgLegalRecordsWrite, execute_records_write, legal_records_write,
    legal_records_write_business_error,
};
pub use crate::application::legal_records_write::{
    CREATE_OPERATION, LegalRecordsWriteCommand, LegalRecordsWritePorts, SETTINGS_OPERATION,
    UPDATE_OPERATION, execute_create_command, execute_records_write_command,
    execute_settings_command, execute_update_command, parse_records_write_command,
};
