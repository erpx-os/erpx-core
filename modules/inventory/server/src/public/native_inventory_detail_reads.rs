pub use crate::adapters::native_inventory_detail_reads::{
    AVAILABILITY_PATH, AvailabilityDetailHttpFuture, AvailabilityDetailHttpRequest,
    InventoryDetailReadHttpBackend, InventoryDetailReadTarget, MOVEMENT_PATH,
    MovementDetailHttpFuture, MovementDetailHttpRequest, availability_not_found, invalid_request,
    movement_not_found, read_availability_detail_pg, read_movement_detail_pg, router,
    scope_required, unavailable, valid_id, valid_slug,
};
