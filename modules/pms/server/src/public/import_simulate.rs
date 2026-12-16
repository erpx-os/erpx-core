//! Stable owner ports for the PMS cutover-import simulation planners.
//!
//! The future semantic preview/approve/apply wiring calls
//! [`simulate_import`] over its in-memory snapshot (after the retained
//! cutover gate) to derive the preview report, then composes
//! [`opening_pocket_facts`] / [`opening_entry_record`] and the link
//! facts for apply. The per-row planners ([`plan_room_type_save`],
//! [`plan_room_save`], [`plan_rate_save`], [`plan_guest_save`],
//! [`plan_reservation_create`], [`plan_stay_assign`] and their
//! import-row wrappers) and [`simulate_row`] stay public. This module
//! mints no authority, issues no SQL and carries no posting/document
//! effects.
pub use crate::domain::import_simulate::{
    BookingPolicyFacts, BorrowedDefinition, ChildBandInput, CollectionPolicyInput, GuestSaveInput,
    ImportDefinition, ImportGuestRow, ImportLink, ImportRateRow, ImportReservationContext,
    ImportReservationRow, ImportRoomRow, ImportRoomTypeRow, JiffLocalDeadline, LocalDeadlinePort,
    OpeningEntryInput, OpeningPocketFact, OwnedDefinition, OwnedGuestRow, OwnedRateRow,
    OwnedReservationRow, OwnedRoomRow, OwnedRoomTypeRow, PricingConfig, RateSaveInput,
    ReservationContext, ReservationCreateInput, ReservationGuestInput, ReservationLineInput,
    ReservationOpeningInput, RoomSaveInput, RoomTypeSaveInput, SimulateError, SimulateInput,
    SimulateOutput, StayAssignInput, StayAssignOperation, duplicate_key_error,
    existing_record_missing_error, find_record, import_command_id, import_id, opening_document_id,
    opening_entry_id, opening_entry_record, opening_payment_id, opening_pocket_facts,
    parse_import_definition, plan_guest_save, plan_import_guest_row, plan_import_rate_row,
    plan_import_reservation_row, plan_import_room_row, plan_import_room_type_row, plan_rate_save,
    plan_reservation_create, plan_room_save, plan_room_type_save, plan_stay_assign,
    posting_prohibited_error, rate_invalid_dates_error, record_not_found_error,
    require_existing_id, resolve_source_key, simulate_import, simulate_row,
    unknown_reference_error, validate_reservation_opening,
};
