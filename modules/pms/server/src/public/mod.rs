pub use crate::adapters::attachment_record::{PmsAttachmentRecord, PmsAttachmentRecordKind};
pub mod feature_availability;
pub mod initial_count_modules;
pub mod scheduled_inventory_rollouts;
pub mod scheduled_legal;

pub mod booking;
pub mod booking_changes;
pub mod cashier;
pub mod feature_catalogue;
pub mod front_desk;
pub mod front_pms;
pub mod front_home;
pub mod guest;
pub mod guest_account;
pub mod home_metrics;
pub mod hospitality_setup;
pub mod import_batches;
pub mod import_opening;
pub mod import_simulate;
pub mod inventory;
pub mod money_capture;
pub mod native_documents;
pub mod native_lane_19;
pub mod native_lane_20;
pub mod native_read_sql;
pub mod night_audit;
pub mod package_obligation_fragments;
pub mod payment_status;
pub mod pms_command;
pub mod pms_http;
pub mod pms_plan_execute;
pub mod pms_import;
pub mod pms_owner_write;
pub mod pms_social_event;
pub mod pms_work;
pub mod pms_workspace;
pub mod property;
pub mod property_cutover;
pub mod public_booking_http;
pub mod read_tail_fragments;
pub mod record_source;
pub mod records;
pub mod refund;
pub mod report;
pub mod reservation;
pub mod room_board;
pub mod room_command;
pub mod stay_lifecycle;
pub mod stay_room;
pub mod stripe_payment;
pub mod stripe_refund;
pub mod native_r3_hospitality_setup {
    pub use crate::adapters::native_r3_hospitality_setup::*;
}
pub mod native_r3_hospitality_setup_properties {
    pub use crate::adapters::native_r3_hospitality_setup_properties::*;
}
