//! Public re-exports for the concrete PostgreSQL startup-workspace facts
//! backend (`PgStartupWorkspaceFactsRead` + statement literals). The
//! `&mut PgConnection` functions are the serializable-unit path the
//! composition ports should bind; the pool wrapper mirrors
//! `PgStartupFactsRead` for pool-only composition.

pub use crate::adapters::startup_workspace_facts::{
    EFFECTIVE_SALES_DEFAULTS_SQL, EFFECTIVE_SETTINGS_IMAGE_SQL, MAPPING_SQL,
    MONEY_SETTINGS_IMAGE_SQL, ORG_NODES_SQL, PRODUCTS_SQL, PgStartupWorkspaceFactsRead,
    STARTUP_ACCOUNTS_SQL, STARTUP_CHART_SQL, WAREHOUSES_SQL, bootstrap_refs, finance_master_source,
    master_choices, organization_nodes, startup_facts,
};
