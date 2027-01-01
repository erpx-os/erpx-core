pub mod legal_hold_notifications;
pub mod maintenance_notifications;

pub mod field_service_notifications;
pub mod service_count_flow_notification;

pub mod collaboration_work;

pub mod handbook;

pub mod handbook_http;

pub mod social;

pub mod social_upload_files;

pub mod messaging_attachment_source;
pub mod messaging_native;
pub mod work_task_social_classifier;

pub mod work_task_social_scope {
    pub use crate::adapters::work_task_social_scope::{
        WorkTaskSocialScope, WorkTaskSocialScopeViewer, work_task_social_scope,
    };
}

pub mod messaging_file_discard;

pub mod messaging_teams;

pub mod messaging_http;

pub mod messaging_people;

pub mod social_http;

pub mod front_social;

pub mod collaboration_work_http;

pub mod inbox_http;

pub mod calendar_http;

pub mod calendar_post_http;

pub mod inbox;

pub mod operations_notification;

pub mod field_outbox;

pub mod web_push;

pub mod generic_push_worker;

pub mod push_session;

pub mod push_session_http;

pub mod push_session_backend;

pub mod field_reservation_notifications;

pub mod field_inbox;

pub mod service_invoice_flow_notification;

pub mod field_journal_flow_notification;

pub mod crm_activity_notification;
pub mod quality_notification;
pub mod supplier_bill_match_notification;

pub mod staff_facts;
pub mod staff_http;
pub mod staff_notifications;

pub mod support_notification;

pub mod roster_position_notifications;

pub mod customer_portal_notification;
pub mod pms_social_event;
pub mod rfq_notifications;

/// Collaboration-owned task-origin binding for native Staff Work commands.
pub mod task_source_origin {
    pub use crate::adapters::task_source_origin::{
        TaskOriginBinding, bind_task_origin, into_business,
    };
}

/// Rust port of the read-tail `social_purchase_actor` SQL fragments
/// (lane 827); successors compose these instead of the TS builders.
pub mod read_tail_sql {
    pub use crate::adapters::read_tail_sql::{
        SOCIAL_TASK_ORIGIN_POST_EXISTS, project_purchase_source_absent,
        queued_social_reply_actor_exists, social_comment_head, social_follow_post_exists,
        social_pms_source_fact_exists, social_post_revisions_file_agg,
        social_post_source_pms_guard, social_purchase_actor_cte, social_purchase_actor_exists,
        social_purchase_actor_feature, social_task_origin_guard, workforce_actor_scope_exists,
    };
}

/// Native Collaboration published-post source policy port.
pub mod social_source_policy {
    pub use crate::adapters::social_source_policy::{
        PostRead, PublishedPost, SnapshotSource, SourceGuard, SourceItem, SourceRead,
        SourceSnapshot, into_business, read_published_post, source_guard, source_hash,
        source_snapshot,
    };
}

