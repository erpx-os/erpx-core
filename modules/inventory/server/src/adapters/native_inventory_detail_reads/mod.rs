pub mod application;
pub mod domain;
pub mod http;

pub use application::{read_availability_detail_pg, read_movement_detail_pg};
pub use domain::{
    AVAILABILITY_PATH, MOVEMENT_PATH, availability_not_found, invalid_request, movement_not_found,
    scope_required, unavailable, valid_id, valid_slug,
};
pub use http::{
    AvailabilityDetailHttpFuture, AvailabilityDetailHttpRequest, InventoryDetailReadHttpBackend,
    InventoryDetailReadTarget, MovementDetailHttpFuture, MovementDetailHttpRequest, router,
};
