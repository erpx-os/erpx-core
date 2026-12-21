//! Public re-exports for the POS startup port fact mirrors
//! (`PgStartupWorkspacePorts` + the lease/queued/module/purchase and
//! Finance/Commerce state Pg reads). Composition binds the finance
//! and commerce startup traits onto these `&mut PgConnection`
//! functions; see the lane report for the exact binding lines.

pub use crate::adapters::startup_port_facts::{
    COMMERCE_POSTING_SHARE_SQL, COMMERCE_SETUP_SHARE_SQL, CommerceFinanceMirror,
    CommerceSourcesMirror, DOCUMENT_STATE_SQL, DocState, FIN_ACCOUNTS_SQL,
    FIN_APPROVED_DEFAULTS_SQL, FIN_CHARTS_SQL, FIN_SETTINGS_IMAGE_SQL, FINANCE_POSTING_READ_SQL,
    FinAccount, FinChart, FinEditionFact, FinMappingFacts, FinanceFactsFuture, FinanceFactsMode,
    FinanceRetainedMirror, FinanceStartupFacts, FinanceStartupFactsPort, GrantFacts, HistoryFacts,
    IAM_AUTHORITY_COMPANY_SQL, IAM_AUTHORITY_PLATFORM_SQL, INVENTORY_POSTING_SHARE_SQL,
    INVENTORY_STATE_SQL, PURCHASE_FACTS_SQL, PgStartupWorkspacePorts, PurchasedAccessFull,
    QUEUED_ASSIGNMENT_VERSION_SQL, QUEUED_IDENTITY_SHARE_SQL, QUEUED_ORG_SHARE_SQL,
    QUEUED_PEOPLE_SHARE_SQL, QUEUED_PERMISSION_SQL, ROLLOUT_ACTIVE_HEAD_SQL, ROLLOUT_ACTIVE_SQL,
    ROLLOUT_ACTIVE_UNBUILT_SQL, SALES_HISTORY_SQL, SCHEDULED_RELEASE_SQL, SCHEDULED_ROLLOUT_SQL,
    SourceState, WORKFLOW_ACTIVE_CONTEXT_SQL, WORKFLOW_ACTIVE_GRANT_SQL, WRITER_FENCE_SQL,
    acquire_read_leases, acquire_workspace_leases, assert_production_modules,
    check_purchased_capability, check_workspace_purchases, commerce_finance_state,
    commerce_finance_state_from_port, commerce_finance_state_with_facts, commerce_sources,
    commerce_sources_from_port, commerce_sources_with_facts, document_state,
    finance_commerce_mapping, finance_facts_mode, finance_retained, finance_retained_from_port,
    finance_retained_with_facts, inventory_stock_state, pos_source_state, read_purchased_accesses,
    read_workspace_purchases, require_queued_authority, require_queued_permission,
};
