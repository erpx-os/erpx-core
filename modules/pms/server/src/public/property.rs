//! Native PMS property configuration ports and the PostgreSQL owner
//! adapter. Composition supplies the current Account/assignment
//! authority, the cross-owner port implementations and the serializable
//! unit; this module mints no authority.
pub use crate::adapters::property_http::{PmsPropertyHttpResponse, decode_property_command};
pub use crate::adapters::property_postgres::{
    PgPmsPropertyPorts, PgPmsPropertyRepository, lock_property_sources,
};
pub use crate::application::property::{
    PmsBookingPublishFacts, PmsPropertyPorts, PmsPropertyReferenceFacts, PmsPropertyRepository,
    pms_property, property_request_hash,
};
pub use crate::application::room_board::PmsBoardFuture;
pub use crate::domain::property::{
    ACCOUNT_KEYS, MAX_BOOTSTRAP_ACCOUNTS, MAX_CREATE_NAME, MAX_EMAIL, MAX_ID, MAX_TEXT,
    PmsAccountIds, PmsAccountingBootstrapInput, PmsAccountingSaveInput, PmsBookingFeesPrepareInput,
    PmsBookingImageInput, PmsBookingRetryInput, PmsBookingSettingsInput,
    PmsOnlineAccountingPrepareInput, PmsPropertyActor, PmsPropertyCommand, PmsPropertyCreatePlan,
    PmsPropertyFacts, PmsPropertyInput, PmsPropertyOperation, PmsPropertyPlan,
    PmsPropertyReadiness, PmsPropertyResult, PmsPropertySaveInput, PmsPropertySetupValidation,
    PmsRoomContentInput, created_property_id, default_config_json, invalid as property_invalid,
    plan_property, plan_property_create, record_invalid as property_record_invalid,
    setup_validation,
};
