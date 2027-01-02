//! Native PMS stock-record and lost-property command ports and the
//! PostgreSQL owner adapter. Composition supplies the current
//! Account/Actor and the serializable unit; this module mints no
//! authority.
pub use crate::adapters::records_http::{PmsRecordsHttpResponse, decode_records_command};
pub use crate::adapters::records_postgres::{PgPmsRecordsRepository, lock_records_sources};
pub use crate::application::records::{PmsRecordsRepository, pms_records, records_request_hash};
pub use crate::domain::records::{
    MAX_ID as PMS_RECORDS_MAX_ID, MAX_QUANTITY as PMS_RECORDS_MAX_QUANTITY, PmsLinenPool,
    PmsLostReleaseInput, PmsLostReleaseState, PmsLostSaveInput, PmsMovementInput, PmsRecordsActor,
    PmsRecordsCommand, PmsRecordsFacts, PmsRecordsInput, PmsRecordsOperation, PmsRecordsPlan,
    PmsRecordsResult, PmsStockEffect, invalid as records_invalid, movement_id, plan_records,
};
