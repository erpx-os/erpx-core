//! Native PMS inventory configuration ports and the PostgreSQL owner
//! adapter. Composition supplies the current Account/assignment
//! authority and the serializable unit; this module mints no authority.
pub use crate::adapters::inventory_http::{PmsInventoryHttpResponse, decode_inventory_command};
pub use crate::adapters::inventory_postgres::{PgPmsInventoryRepository, lock_inventory_sources};
pub use crate::application::inventory::{
    PmsInventoryRepository, inventory_request_hash, pms_inventory,
};
pub use crate::application::room_board::PmsBoardFuture;
pub use crate::domain::inventory::{
    MAX_CALENDAR_DAYS, MAX_CALENDAR_ENTRIES, MAX_CHILD_BANDS, MAX_ID, MAX_MONEY, MAX_TEXT,
    PmsChildBand, PmsCollectionMethod, PmsCollectionPolicy, PmsInventoryActor, PmsInventoryCommand,
    PmsInventoryFacts, PmsInventoryInput, PmsInventoryOperation, PmsInventoryPlan,
    PmsInventoryResult, PmsItemKind, PmsItemSaveInput, PmsRateCalendarInput, PmsRateMarket,
    PmsRateSaveInput, invalid as inventory_invalid, plan_inventory,
    read_limit as inventory_read_limit, record_invalid as inventory_record_invalid,
};
