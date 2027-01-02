//! Scheduled Field reservation sources; no notification writes or personal grant.
pub use crate::reservations::adapters::reservation_alerts::{
    CurrentFieldReservationAlerts, FieldReservationAlert, FieldReservationAlertPhase,
    lock_field_reservation_alerts, read_field_reservation_alerts,
};

pub const CONTRACT_VERSION: &str = "field-service.reservation-alerts.v1";