/// Native-owned notification statement port.
pub mod notification_statement {
    pub use crate::adapters::notification_statement::{
        NotificationStatement, NotificationStatementInput, WORKFLOW_ASSERTION_CLEAR_SQL,
        asset_activate_statement, asset_depreciation_insert_statement,
        asset_depreciation_update_statement, asset_disposal_decision_statement,
        asset_disposal_insert_statement, asset_disposal_retire_statement,
        asset_event_insert_statement, asset_insert_statement, asset_retire_statement,
        asset_update_statement, attachment_access_event_statement, attachment_event_statement,
        bank_csv_mapping_insert_statement, bank_import_file_insert_statement,
        bank_match_allocation_insert_statement, bank_match_group_decision_statement,
        bank_match_group_insert_statement, bank_match_target_delete_statement,
        bank_match_target_insert_statement, bank_txn_match_statement, bank_txn_unmatch_statement,
        beta_ai_draft_expire_statement, beta_ai_usage_expire_statement,
        beta_expire_upload_statement, billing_correction_insert_statement,
        billing_correction_post_statement, billing_correction_reject_statement,
        billing_invoice_created_by_statement, billing_invoice_paid_statement,
        billing_recognition_reverse_statement, billing_refund_obligation_statement,
        billing_run_approve_statement, books_account_mapping_statement,
        books_dimension_definition_statement, books_dimension_value_statement,
        books_opening_journal_lines_statement, books_opening_journal_statement,
        books_rule_decision_statement, books_rule_prepare_statement, calc_run_approve_statement,
        calc_run_insert_statement, collaboration_backfill_messaging_attachment_statement,
        collaboration_org_room_statement, collaboration_org_team_statement,
        company_acceptance_result_statement, company_acceptance_reviewer_statement,
        crm_lead_notification_statement, customer_portal_action_statement,
        customer_portal_notification_statement, customer_receipt_statement,
        doc_attachment_record_statement, doc_derivative_statement, doc_storage_ledger_statement,
        eligible_people_statement, expense_draft_write_statement,
        expense_revoke_attachment_statement, expense_withdraw_event_statement,
        expense_withdraw_link_statement, explicit_notification_statement,
        finance_accounting_profile_create_statement, finance_accounting_profile_decide_statement,
        finance_accrual_event_created_statement, finance_accrual_event_decision_statement,
        finance_accrual_event_run_statement, finance_accrual_journal_insert_statement,
        finance_accrual_journal_lines_insert_statement, finance_accrual_journal_post_statement,
        finance_accrual_run_insert_statement, finance_accrual_run_post_statement,
        finance_accrual_schedule_decision_statement, finance_accrual_schedule_insert_statement,
        finance_accrual_schedule_post_statement, finance_bank_ignore_statement,
        finance_book_adjustment_create_statement, finance_book_adjustment_decide_statement,
        finance_book_adjustment_reverse_statement, finance_calc_event_decide_statement,
        finance_calc_event_prepare_statement, finance_calc_run_decide_statement,
        finance_calc_run_prepare_statement, finance_close_check_statement,
        finance_collection_decide_statement, finance_collection_delivery_statement,
        finance_collection_prepare_statement, finance_collection_revise_statement,
        finance_collection_supersede_statement, finance_commerce_base_carry_statement,
        finance_company_tool_set_statement, finance_due_draft_block_statement,
        finance_due_draft_complete_statement, finance_due_draft_decide_statement,
        finance_due_draft_schedule_statement, finance_expansion_review_file_statement,
        finance_group_edition_decide_statement, finance_group_edition_prepare_statement,
        finance_group_edition_supersede_statement, finance_group_entity_statement,
        finance_hotel_account_statement, finance_intercompany_claim_statement,
        finance_intercompany_claims_clear_statement, finance_intercompany_event_statement,
        finance_intercompany_pair_create_statement, finance_intercompany_pair_decide_statement,
        finance_intercompany_status_statement, finance_intercompany_transaction_statement,
        finance_invoice_line_version_statement, finance_journal_create_statement,
        finance_journal_line_create_statement, finance_journal_reverse_statement,
        finance_payroll_batch_bank_match_statement,
        finance_payroll_batch_invoice_version_statement, finance_payroll_other_match_statement,
        finance_payroll_remittance_match_statement, finance_plan_edition_create_statement,
        finance_plan_edition_review_statement, finance_pms_party_statement,
        finance_pms_payment_statement, finance_pos_party_statement,
        finance_refund_notification_statement, finance_report_snapshot_statement,
        finance_reversal_journal_statement, finance_reversal_lines_statement,
        finance_sales_defaults_create_statement, finance_sales_defaults_decide_statement,
        finance_sales_defaults_supersede_statement, finance_starter_account_statement,
        finance_starter_chart_statement, finance_starter_dimension_statement,
        finance_starter_dimension_value_statement, finance_starter_period_statement,
        finance_statement_event_decision_statement, finance_statement_event_prepared_statement,
        finance_statement_package_decision_statement, finance_statement_package_insert_statement,
        finance_supplier_bill_draft_void_statement, finance_tax_identity_decide_statement,
        finance_tax_identity_supersede_statement, finance_tax_identity_upsert_statement,
        finance_year_closing_decision_statement, finance_year_closing_insert_statement,
        hospitality_tax_doc_decide_statement, hospitality_tax_doc_record_statement,
        inbox_delivery_insert_statement, inbox_delivery_state_statement,
        inbox_event_insert_statement, inbox_notice_insert_statement,
        inbox_notice_target_complete_statement, inbox_notice_target_insert_statement,
        inbox_staff_notification_read_statement, instrument_bank_match_statement,
        instrument_bank_match2_statement, instrument_bank_unmatch_statement,
        instrument_edition_activate_statement, instrument_edition_agree_statement,
        instrument_edition_decision_statement, instrument_edition_insert_statement,
        instrument_edition_supersede_statement, instrument_run_decision_statement,
        instrument_run_insert_statement, instrument_run_reverse_statement,
        inventory_transit_notification_statement, learning_assignment_notification_statement,
        legal_access_allowed_statement, legal_access_denied_statement,
        legal_access_event_statement, legal_advance_record_statement, legal_ai_document_statement,
        legal_ai_retire_statement, legal_applicability_approve_statement,
        legal_applicability_propose_statement, legal_approval_advance_statement,
        legal_approval_event_statement, legal_approval_lock_statement,
        legal_approval_notification_statement, legal_approval_record_statement,
        legal_approval_retain_route_statement, legal_authority_create_statement,
        legal_authority_decide_statement, legal_backfill_document_attachment_statement,
        legal_backfill_external_attachment_statement, legal_bind_event_statement,
        legal_bind_link_statement, legal_bind_set_statement,
        legal_canonical_document_insert_statement, legal_deadline_notice_statement,
        legal_derived_link_statement, legal_destruction_block_statement,
        legal_destruction_complete_statement, legal_destruction_count_attempt_statement,
        legal_destruction_require_review_statement, legal_destruction_retain_executing_statement,
        legal_destruction_start_statement, legal_disposal_retain_statement,
        legal_document_erase_statement, legal_document_inspection_statement,
        legal_draft_link_statement, legal_draft_set_statement, legal_envelope_expire_statement,
        legal_escalation_notice_statement, legal_executed_copy_retain_statement,
        legal_executed_copy_state_statement, legal_executed_review_statement,
        legal_feature_create_statement, legal_feature_event_statement,
        legal_feature_history_statement, legal_feature_notice_statement,
        legal_feature_update_statement, legal_file_preservation_statement,
        legal_hold_notification_statement, legal_hold_targets_expand_statement,
        legal_inspections_erase_statement, legal_intake_apply_statement,
        legal_intake_form_approve_statement, legal_intake_form_create_statement,
        legal_item_create_statement, legal_item_state_advance_statement,
        legal_item_update_statement, legal_job_health_failure_statement,
        legal_job_health_renew_statement, legal_job_health_start_statement,
        legal_job_health_success_statement, legal_law_revision_import_statement,
        legal_law_source_notification_statement, legal_law_source_register_statement,
        legal_link_upload_statement, legal_member_add_statement, legal_member_retain_statement,
        legal_native_reference_statement, legal_pending_scan_statement,
        legal_portal_accept_share_statement, legal_portal_access_event_statement,
        legal_portal_advance_upload_statement, legal_portal_counsel_entry_statement,
        legal_portal_counsel_history_statement, legal_portal_external_comment_statement,
        legal_portal_external_upload_statement, legal_portal_interaction_event_statement,
        legal_portal_receipt_statement, legal_portal_upload_event_statement,
        legal_processing_job_statement, legal_processing_retire_statement,
        legal_proposal_accept_statement, legal_quarantine_event_statement,
        legal_quarantined_source_statement, legal_requester_route_statement,
        legal_retention_assign_statement, legal_retention_authorization_statement,
        legal_retention_change_statement, legal_retention_destroyed_event_statement,
        legal_retention_policy_create_statement, legal_retention_policy_decide_statement,
        legal_retention_request_statement, legal_retention_started_event_statement,
        legal_retire_event_statement, legal_retire_ledger_statement, legal_retire_source_statement,
        legal_saved_view_statement, legal_settings_configure_statement,
        legal_shares_revoke_statement, legal_signer_view_statement, legal_sla_notice_statement,
        legal_source_check_bind_statement, legal_source_check_review_statement,
        legal_source_chunk_insert_statement, legal_stored_document_insert_statement,
        legal_stored_original_statement, legal_subtype_create_statement,
        legal_subtype_update_statement, legal_text_review_import_statement,
        legal_trust_addition_statement, legal_trust_decision_statement,
        legal_uploaded_intent_statement, notification_statement, org_node_room_rename_statement,
        org_node_room_statement, org_node_team_statement,
        organization_change_notification_statement, payroll_advance_notification_statement,
        payroll_advances_close_statement, payroll_correction_notification_statement,
        payroll_deduction_consumption_statement, payroll_final_pay_cancel_event_statement,
        payroll_final_pay_prep_cancel_statement, payroll_repayment_collect_statement,
        payroll_run_cancel_statement, payroll_statutory_profile_decide_statement,
        payroll_statutory_profile_insert_statement, people_assign_level_statement,
        people_attachment_owner_version_statement, people_beta_employee_statement,
        people_beta_engagement_statement, people_beta_person_statement,
        people_draft_employee_statement, people_draft_engagement_statement,
        people_draft_history_statement, people_expense_payment_cancel_statement,
        people_handoff_compensation_statement, people_handoff_engagement_statement,
        people_handoff_person_statement, people_issued_payslip_statement,
        people_leave_evidence_manifest_statement, people_legacy_leave_employee_statement,
        people_legacy_leave_request_statement, people_org_relocation_employee_statement,
        people_org_relocation_engagement_statement, people_prep_task_complete_statement,
        people_prep_task_reschedule_statement, people_self_service_employee_statement,
        people_statutory_remittance_statement, people_worker_placement_statement,
        people_worker_starter_statement, plan_attachment_access_event_statement,
        plan_customer_portal_action_statement, plan_customer_portal_notification_statement,
        plan_finance_refund_notification_statement, plan_notification_statement,
        plan_roster_coverage_statement, plan_values_statement,
        plan_workflow_notification_statement, pms_finance_allocation_delete_statement,
        pms_finance_allocation_insert_statement, pms_finance_bank_match_statement,
        pms_finance_invoice_statement, pms_finance_invoice_update_statement,
        pms_finance_party_statement, pms_finance_payment_statement, pos_registers_front_statement,
        pos_registers_statement, pos_sale_statement, pos_settings_statement,
        refund_bank_match_statement, refund_instruction_confirm_statement,
        refund_instruction_export_statement, refund_instruction_insert_statement,
        refund_instruction_resolve_statement, refund_obligation_approve_statement,
        refund_obligation_bump_statement, refund_obligation_bump2_statement,
        refund_obligation_settle_statement, refund_payment_insert_statement,
        release_event_reviewed_statement, release_event_revoked_statement,
        release_event_submitted_statement, rfq_notification_statement,
        roster_coverage_notification_statement, social_agent_reply_statement,
        social_mention_notice_statement, social_mention_statement, social_task_origin_statement,
        social_topic_binding_statement, social_topic_statement,
        statutory_package_approve_statement, statutory_package_export_statement,
        statutory_package_file_statement, statutory_package_insert_statement,
        statutory_package_supersede_statement, supplier_bill_notification_statement,
        supplier_promise_notification_statement, tax_entry_correction_decision_statement,
        tax_entry_decision_statement, tax_entry_insert_statement, tax_package_event_statement,
        thai_doc_change_decision_statement, thai_doc_change_insert_statement,
        thai_doc_event_issued_statement, thai_doc_event_supersede_statement,
        thai_doc_issue_statement, thai_doc_sequence_bump_statement,
        thai_doc_sequence_seed_statement, vat_correction_decision_statement,
        vat_correction_insert_statement, wh_assessment_decision_statement,
        wh_assessment_insert_statement, wh_assessment_reversed_statement, wh_bank_match_statement,
        wh_bank_match2_statement, wh_income_line_insert_statement, wh_package_decision_statement,
        wh_package_insert_statement, wh_package_reverse_statement, wh_package_settle_statement,
        wh_payment_withholding_statement, wh_remittance_insert_statement,
        wh_remittance_item_insert_statement, wh_remittance_reverse_statement,
        wh_thai_document_cancel_statement, wh_withholding_consumed_statement,
        workflow_command_assertion_clear_many_statement,
        workflow_command_assertion_clear_statement, workflow_invoicing_notification_statement,
        workflow_notification_statement,
    };
}

