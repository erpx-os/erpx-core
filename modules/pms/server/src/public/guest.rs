//! Native PMS guest directory ports and the PostgreSQL owner adapter.
//! Composition supplies the current Account/assignment authority and
//! the serializable unit; this module mints no authority.
pub use crate::adapters::guest_http::{PmsGuestHttpResponse, decode_guest_command};
pub use crate::adapters::guest_postgres::{PgPmsGuestRepository, lock_guest_sources};
pub use crate::application::guest::{PmsGuestRepository, guest_request_hash, pms_guest};
pub use crate::application::room_board::PmsBoardFuture;
pub use crate::domain::guest::{
    MAX_EMAIL, MAX_ID, MAX_LANGUAGE, MAX_REQUEST_TEXT, MAX_ROOM_PREFERENCE, MAX_SERVICE_REQUESTS,
    MAX_TEXT, PmsGuestActor, PmsGuestCommand, PmsGuestFacts, PmsGuestInput, PmsGuestOperation,
    PmsGuestPlan, PmsGuestResult, PmsGuestSaveInput, PmsServiceRequestInput,
    PmsServiceRequestState, invalid as guest_invalid, plan_guest, read_limit as guest_read_limit,
    record_invalid as guest_record_invalid,
};
