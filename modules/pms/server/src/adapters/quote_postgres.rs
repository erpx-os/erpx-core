//! PostgreSQL bind for the staff-scope booking availability/quote
//! search (`application::quote::staff_booking_search`).
//!
//! Mirrors the guest `queue_booking_mail_on_postgres` bind shape: the
//! caller owns the Holding transaction (including its authorizer-bound
//! `pms.reservations` permission and `history` purchase guard), this
//! adapter only constructs the existing `PgPmsBookingMailRepository`
//! over the caller's connection — its locked snapshot read already
//! satisfies the staff search repository through the blanket impl in
//! `application::quote` — and runs the trial-only producer. Nothing is
//! written, so the caller's unit commits or rolls back unchanged.
use crate::adapters::booking_postgres::PgPmsBookingMailRepository;
use crate::application::quote::{StaffBookingScope, staff_booking_search};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;

pub type StaffQuotePostgresError = PgTransactionError<BusinessError>;

/// One staff booking search (`availability` or `quote`) over the
/// caller's PostgreSQL connection.
pub async fn staff_booking_search_on_postgres(
    connection: &mut PgConnection,
    scope: &StaffBookingScope,
    property_id: &str,
    action: &str,
    input: &Value,
    now: i64,
) -> Result<Value, StaffQuotePostgresError> {
    let mut repository = PgPmsBookingMailRepository::new(connection);
    staff_booking_search(&mut repository, scope, property_id, action, input, now).await
}
