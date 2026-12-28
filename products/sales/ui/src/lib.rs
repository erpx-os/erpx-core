pub mod port;
pub mod screens;

pub use port::{
    Action, CnAdapter, CnReceipt, CnReconcileReceipt, CnSettingsReceipt, CuCustomer,
    CuAxReceipt, CuDupDetail, CuDupEvent, CuDupRow, CuIxDecideReceipt,
    CustomerTimeline, CuInput,
    CuReceipt, CuReviews, CuView, Detail, DlAllocationIn, DlLineIn, Doc, DocInput, DocLineIn, DocPage,
    DocReceipt, EdParty, EdPriceItem, EdPriceList, EdProduct, EdView, EdWarehouse, FuAct, FuChange,
    FuCreate, FuDetail, FuEvent, FuItem, FuReceipt, FuRecipient, FuSource, FuView, FulfillReceipt,
    Fut, GdConfig, GdDefaultRef, GdIn, GdView, HttpSalesPort, InvoiceReceipt, IsAct, IsBranch,
    IsDecision, IsLot, IsProduct, IsReceipt, IsRecord, IsSeedIn, IsSeedReceipt, IsSelection,
    IsTransitionIn, IsView, IsWarehouse, Line, NT_CHANNELS, NotesView, NtAct, NtChange, NtCreate,
    NtCustomer, NtHistory, NtNote, NtOrder, NtReceipt, PL_LOSS_REASONS, PS_CATEGORIES,
    PS_CONTROL_KINDS, PlFilters, PlForecast, PlLeadAct, PlLeadChange, PlLeadIn, PlLeadReceipt,
    PlOppAct, PlOppIn, PlOppReceipt, PlPurchase, PlQualifyIn, PlRow, PlView, PriceAct, PriceInput,
    PriceItem, PriceItemIn, PriceList, PriceReceipt, PriceWorkspace, PsAccount, PsAccountIn,
    PsChart, PsChartIn, PsDecide, PsDecideIn, PsDefault, PsDefaultsIn, PsPeriod, PsPeriodIn,
    PsRate, PsRateIn, PsReceipt, PsView, Receipt, RepAccess, RepBreak, RepDef, RepFilters,
    RepMetric, RepOption, RepOutcome, RepValue, RepView, ReserveAction, ReserveReceipt, RtAct,
    RtAllocationIn, RtCompleteReceipt, RtDecideReceipt, RtLine, RtLineIn, RtReceipt, RtRequestIn,
    SalesError, SalesPort, StInvoice, StReceipt, StSettleIn, SvcInput, SvcProduct, SvcReceipt,
    SvcView, TdFilters, TdItem, TdView, TlCustomer, TlItem,
};
pub use screens::{
    CU_AX_RECORD_DENIED, CU_AX_RECORD_SECTIONS, CU_DUP_RECORD_DENIED, CU_DUP_RECORD_SECTIONS,
    CU_RECORD_SECTIONS, ChooseWorkRole, CuAxRecord, CuDupRecord, MC_RECORD_DENIED,
    MC_RECORD_SECTIONS, MKC_RECORD_DENIED, MKC_RECORD_SECTIONS, McRecord, OD_RECORD_DENIED,
    OD_RECORD_SECTIONS, QT_RECORD_SECTIONS,
    CuRecord, DlForm, DocumentNotes, EcommerceCartRecord,
    EcommerceListingRecord, FollowupList,
    FollowupRecord, InitialStockRecord, InitialStockSettings,
    InvoiceSettlement, NotificationRecord, NotificationSettings, OrderList, OrderRecord,
    SalesOrderDeepLink, SalesOrderRecord,
    PostingSettings, PricingList, PricingRecord, QuoteList, QuoteRecord,
    SalesCampaignSourcesRecord, SalesCustomerAccessRecord, SalesCustomerDuplicateRecord,
    SalesCustomerRecord, SalesCustomers, SalesHome, SalesMarketing,
    SalesMarketingCandidateRecord,
    SalesPipeline, SalesQuoteRecord, SalesReports, SalesReturns, SalesToday, ServiceCatalogue,
    TdSourceOption,
    WorkRoleChoices, WorkRoleOption,
    cu_ax_history_row, cu_ax_outcome_text, cu_ax_read_row, cu_ax_record, cu_ax_record_ok,
    cu_ax_revoke_actions, cu_ax_revoke_input, cu_ax_revoke_key, cu_ax_revoke_note,
    cu_ax_status_text, cu_consent_text, cu_dup_compare_rows, cu_dup_history_row, cu_dup_outcome_text,
    cu_dup_record, cu_dup_record_ok, cu_dup_review_note, cu_dup_status_text, cu_form_input, cu_key,
    cu_record,
    cu_ix_decide_actions, cu_ix_decide_input, cu_ix_decide_key, cu_record_ok, cu_row,
    cu_status_text, mc_campaign, mc_campaign_href, mc_landing_campaigns,
    mc_record, mc_record_ok, mc_source,
    mc_source_text, mkc_record_ok, od_record_ok, qt_record_ok, sales_order_deep_link,
    dl_form_input, dl_show,
    ed_apply_party, ed_apply_price_list, ed_apply_product, ed_next_product, ed_party_options,
    ed_price_for, ed_price_list_options, ed_product_options, ed_warehouse_options,
    is_product_options, is_warehouse_options, pl_act_text, pl_can_move_opp, pl_can_reassign,
    pl_can_reopen_lead, pl_can_reopen_opp, pl_create_done, pl_create_key, pl_lead_act_key,
    pl_lead_change_input, pl_lead_done, pl_lead_form_input, pl_loss_text, pl_open_lead,
    pl_opp_act_key, pl_opp_done, pl_opp_input, pl_qualify_done, pl_qualify_input, pl_qualify_key,
    rt_complete_input, rt_condition_text, rt_decide_input, rt_line_goods, rt_line_pick,
    rt_line_row, rt_order_input, rt_remaining_milli, rt_request_input, st_can_settle,
    st_invoice_row, st_key, st_settle_input, st_status_text,
};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use dioxus::prelude::Element;

    use crate::SalesPort;

    #[test]
    fn root_reexports_named_record_components() {
        let _: fn(Arc<dyn SalesPort>, String, String, String) -> Element = super::SalesQuoteRecord;
        let _: fn(Arc<dyn SalesPort>, String, String, String, String) -> Element =
            super::SalesCampaignSourcesRecord;
        let _: fn(Arc<dyn SalesPort>, String, String, String) -> Element =
            super::SalesMarketingCandidateRecord;
        let _: fn(Arc<dyn SalesPort>, String, String, String) -> Element =
            super::SalesOrderRecord;
        let _: fn(Arc<dyn SalesPort>, String, String) -> Element = super::SalesOrderDeepLink;
        let _: fn(Arc<dyn SalesPort>, String) -> Element = super::ServiceCatalogue;
        let _: fn(&str, &str) -> bool = super::qt_record_ok;
        let _: fn(&str, &str, &str) -> bool = super::mc_record_ok;
        let _: fn(&str, &str) -> bool = super::mkc_record_ok;
        assert_eq!(super::QT_RECORD_SECTIONS, ["overview"]);
        assert_eq!(super::MC_RECORD_SECTIONS, ["overview"]);
        assert_eq!(super::MKC_RECORD_SECTIONS, ["overview"]);
        assert!(super::qt_record_ok("q1", "overview"));
        assert!(!super::qt_record_ok("q1", "lines"));
        assert!(super::mc_record_ok("c1", "web", "overview"));
        assert!(!super::mc_record_ok("c1", "web", "lines"));
        assert!(super::mkc_record_ok("m1", "overview"));
        assert!(!super::mkc_record_ok("m 1", "overview"));
        assert_eq!(super::OD_RECORD_SECTIONS, ["overview"]);
        assert!(super::od_record_ok("o1", "overview"));
        assert_eq!(
            super::sales_order_deep_link(
                Some("/holdings/acme/customers-sales/sales/documents/sales/o1/overview"),
                "acme",
            ),
            Some("o1".to_owned()),
        );
    }
}
