pub mod port;
pub mod screens;
pub mod shared;
pub mod home;
pub mod jobs;
pub mod agreements;
pub mod parts;
pub mod initial;
pub mod issue;
pub mod visits;
pub mod exceptions;
pub mod inbox;
pub mod executive;

use dioxus::prelude::*;

pub use port::{
    Agreement, AgreementAsset, AgreementNode, AgreementReceipt, AgreementReviewAction,
    AgreementWorkspace, ApprovedDefaults, Billing, BillingReleaseReceipt, Card, CardAct,
    CollabPage, CollabReceipt,
    Consumption, HistoryEntry, PartRow, billing_of, consumption_of, history_entry_of, part_row_of,
    CustomerConfirmation, CustomerCurrency, CustomerPreparation, CustomerReference, DispatchAction,
    DispatchRoster, Exception, ExceptionAction, ExceptionDetail, ExceptionPage,
    ExecutiveBreakdown, ExecutiveEvidenceItem, ExecutiveEvidenceOpen, ExecutiveEvidenceQuery,
    ExecutiveEvidenceRecord, ExecutiveEvidenceRow, ExecutiveEvidenceSearch, ExecutiveMetric,
    ExecutiveQuery, ExecutiveReport, ExecutiveRow, ExecutiveSource, HttpServicePort,
    InitialCountAction, InitialCountAllocation, InitialCountAssignReceipt, InitialCountBranch,
    InitialCountDecision, InitialCountFlow, InitialCountFlowHistory, InitialCountFlowPerson,
    InitialCountFlowStep, InitialCountLot, InitialCountProduct, InitialCountReadiness,
    InitialCountReceipt, InitialCountRecord, InitialCountSelection, InitialCountWarehouse,
    InboxAct, InboxItem, InboxPage, InboxReceipt, InitialCountWorkspace, IssueAllocation,
    IssueReceipt, Job, JobDetail, JobPage,
    OpenContext, OrderCreateReceipt, OrderCreateSource, PartsAccount, PartsChart,
    PartsMapping, PartsPrerequisites, PartsReceipt, PartsSetup, Person, Policy, PrereqAccountReceipt,
    PrereqChartReceipt, PrereqPeriod, PrereqPeriodReceipt, PrereqRate, PrereqRateReceipt, Relation,
    RequestReceipt, Reservation,
    BinaryResponse, BytesTransport, SalesIdentity, ServiceError, ServicePort, StockMasterReceipt, Support,
    SupportDetail, TicketReference, UploadFile, VISIT_UPLOAD_MAX_BYTES, VisitFilesPage,
    VisitLink, VisitPurpose, VisitReservation, VisitSet, VisitUpload, visit_file_ok,
    visit_media_type,
};
pub use screens::{
    AgreementDraft, AgreementReviewDraft, AgreementScreen, BillingReleaseDraft, CancelDraft,
    CardDraft,
    ExecutiveEvidenceOpenDraft, ExecutiveEvidenceScreen, ExecutiveEvidenceSearchDraft,
    ExecutiveScreen, executive_breakdown_of, executive_day_millis,
    executive_evidence_item_row, executive_evidence_open_draft, executive_evidence_open_ok,
    executive_evidence_open_want,
    executive_evidence_query_of, executive_evidence_search_draft,
    executive_evidence_record_row, executive_evidence_row, executive_metric_of,
    executive_next_cursor, executive_query_of,
    executive_row, executive_source_row,
    CollaborationList, CompleteDraft, CustomerDraft, CustomerPreparationScreen, ExistingDraft,
    ExceptionDraft, ExceptionList, ExceptionRecord, InboxDraft, InboxList, InitialAssignDraft,
    IssueChoice, IssueDraft, IssueLot, IssuePanel,
    InitialCountRecordScreen,
    InitialCountScreen, InitialDecisionDraft, InitialPrepareDraft, InitialUpdateDraft, JobList,
    JobRecord, JobRecordSection, LinkDraft,
    NewCardDraft, OpenDraft, OrderCreateScreen, OrderDraft, OrderHandlers, PartsPrerequisitesScreen,
    PartsSetupScreen, PrereqAccountDraft, PrereqChartDraft, PrereqPeriodDraft, PrereqRateDraft,
    RequestDraft, RequestScreen, ReserveDraft,
    ResumeDraft, ServiceHome, ServiceSettingsScreen, SetupDraft, SpareChoice, StockMasterFields,
    StockProductDraft,
    StockWarehouseDraft, SupportRecord, UnlinkDraft, VisitDraft,
    VisitExceptionDraft, account_choices,
    agreement_actions, agreement_assets, agreement_branches, agreement_create_open,
    agreement_currency_of, agreement_departments, agreement_draft_ok, agreement_minor_of,
    agreement_review_draft_ok, agreement_review_open, agreement_row, cancel_draft_ok, cancel_open,
    cancel_replay_held, complete_replay_held, customer_create_open,
    customer_draft_ok, customer_terms_of, customer_unavailable_text, existing_draft_ok,
    initial_action_ok, initial_actions, initial_allocation_ok, initial_assign_ok,
    initial_assign_open, initial_attachment_ids, initial_lot_total, initial_prepare_ok,
    inbox_actions, inbox_draft_ok, inbox_receipt_matches, inbox_row, inbox_rows,
    issue_allocations, issue_choices, issue_draft_ok, issue_lot_quantities_of, issue_lots,
    billing_line_of, billing_release_replay_held, consumption_line_of, history_line_of, part_line_of,
    issue_open, issue_replay_held, job_record_section_or_default, job_record_section_supported,
    initial_prepare_open, initial_selection_reviewed, initial_unavailable_text, initial_update_ok,
    initial_update_open, initial_update_replay_held, minor_label,
    parts_account_label, parts_configure_open, parts_confirm_open, parts_draft_ok,
    order_agreements_for, order_asset_of, order_assets_for, order_create_open, order_draft_ok,
    parts_unavailable_text, prereq_account_ok, prereq_account_open, prereq_account_replay_held,
    prereq_account_row, prereq_chart_ok, prereq_chart_open, prereq_chart_replay_held,
    prereq_chart_row, prereq_period_ok, prereq_period_open, prereq_period_replay_held,
    prereq_period_row, prereq_rate_ok, prereq_rate_open, prereq_rate_replay_held, prereq_rate_row,
    request_draft_ok, request_open, request_scheduled_of, reserve_replay_held, resume_replay_held,
    stock_product_draft_ok, stock_product_open, stock_tax_of, stock_warehouse_draft_ok,
    stock_warehouse_open, warranty_bps_of, VisitAddDraft, VisitBindDraft, VisitFilesPanel,
    VisitWithdrawDraft, visit_add_open, visit_add_replay_held, visit_exception_replay_held, visit_replay_held, visit_bind_open,
    visit_bind_replay_held, visit_caption_ok, visit_current_set, visit_history_sets,
    visit_link_row, visit_link_state_text, visit_purpose_of, visit_size_text, visit_withdraw_ok,
    visit_withdraw_replay_held,
};

const SKIP_CSS: &str = ".svc-skip{position:fixed;left:16px;top:-80px;z-index:200;background:var(--ui-card,#fff);color:var(--ui-ink-strong,#182534);padding:12px;border:2px solid var(--ui-brand,#2f69f5);border-radius:8px}.svc-skip:focus{top:12px}";

#[component]
pub fn ServiceRoot(children: Element) -> Element {
    rsx! {
        style { "{SKIP_CSS}" }
        a { class: "svc-skip", href: "#workspace-content", "Skip to main content" }
        main { id: "workspace-content", tabindex: "-1",
            {children}
        }
    }
}

#[cfg(test)]
mod tests {
    const SOURCE: &str = include_str!("lib.rs");

    #[test]
    fn service_root_skip_link_targets_main_landmark() {
        assert!(SOURCE.contains("pub fn ServiceRoot(children: Element)"));
        assert!(SOURCE.contains("class: \"svc-skip\""));
        assert!(SOURCE.contains(".svc-skip:focus{top:12px}"));
        assert!(SOURCE.contains("href: \"#workspace-content\""));
        assert!(SOURCE.contains("main { id: \"workspace-content\", tabindex: \"-1\""));
        assert!(SOURCE.contains("\"Skip to main content\""));
    }
}
