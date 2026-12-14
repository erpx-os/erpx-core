//! POS posting-setup read assembler surface (TS `posPostingSetup`).
pub use crate::adapters::posting_setup::pos_posting_setup_read;
pub use crate::application::pos_posting_setup::{
    DenyPosPostingFinanceAuthority, DenyPosPostingLeases, DenyPosPostingPurchases,
    DenyPosPostingSources, POS_CAPABILITIES, PosDocumentState, PosEconomicsState,
    PosFinanceAccount, PosFinanceChart, PosFinanceState, PosPostingActor,
    PosPostingFinanceAuthorityPort, PosPostingFuture, PosPostingLeasesPort,
    PosPostingPurchasesPort, PosPostingSources, PosPostingSourcesPort, PurchasedAccess,
    assemble as assemble_pos_posting_setup, configuration_from_value, configuration_json,
    context_key,
};
