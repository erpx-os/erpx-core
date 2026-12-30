pub use crate::adapters::cli::{
    is_tailscale_ipv4, tailscale_local_ipv4s, tailscale_observed_node_key, tailscale_peer_allowed,
    validate_foundation_address, validate_lan_address, validate_tailscale_lan_address,
    validate_tailscale_lan_listen, validate_tailscale_node_key,
};
pub mod control_plane_read_port;
pub mod malware_scan;
pub mod native_command;
pub mod native_command_http;
pub use crate::adapters::http::{
    BillingEvidence, ClientSchema, EnvHealthSource, HEALTH_FRESH_MILLIS, HealthSource, JobsHeartbeat,
    PoolSchemaTrack, PreviewRaw, ScannerRaw, foundation_router, foundation_router_with_health,
    foundation_router_with_inventory, foundation_router_without_ready,
    foundation_router_without_ready_with_health, pool_billing_evidence, pool_client_schema,
    pool_jobs_heartbeat, pool_pending_holdings,
};
pub use crate::adapters::migration_inventory::{
    EmbeddedMigrationInventory, inspect_registered_migration as inspect_migration,
};
pub use crate::application::inspection::{
    MigrationInventory, MigrationInventoryReader, MigrationPhase, MigrationSurface, OwnerMigration,
};
pub use crate::adapters::postgres::{
    MigrationFile, MigrationPreflight, MigrationTrack, PersistenceError, preflight_from_receipts,
    preflight_migrations, validate_n_minus_1_from_receipts, validate_n_minus_1_migrations,
    validate_restore_from_receipts, validate_restore_migrations,
};
pub use crate::domain::migration::MigrationReadiness;
#[cfg(feature = "owned-process")]
pub mod owned_process;
pub mod postgres;
pub mod read_tail;
pub mod receipt_lookup;

pub mod http_support;

pub mod module_contracts;

pub mod business_readiness;
pub mod executive_access;
pub mod executive_connections;
pub mod executive_events;
pub mod executive_evidence;
pub mod executive_ezze;
pub mod executive_generation;
pub mod executive_mcp;
pub mod executive_reads;

pub mod gateway_native_templates;
pub mod native_engineering_roster;
pub mod native_lane_33;
pub mod r3_templates;
pub mod native_r3_ready {
    pub use crate::adapters::native_r3_ready::*;
}