/// Native notification statement HTTP ingress.
pub mod notification_statement_http {
    pub use crate::adapters::notification_statement_http::{
        StatementBackend, StatementExecuteFuture, StatementFuture, StatementRequest,
        StatementTarget,
        holding_notification_statement_router, notification_statement_router,
        system_notification_statement_router,
    };
}

/// Native owner-write command ingress (wf1a7 retirement slice).
pub mod wf1a7_http {
    pub use crate::adapters::wf1a7::supported as owner_write_kind_supported;
    pub use crate::adapters::wf1a7_http::{
        OwnerWriteBackend, OwnerWriteCommand, OwnerWriteExecuteFuture, OwnerWriteFuture,
        OwnerWriteRequest,
        OwnerWriteTarget, owner_write_company_router, owner_write_company_router_with_default,
        owner_write_router, owner_write_system_router,
    };
}

/// Native owner-write statement builder on the caller-owned serializable unit.
pub mod wf1a7 {
    pub use crate::adapters::wf1a7::{owner_sql, statement_for, wf1a7_statement};
}

/// Native Collaboration command envelope: fixed owner SQL plus the workflow
/// receipt/audit/outbox ledger on one caller-owned serializable unit.
pub mod native_command {
    pub use crate::adapters::native_command_http::{
        NativeCommandHttpBackend, NativeCommandHttpExecuteFuture, NativeCommandHttpFuture,
        NativeCommandHttpRequest,
        NativeCommandHttpResponse, NativeCommandHttpTarget, collaboration_native_command_router,
        native_command_company_router, native_command_router,
    };
    pub use crate::adapters::native_command_postgres::PgCollaborationNativeBackend;
    pub use crate::application::native_command::{
        AdmittedStatement, NativeCommandFuture, NativeCommandOutcome, NativeCommandRepository,
        admit, admit_statement, execute_native_command,
    };
    pub use crate::domain::native_command::{
        MAX_STATEMENTS, MAX_VALUE_SCALARS, MAX_VALUES, NativeCommand, NativeFollowup,
        invalid as native_command_invalid, unavailable as native_command_unavailable,
    };
}
pub mod collaboration_plan_execute {
    pub use crate::adapters::collaboration_plan_execute::PgCollaborationPlanExecutor;
}
pub mod guided_intake_quota;
pub mod inbox_post_http;
pub mod native_lane_15;
pub mod native_lane_16;

