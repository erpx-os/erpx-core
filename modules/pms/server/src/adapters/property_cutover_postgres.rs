//! PostgreSQL owner adapter for the PMS property cutover-facts read.
//!
//! This is the only layer that executes SQL, and it executes none of its
//! own: the statement is the existing room-board owner read
//! (`adapters::room_board::property`, one `pms_properties` row by id), so
//! the snapshot facts come from the same planned query every other PMS
//! command already uses. The Company scope witness is the domain
//! projection — a row owned by another Company reads as absent. The caller
//! owns the connection and unit; this adapter never opens a transaction,
//! locks a row or writes anything.
use crate::application::property_cutover::{
    PmsPropertyCutoverFuture, PmsPropertyCutoverRepository,
};
use crate::domain::property_cutover::{CutoverFacts, project_cutover_facts};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Read-only PMS property-cutover repository bound to the caller's
/// connection (the import command's serializable unit when wired there).
pub struct PgPmsPropertyCutover<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPmsPropertyCutover<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
}

impl PmsPropertyCutoverRepository for PgPmsPropertyCutover<'_> {
    type Error = Error;

    fn cutover_facts<'a>(
        &'a mut self,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsPropertyCutoverFuture<'a, Option<CutoverFacts>, Self::Error> {
        Box::pin(async move {
            let row =
                match crate::adapters::room_board::property(self.connection, property_id).await {
                    Ok(row) => row,
                    // The reused owner read conceals a missing property as
                    // PMS_NOT_FOUND; the port's absence is Ok(None).
                    Err(PgTransactionError::Business(error)) if error.code == "PMS_NOT_FOUND" => {
                        return Ok(None);
                    }
                    Err(error) => return Err(error),
                };
            project_cutover_facts(&row, company_id).map_err(Error::from)
        })
    }
}
