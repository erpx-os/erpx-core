//! Public surface for the Finance POS-startup prerequisites owner read.
//! Composition supplies session, Company scope, queued authority,
//! purchased reads for the POS capabilities, locks, the cross-owner
//! posting state and the `contextKey` image, reads the Finance
//! references through the Pg reader, builds the view below and maps
//! every field onto the POS domain `PrerequisitesView`
//! (`modules/pos/server/src/domain/startup.rs`); consumers never import
//! adapter internals.
pub use crate::adapters::pos_startup_prerequisites::{
    ConfigurationFacts, PosStartupContextKeyActor, PosStartupStateFacts, authority_image,
    build_view, pos_startup_context_key, posting_history, posting_state_facts,
    unsupported_existing_mapping,
};
pub use crate::adapters::pos_startup_prerequisites_pg::{
    ACCOUNTS_SQL, AccountRow, CHARTS_SQL, ChartRow, MONEY_SQL, MoneyRow, PERIODS_SQL, PeriodRow,
    PgPosStartupPrerequisitesReader, PgPosStartupReferences, PosStartupFinanceRefs, RATES_SQL,
    RECEIPT_SQL, RateRow, receipt_record_id,
};
pub use crate::application::pos_startup_prerequisites::{
    CommerceDocumentFacts, CommerceMappingFacts, FinanceRetainedFacts, InventoryStockFacts,
    PosSourceFacts, PosStartupActor, PosStartupAuthorityPort, PosStartupFuture,
    PosStartupLeasePort, PosStartupPorts, PosStartupPurchasePort, PosStartupReferencesFacts,
    PosStartupReferencesPort, PosStartupStatePort, PurchasedAccessFacts,
    pos_posting_context_changed, pos_startup_prerequisites,
};
pub use crate::domain::pos_startup_prerequisites::{
    AccountRef, ChartRef, POS_STARTUP_CAPABILITIES, POS_STARTUP_PREREQ_UNAVAILABLE_CODE, PeriodRef,
    PosStartupAccountView, PosStartupChartView, PosStartupPeriodView, PosStartupPrerequisitesFacts,
    PosStartupPrerequisitesView, PosStartupRateView, PosStartupUnavailable, RateRef,
    data_unavailable, pos_startup_prerequisites_view, valid_context_key,
};