pub mod beta_http;

/// Native Social AI draft slice for `POST posts/{id}/ai-drafts`
/// (`wave2_posts_collab::social_ai`): draft identity, prior-draft replay
/// decisions, provider-result validation and the reserve/provider failure
/// shapes composition binds behind [`beta_http`]'s `ai_draft` port.
pub mod social_ai {
    pub use crate::adapters::wave2_posts_collab::social_ai::{
        AiResult, CONCURRENT_LIMIT, DRAFT_TTL_MS, PER_MINUTE_LIMIT, PRIOR_DRAFT_SQL, PriorAction,
        PriorCheck, PriorDraft, RATE_WINDOW_MS, RESERVE_LEASE_MS, RESULT_JSON_SCHEMA, ROSTER_LIMIT,
        actor_json, check_refs, check_summary, comments_json, draft_id, draft_reply, kind_str,
        month_key, parse_result, parse_stored_result, prior_decision, provider_failure,
        read_prior_draft, reserve_failure, system_prompt, unconfigured_failure,
        valid_iso_datetime_offset,
    };
}

pub mod beta_drafts_http;

pub mod native_r3_post_ai_drafts;

pub mod native_r3_post_task;

pub mod native_r3_collaboration;

pub mod operations_http;

/// One-post view projection shared with composition bindings
/// (Organization member-profile view `posts` port).
pub mod beta_reads {
    pub use crate::domain::beta_reads::{
        AiDraftKind, AiDraftRequest, assemble_post_view, parse_ai_request,
    };
}

pub mod social_text_suggestions;

pub mod daily_plan_http;

pub mod executive_report_http;
#[path = "../adapters/pair_outcome_inbox.rs"] pub mod pair_outcome_inbox;
