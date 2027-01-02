//! Public service-owner probe for stock counts, consumed by the
//! flow HTTP special binding in composition.
pub use crate::records::adapters::service_count_probe::service_count_writer_owner_pg;
pub use erpx_inventory_server::public::native_service_count_dispatch::WriterOwner;
