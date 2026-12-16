//! Native PMS stock-record and lost-property command ports and the
//! PostgreSQL owner adapter. Composition supplies the current
//! Account/Actor and the serializable unit; this module mints no
//! authority.
pub use crate::adapters::records_http::{PmsRecordsHttpResponse, decode_records_command};
pub use crate::adapters::records_postgres::{lock_records_sources, PgPmsRecordsRepository};
pub use crate::application::records::{pms_records, records_request_hash, PmsRecordsRepository};
pub use crate::domain::records::{
    invalid as records_invalid, movement_id, plan_records, PmsLostReleaseInput,
    PmsLostReleaseState, PmsLostSaveInput, PmsMovementInput, PmsRecordsActor, PmsRecordsCommand,
    PmsRecordsFacts, PmsRecordsInput, PmsRecordsOperation, PmsRecordsPlan, PmsRecordsResult,
    PmsStockEffect, MAX_ID as PMS_RECORDS_MAX_ID, MAX_QUANTITY as PMS_RECORDS_MAX_QUANTITY,
};
