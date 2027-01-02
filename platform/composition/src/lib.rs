//! Cross-owner assembly only. Business rules remain in each owner's public ports.
#[cfg(test)]
extern crate self as erpx_platform_composition;
#[cfg(feature = "legal-document-worker")]
pub mod legal_document_bridge;
#[cfg(feature = "legal-document-worker")]
pub mod legal_document_worker;
#[cfg(any(feature = "legal-pdf-worker", feature = "legal-document-worker"))]
mod legal_owner_bridge;
#[cfg(feature = "existing-business")]
mod legal_wave3;
#[cfg(any(
    feature = "legal-queue",
    feature = "legal-pdf-worker",
    feature = "legal-document-worker"
))]
pub mod legal_owner_policy;
#[cfg(feature = "legal-pdf-worker")]
pub mod legal_pdf_bridge;
#[cfg(feature = "legal-pdf-worker")]
pub mod legal_pdf_worker;
#[cfg(feature = "existing-business")]
pub mod legal_queue_source;
pub(crate) mod runtime_database;

#[cfg(any(feature = "legal-pdf-worker", feature = "legal-document-worker"))]
pub mod legal_system_worker;

#[cfg(feature = "legal-document-worker")]
pub mod legal_worker_bootstrap;

#[cfg(feature = "legal-document-worker")]
pub mod legal_runtime_worker;

#[cfg(feature = "legal-document-worker")]
pub mod legal_destruction_worker;

#[cfg(feature = "legal-queue")]
pub mod legal_queue_administration;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_workspace_reads;
pub mod finance_accounting_profiles_command;
pub mod finance_accrual_command;
pub mod finance_asset_command;
pub mod finance_bank_match_command;
pub mod finance_collection_command;
pub mod finance_configuration_command;
pub mod finance_consolidation_command;
pub mod finance_intercompany_command;
pub mod finance_refund_command;
pub mod finance_starter_command;
pub mod finance_expense_setup_command;
pub mod finance_tax_identity_command;
pub mod finance_payment_export_stub;
pub mod finance_payment_export;
pub mod finance_export_workspace;
pub mod finance_company_workspace;
#[cfg(feature = "existing-business")]
pub mod finance_ops_workspace;
pub mod finance_tax_workspace;
#[cfg(feature = "existing-business")]
pub mod finance_group_edition_workspace;
pub mod finance_refund_workspace;
pub mod finance_refund_export_recovery;
pub mod finance_withholding_month_workspace;
#[cfg(feature = "existing-business")]
pub mod finance_accrual_workspace;
pub mod finance_aging;
pub mod finance_calculation_run_detail;
pub mod finance_charts_list;
#[cfg(feature = "existing-business")]
pub mod finance_intercompany_workspace;
pub mod finance_periods_list;
pub mod finance_statement_package;
pub mod finance_today;
pub mod people_ports;
#[cfg(feature = "existing-business")]
pub mod front_catchall;
pub mod finance_instrument_command;
pub mod finance_asset_policy_command;
pub mod finance_book_adjustment_command;
pub mod finance_business_contract_command;
pub mod finance_billing_correction_command;
pub mod finance_book_rule_command;
pub mod finance_company_tool_command;
pub mod finance_dimension_command;
pub mod finance_acquisition_edition_command;
pub mod finance_recognition_command;
pub mod finance_group_edition_command;
pub mod finance_ownership_edition_command;
pub mod finance_plan_command;
pub mod finance_year_closing_command;
pub mod finance_calculation_run_command;
pub mod finance_fx_revaluation_command;
pub mod finance_period_close_check_command;
pub mod finance_zero_usage_bill_command;
#[cfg(any(feature = "existing-business", feature = "field-service"))]
pub mod finance_journal_review;

#[cfg(feature = "legal-queue")]
pub mod legal_processing_status;

#[cfg(any(feature = "business-http", feature = "finance-field-write"))]
pub mod business_http;

#[cfg(any(
    feature = "field-service-http",
    feature = "existing-business",
    feature = "field-service"
))]
pub mod http_scope;

#[cfg(feature = "private-field-api")]
pub mod native_lane_mounts;
#[cfg(feature = "private-field-api")]
pub mod people_mounts;
#[cfg(feature = "private-field-api")]
pub mod assets_page;
#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
pub mod projects_page;
#[cfg(feature = "private-field-api")]
pub mod leave_r3;
#[cfg(feature = "private-field-api")]
pub mod expenses_r3;
#[cfg(feature = "private-field-api")]
pub mod overtime_r3;
#[cfg(feature = "private-field-api")]
pub mod platform_layouts_r3;
#[cfg(feature = "private-field-api")]
pub mod private_development_api;
#[cfg(feature = "private-field-api")]
pub mod sales_order_page;
#[cfg(feature = "private-field-api")]
pub mod jobs;
#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
mod shared_link_content;
#[cfg(feature = "private-field-api")]
mod records_search;

#[cfg(feature = "existing-business")]
mod files_object_store;
#[cfg(feature = "existing-business")]
pub use files_object_store::{HoldingOriginalStore, local_holding_original_store};

#[cfg(feature = "existing-business")]
pub mod approval_oversight;
#[cfg(any(feature = "existing-business", feature = "field-service"))]
mod approval_open_policy;
#[cfg(any(feature = "existing-business", feature = "field-service"))]
mod approval_decision_policy;
mod asset_command_wire;
pub mod asset_http;
#[cfg(feature = "existing-business")]
pub mod native_work_snapshot;
#[cfg(feature = "existing-business")]
pub mod native_work_summary;
#[cfg(feature = "existing-business")]
pub mod native_work_report;
#[cfg(feature = "existing-business")]
mod work_card_preferences;
mod work_expense_probe;
mod employee_request_probe;
#[cfg(feature = "existing-business")]
mod work_probe;
#[cfg(feature = "existing-business")]
pub(crate) mod expenses_flow;
#[cfg(feature = "existing-business")]
pub mod workflow_projection_worker;

#[cfg(feature = "existing-business")]
pub mod asset_purchase_image;
#[cfg(feature = "existing-business")]
pub mod asset_retirement_work;
#[cfg(feature = "existing-business")]
pub mod assets_read;
#[cfg(feature = "existing-business")]
pub mod legal_read;
#[cfg(feature = "existing-business")]
pub mod benefits;
#[cfg(feature = "existing-business")]
pub mod billing;
pub mod billing_stripe;
#[cfg(feature = "existing-business")]
pub mod beta_webhook;
#[cfg(feature = "private-field-api")]
pub mod billing_r3;
#[cfg(feature = "private-field-api")]
pub mod attestation_r3;
#[cfg(feature = "private-field-api")]
pub mod finance_root_r3;
#[cfg(feature = "private-field-api")]
pub mod media_r3;
#[cfg(feature = "private-field-api")]
pub mod account_r3;
#[cfg(feature = "existing-business")]
pub mod attachment_dispatcher_ports;
#[cfg(feature = "existing-business")]
mod uploads_impls;
#[cfg(feature = "existing-business")]
pub mod media_publication_manage;
#[cfg(feature = "existing-business")]
pub mod files_link_set;
// Wave-1 native axum command composition (mounted by private_development_api).
#[cfg(feature = "existing-business")]
pub mod account_time_preference_http;
#[cfg(feature = "existing-business")]
pub mod account_profile_public_http;
#[cfg(feature = "existing-business")]
pub mod provider_context_http;
pub mod agent_ai_gateway;
#[cfg(feature = "existing-business")]
pub mod agent_ai_providers;
#[cfg(feature = "existing-business")]
pub mod agent_governance;
#[cfg(feature = "existing-business")]
pub mod brand_identity;
#[cfg(feature = "existing-business")]
pub mod brand_identity_http;
#[cfg(feature = "existing-business")]
pub mod branding;
#[cfg(feature = "existing-business")]
pub mod collaboration;
#[cfg(feature = "existing-business")]
pub mod collaboration_wf1a7;
#[cfg(feature = "existing-business")]
pub mod beta_uploads;
#[cfg(feature = "existing-business")]
pub mod company_money;
#[cfg(feature = "existing-business")]
mod company_plugins;
#[cfg(feature = "existing-business")]
pub mod finance_owner_write;
#[cfg(feature = "existing-business")]
pub mod financial_asset_ports;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod finance_payments_list;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod finance_supplier_batch_read;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod procurement_request_progress;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod iam_console_read;
#[cfg(feature = "existing-business")]
pub mod commerce;
#[cfg(feature = "existing-business")]
pub mod commerce_owner_write;
#[cfg(feature = "existing-business")]
pub mod commerce_sales_service_products;
#[cfg(feature = "existing-business")]
pub mod commerce_posting_setup;
#[cfg(feature = "existing-business")]
pub mod commerce_invoicing;
#[cfg(feature = "existing-business")]
pub mod commerce_masters;
#[cfg(feature = "existing-business")]
pub mod commerce_reads;
#[cfg(feature = "existing-business")]
pub mod commerce_request_linkage;
#[cfg(feature = "existing-business")]
pub mod commercial;
#[cfg(feature = "existing-business")]
pub mod commercial_owner_read;
#[cfg(feature = "existing-business")]
pub mod commercial_owner_write;
#[cfg(feature = "existing-business")]
pub mod commercial_package_settlement;
#[cfg(feature = "existing-business")]
pub mod crm;
#[cfg(feature = "existing-business")]
pub mod crm_activity_workspace;
#[cfg(feature = "existing-business")]
pub mod crm_attachment_policy;
#[cfg(feature = "existing-business")]
pub mod crm_intake;
#[cfg(feature = "existing-business")]
pub mod crm_calendar_lead_facts;
#[cfg(feature = "existing-business")]
pub mod crm_collaboration_lead;
#[cfg(feature = "existing-business")]
pub mod crm_sales_projection;
#[cfg(feature = "existing-business")]
pub mod crm_work;
#[cfg(feature = "existing-business")]
pub mod planning_evidence;
#[cfg(feature = "existing-business")]
pub mod crm_reassign_wire;
#[cfg(feature = "existing-business")]
pub mod crm_recipient_eligibility;
#[cfg(feature = "existing-business")]
pub mod customer_360;
#[cfg(feature = "existing-business")]
pub mod customer_360_notes;
#[cfg(feature = "existing-business")]
pub mod customer_portal;
#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
pub mod customer_portal_page;
#[cfg(feature = "existing-business")]
pub mod customer_portal_locks;
#[cfg(feature = "existing-business")]
pub mod customer_portal_mode;
#[cfg(feature = "existing-business")]
pub mod customer_authority;
#[cfg(feature = "existing-business")]
pub mod customer_authority_wave3;
#[cfg(feature = "existing-business")]
pub mod customer_portal_invitation_worker;
#[cfg(feature = "position-gpo-connector")]
pub mod directory_operation_worker;
#[cfg(feature = "existing-business")]
pub mod ecommerce;
#[cfg(feature = "existing-business")]
pub mod ecommerce_listing;
#[cfg(feature = "existing-business")]
pub mod ecommerce_route;
#[cfg(feature = "existing-business")]
pub mod executive_connections;
#[cfg(feature = "existing-business")]
pub mod executive_reads;
pub mod ezze_narrative;
#[cfg(feature = "existing-business")]
pub mod executive_generation;
#[cfg(feature = "existing-business")]
pub mod executive_generation_worker;
#[cfg(feature = "existing-business")]
pub mod executive_report_commands;
#[cfg(feature = "existing-business")]
pub mod executive_reports;
#[cfg(feature = "existing-business")]
pub mod executive_seams;
#[cfg(feature = "existing-business")]
pub mod files;
pub mod files_wave1b;
#[cfg(any(feature = "existing-business", feature = "field-service"))]
pub mod finance_attachment_binding;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod finance_bank_http;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod finance_bank_workspace;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod finance_generic_payment;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod finance_generic_payment_http;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod finance_journal_detail;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod finance_supplier_batch;
#[cfg(feature = "existing-business")]
pub mod handbook;
#[cfg(feature = "existing-business")]
pub mod identity_access;
pub mod identity_access_review_alerts;
pub mod private_file_denial;
#[cfg(feature = "existing-business")]
pub mod learning;
#[cfg(feature = "existing-business")]
pub mod legal;
#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
pub mod legal_page;
#[cfg(feature = "existing-business")]
pub mod legal_portal_preferences;
#[cfg(feature = "existing-business")]
pub mod legal_portal_authority;
#[cfg(feature = "existing-business")]
pub mod maintenance;
#[cfg(feature = "existing-business")]
pub mod maintenance_asset_purchase_image;
#[cfg(feature = "existing-business")]
pub mod maintenance_create;
#[cfg(feature = "existing-business")]
pub mod manage_erpx;
#[cfg(feature = "existing-business")]
pub mod manufacturing;
#[cfg(feature = "existing-business")]
pub mod manufacturing_read;
pub mod workflow_wave3;
#[cfg(feature = "existing-business")]
pub mod workflow_install;
#[cfg(feature = "existing-business")]
pub mod manufacturing_wave3;
#[cfg(feature = "existing-business")]
pub mod marketing;
#[cfg(feature = "existing-business")]
pub mod marketing_read;
#[cfg(feature = "module-example")]
pub mod forms;
#[cfg(feature = "existing-business")]
pub mod member_profile_http;
#[cfg(feature = "existing-business")]
pub mod member_profile_view_http;
#[cfg(feature = "existing-business")]
pub mod operations;
#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
pub mod apps_page;
#[cfg(feature = "existing-business")]
pub mod guided_intake;
#[cfg(feature = "existing-business")]
pub mod assistant;
#[cfg(feature = "existing-business")]
pub mod organization_access;
pub mod organization_nodes;
#[cfg(any(feature = "existing-business", feature = "business-http"))]
pub mod organization_nodes_http;
#[cfg(feature = "existing-business")]
pub mod organization_position;
#[cfg(feature = "existing-business")]
pub mod organization_owner_write;
#[cfg(feature = "existing-business")]
pub mod organization_setup;
pub mod people_evaluation;
#[cfg(feature = "existing-business")]
pub mod people_payroll;
pub mod people_payroll_axum_wave4;
pub mod people_commands;
#[cfg(feature = "existing-business")]
pub mod people_workforce;
pub mod people_workforce_ports;
#[cfg(feature = "existing-business")]
pub mod platform_administration;
#[cfg(feature = "existing-business")]
pub mod platform_assignments_active_http;
#[cfg(feature = "existing-business")]
pub mod platform_iam;
#[cfg(feature = "existing-business")]
pub mod pms;
pub mod pms_night_audit_guard;
pub mod people_explorer_bindings;
#[cfg(feature = "existing-business")]
pub mod people_access_data;
pub mod pms_workspace_facts;
#[cfg(feature = "existing-business")]
pub mod pms_import_http;
#[cfg(feature = "existing-business")]
pub mod pms_owner_write;
#[cfg(feature = "existing-business")]
pub mod portal_enrollment;
#[cfg(feature = "existing-business")]
pub mod pos;
#[cfg(feature = "existing-business")]
pub mod pos_initial_stock;
#[cfg(any(feature = "business-http", feature = "finance-field-write"))]
pub mod pos_images;
#[cfg(feature = "existing-business")]
pub mod pos_day_close_http;
pub mod pos_effects;
#[cfg(feature = "existing-business")]
pub(crate) mod pos_events;
#[cfg(feature = "existing-business")]
pub mod pos_owner_writes;
#[cfg(feature = "existing-business")]
pub mod pos_stripe;
#[cfg(feature = "existing-business")]
pub mod pos_stripe_oauth;
pub mod pos_stripe_worker;
#[cfg(feature = "existing-business")]
pub mod position_gpo_worker;
#[cfg(feature = "existing-business")]
pub mod procurement;
#[cfg(feature = "existing-business")]
pub mod provisioning_worker;
pub mod runtime_wave2_native;
pub mod crm_wave2_native;
pub mod inventory_wave2;
pub mod commerce_wave2;
pub mod agent_wave2;
pub mod agent_supplementary_menu;
#[cfg(feature = "existing-business")]
pub mod agent_menu_generation;
#[cfg(feature = "existing-business")]
pub mod agent_ai_transport;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod pair_command_transport;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod pair_field_masking;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod pair_pms_owner;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod pair_pos_verify;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod pair_pos_submit;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod pair_handshake;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod pair_inbox_bridge;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod pair_pos_inbox;
pub mod commercial_wave2;
pub mod manage_erpx_wave2;
pub mod platform_administration_wave2;
#[cfg(feature = "existing-business")]
pub mod marketing_wave2_native;
#[cfg(feature = "existing-business")]
pub mod marketing_wave2;
#[cfg(feature = "existing-business")]
pub mod ecommerce_wave2;
pub mod executive_evidence_wave2;
pub mod work_projection_wave2;
pub mod procurement_wave2;
pub mod records_wave2;
#[cfg(feature = "existing-business")]
pub mod rfq_bind;
pub mod flow_http_bind;
#[cfg(feature = "existing-business")]
pub mod supplier_bill_workspace_bind;
#[cfg(feature = "existing-business")]
pub mod cust360_bind;
#[cfg(feature = "existing-business")]
pub mod posting_prereq_bind;
#[cfg(any(feature = "private-field-api", all(test, feature = "existing-business")))]
pub mod manufacturing_posting_prereq;
#[cfg(any(feature = "private-field-api", all(test, feature = "existing-business")))]
pub mod manufacturing_posting_setup;
#[cfg(feature = "existing-business")]
pub mod manufacturing_initial_stock;
#[cfg(feature = "existing-business")]
mod procurement_rfq_access;
#[cfg(feature = "existing-business")]
mod procurement_rfq_approval;
#[cfg(feature = "existing-business")]
mod procurement_rfq_notice;
#[cfg(feature = "existing-business")]
pub mod project_catchall_tasks;
#[cfg(feature = "existing-business")]
pub mod project_members;
#[cfg(feature = "existing-business")]
pub mod project_read;
#[cfg(feature = "existing-business")]
pub mod project_task_creation;
#[cfg(feature = "existing-business")]
pub mod projects;
#[cfg(feature = "existing-business")]
pub mod quality;
#[cfg(feature = "existing-business")]
pub mod quality_commands;
#[cfg(feature = "existing-business")]
pub mod quality_work_context_read;
#[cfg(any(feature = "existing-business", feature = "records-command"))]
pub mod records;
#[cfg(any(feature = "existing-business", feature = "records-command"))]
pub mod records_command;
#[cfg(any(
    feature = "existing-business",
    feature = "records-command"
))]
pub mod records_requests_http;
#[cfg(any(feature = "existing-business", feature = "records-command"))]
pub mod records_override;
#[cfg(any(
    feature = "existing-business",
    feature = "records-command"
))]
pub mod records_request_ai;
pub mod records_request_ai_provider;
pub mod staff_settings;
#[cfg(feature = "existing-business")]
pub mod routine_commands;
pub mod routine_editor_staff;
#[cfg(feature = "existing-business")]
pub mod sales;
#[cfg(feature = "existing-business")]
pub mod sales_cancellation;
#[cfg(feature = "existing-business")]
pub mod sales_followups;
#[cfg(feature = "existing-business")]
pub mod sales_notification_commands;
#[cfg(feature = "existing-business")]
pub mod sales_notification_reconciliation;
#[cfg(feature = "existing-business")]
pub mod people_lifecycle_worker;
#[cfg(feature = "existing-business")]
pub mod sales_notification_worker;
pub mod staff_task_alert_worker;
#[cfg(feature = "files-scan-worker")]
pub mod support_files;
#[cfg(feature = "existing-business")]
pub mod support_workspace;
#[cfg(feature = "existing-business")]
pub mod talent;
#[cfg(feature = "existing-business")]
pub mod talent_lifecycle;
#[cfg(feature = "existing-business")]
pub mod talent_detail_browser;
#[cfg(feature = "existing-business")]
pub mod catalog_verify;
pub mod user_management_worker;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod finance_presentation;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod finance_service_invoice_flow;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_invoice_flow_command;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_field_journal_flow;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_field_journal_flow_command;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_field_work;

#[cfg(any(
    feature = "existing-business",
    feature = "field-service",
    feature = "finance-field-read"
))]
pub mod finance_journal_environment;

#[cfg(any(
    feature = "existing-business",
    feature = "field-service",
    feature = "finance-field-read",
    feature = "finance-field-write"
))]
pub mod finance_production_release;

#[cfg(feature = "field-service")]
#[path = "finance_journal_review/field_service_parts.rs"]
mod finance_field_service_lineage;

#[cfg(any(feature = "business-http", feature = "finance-field-read"))]
pub mod finance_journal_detail_http;

#[cfg(feature = "existing-business")]
pub mod maintenance_parts;

#[cfg(feature = "directory-ldaps")]
pub mod directory_connection_administration;
#[cfg(feature = "directory-ldaps")]
pub mod directory_source_administration;
#[cfg(feature = "field-service")]
pub mod files_system_scan;

#[cfg(feature = "files-scan-worker")]
pub mod files_scan_native;

#[cfg(feature = "existing-business")]
pub mod maintenance_transitions;

#[cfg(all(feature = "directory-ldaps", feature = "business-http"))]
pub mod directory_source_http;
#[cfg(feature = "directory-ldaps")]
pub mod directory_source_wire;

#[cfg(feature = "existing-business")]
pub mod maintenance_settlement;

#[cfg(feature = "field-service")]
pub mod field_service_parts;

#[cfg(feature = "field-service")]
pub mod field_finance_history;

#[cfg(feature = "existing-business")]
pub mod field_attachment_global_marker;
#[cfg(feature = "existing-business")]
pub mod field_attachment_link_routing;
#[cfg(feature = "field-service")]
pub mod initial_count_terminal_history;

#[cfg(feature = "field-service")]
pub mod service_parts_posting_setup;
#[cfg(feature = "field-service")]
pub mod service_parts_prerequisite_setup;

#[cfg(feature = "field-service-http")]
pub mod field_service_http;
#[cfg(feature = "field-service-http")]
mod field_service_http_wire;

#[cfg(feature = "field-service-http")]
mod field_service_http_core;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_journal_batch;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_journal_create;

#[cfg(feature = "field-service")]
mod finance_journal_actor;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_invoice_post;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_invoice_post_http;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_due_draft_schedule_command;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_due_draft_schedule_http;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_no_charge;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
mod finance_service_no_charge_read;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_journal_edit;

#[cfg(any(feature = "business-http", feature = "finance-field-write"))]
pub mod finance_journal_create_http;

#[cfg(any(feature = "business-http", feature = "finance-field-write"))]
pub mod finance_journal_edit_http;

#[cfg(feature = "field-service")]
pub mod field_service_reservation_read;
#[cfg(feature = "field-service-http")]
pub mod field_service_reservation_read_http;

#[cfg(feature = "field-service")]
pub mod field_service_workspace;

#[cfg(feature = "field-service")]
pub mod field_service_detail;

#[cfg(feature = "field-service")]
pub mod field_attachment;

#[cfg(feature = "field-service")]
pub mod field_attachment_bind;
#[cfg(feature = "field-service")]
pub mod generic_attachment_bind;

#[cfg(feature = "field-service")]
pub mod generic_bind_family_versions;

#[cfg(feature = "field-service")]
pub mod field_attachment_intake;

#[cfg(feature = "field-service-http")]
pub mod field_attachment_intake_http;
#[cfg(feature = "field-service-http")]
pub mod field_upload_http;

#[cfg(feature = "field-service")]
pub mod field_attachment_intake_contracts;

#[cfg(feature = "field-service")]
pub mod field_collaboration_command;
#[cfg(feature = "field-service")]
pub mod field_collaboration_read;
#[cfg(feature = "field-service")]
pub mod field_inbox_read;
#[cfg(feature = "field-service-http")]
pub mod field_service_package_http;
#[cfg(feature = "field-service")]
pub mod field_service_package_settlement;
#[cfg(feature = "field-service")]
mod field_service_records_source;
#[cfg(feature = "field-service")]
pub mod field_service_source_record;

#[cfg(feature = "field-service")]
pub mod field_executive_evidence;
#[cfg(feature = "field-service")]
pub mod field_executive_read;
#[cfg(feature = "field-service")]
pub mod field_inbox_command;
#[cfg(feature = "field-service")]
pub mod field_support_read;
#[cfg(feature = "field-service")]
mod finance_field_journal_history;
mod finance_generic_history;
#[cfg(feature = "existing-business")]
mod messaging_attachment_content;
#[cfg(feature = "existing-business")]
pub mod messaging_attachment_history;
#[cfg(feature = "existing-business")]
pub mod messaging_attachment_leases;
#[cfg(feature = "existing-business")]
pub mod talent_attachment_content;
#[cfg(feature = "existing-business")]
pub mod talent_attachment_leases;
#[cfg(feature = "existing-business")]
pub mod incident_attachment_sources;
#[cfg(feature = "existing-business")]
mod incident_attachment_policy;
#[cfg(feature = "existing-business")]
mod incident_attachment_content;
#[cfg(feature = "existing-business")]
pub mod support_ticket_attachment_sources;
#[cfg(feature = "existing-business")]
pub mod support_ticket_attachment_policy;
#[cfg(feature = "existing-business")]
mod support_ticket_attachment_content;
#[cfg(feature = "existing-business")]
mod brand_attachment_content;
#[cfg(feature = "existing-business")]
mod inventory_attachment_content;
#[cfg(feature = "existing-business")]
pub mod staff_task_record_project_policy;
#[cfg(feature = "existing-business")]
pub mod staff_task_record_work_policy;
#[cfg(feature = "existing-business")]
pub mod staff_task_social_handover;
#[cfg(feature = "existing-business")]
pub mod staff_task_social_post_authority;
#[cfg(feature = "existing-business")]
pub mod staff_task_record_origin;
#[cfg(feature = "existing-business")]
pub mod staff_task_files_owner_bind;
#[cfg(feature = "existing-business")]
pub mod staff_task_files_social_history;
#[cfg(feature = "existing-business")]
pub mod support_ticket_staff_task_origin;
#[cfg(feature = "existing-business")]
pub mod support_ticket_files_bind;
#[cfg(feature = "existing-business")]
pub mod staff_task_social_owner_history;
#[cfg(feature = "existing-business")]
pub mod supplier_bill_attachment_history;
#[cfg(feature = "existing-business")]
pub mod supplier_bill_attachment_leases;
#[cfg(feature = "existing-business")]
pub mod supplier_bill_attachment_sources;
#[cfg(feature = "existing-business")]
mod supplier_bill_attachment_content;
#[cfg(feature = "field-service")]
mod finance_service_invoice_history;

#[cfg(feature = "existing-business")]
pub mod graph_event;
#[cfg(feature = "existing-business")]
pub mod graph_monitor;
#[cfg(feature = "existing-business")]
pub mod graph_webhook;
#[cfg(feature = "existing-business")]
pub mod graph_outbox;
#[cfg(feature = "existing-business")]
pub mod graph_reconcile;
#[cfg(feature = "existing-business")]
pub mod graph_recovery;
#[cfg(feature = "existing-business")]
pub mod graph_publication;
#[cfg(feature = "existing-business")]
pub mod graph_publication_http;
#[cfg(feature = "existing-business")]
pub mod graph_inbox_http;
#[cfg(feature = "existing-business")]
pub mod graph_wake;
#[cfg(feature = "existing-business")]
pub mod graph_approval;
#[cfg(feature = "existing-business")]
pub mod graph_resume;
#[cfg(feature = "existing-business")]
pub mod graph_subflow;
#[cfg(feature = "existing-business")]
pub mod graph_loop;
#[cfg(feature = "existing-business")]
pub mod workspace_query;
#[cfg(feature = "existing-business")]
pub mod workspace_query_http;
#[cfg(feature = "existing-business")]
pub mod workspace_publication;
#[cfg(feature = "existing-business")]
pub mod workspace_publication_http;
#[cfg(feature = "existing-business")]
pub mod workspace_submission;
#[cfg(feature = "existing-business")]
pub mod workspace_submission_http;
#[cfg(feature = "existing-business")]
pub mod workspace_event_bridge;
#[cfg(feature = "existing-business")]
pub(crate) mod vip_qualification;
#[cfg(feature = "existing-business")]
pub(crate) mod vip_reward;
#[cfg(feature = "existing-business")]
pub(crate) mod vip_workspace_grants;
#[cfg(feature = "existing-business")]
pub(crate) mod workspace_revision_lookup;
#[cfg(feature = "existing-business")]
pub mod workspace_trigger;
pub mod module_assembly;
#[cfg(feature = "module-example")]
mod module_example;

#[cfg(feature = "field-service")]
pub mod field_dependency_worker;
#[cfg(feature = "field-service")]
pub mod service_company_ownership;
#[cfg(feature = "field-service")]
pub mod service_count_worker;
#[cfg(feature = "field-service")]
pub mod service_customer_preparation;
#[cfg(feature = "field-service")]
pub mod service_initial_physical_stock;
#[cfg(feature = "field-service")]
mod service_initial_physical_stock_action;
#[cfg(feature = "field-service")]
mod service_initial_physical_stock_command;
#[cfg(feature = "field-service")]
pub mod service_initial_physical_stock_contracts;
#[cfg(feature = "field-service")]
mod service_initial_physical_stock_create;
#[cfg(feature = "field-service")]
mod service_initial_physical_stock_flow;
#[cfg(feature = "field-service")]
mod service_initial_physical_stock_purchases;
#[cfg(feature = "field-service")]
mod service_initial_physical_stock_read;
#[cfg(feature = "field-service")]
mod service_initial_physical_stock_record;
#[cfg(feature = "field-service")]
mod service_initial_physical_stock_sources;
#[cfg(feature = "field-service-http")]
pub mod service_initial_physical_stock_transport;
#[cfg(feature = "field-service")]
pub mod service_initial_physical_stock_update;
#[cfg(feature = "field-service")]
pub mod service_stock_setup;

#[cfg(feature = "field-service")]
pub mod field_attachment_intake_command;

#[cfg(feature = "files-scan-worker")]
pub mod files_scan_worker;

#[cfg(feature = "files-scan-worker")]
pub mod field_files_runtime_configuration;

#[cfg(feature = "files-scan-worker")]
pub mod field_files_cleanup_worker;

#[cfg(feature = "field-service")]
pub mod field_operations_command;

#[cfg(feature = "field-push-worker")]
pub mod field_push_worker;

#[cfg(feature = "field-service")]
pub mod field_reservation_alerts;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub mod inventory_availability_http;
pub mod inventory_availability_read;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_count_commands;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_count_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_count_reads;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_initial_physical_commands;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_initial_physical_reads;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_landed_cost_commands;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_owner_commands_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_reorder_commands;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_reorder_reads;
pub mod inventory_reservation_alerts;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_stock_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_stock_read;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_transfer_commands;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_transit_commands;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod inventory_transit_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod manufacturing_order_commands;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod manufacturing_order_http;
#[cfg(feature = "private-field-api")]
pub mod quality_alert_worker;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod quality_count_notices;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod quality_count_origin;

#[cfg(feature = "field-service")]
pub mod native_work_roles;

#[cfg(feature = "field-service-http")]
pub mod native_work_roles_http;

#[cfg(feature = "field-service")]
pub mod native_account_preferences;

#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod native_session_context;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_receipt_create;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_receipt_http;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_receipt_review;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_receipt_bank;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_receipt_confirm;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_payment_allocate;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_payment_reverse;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_field_files_intake_command;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_field_journal_files;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
mod finance_field_journal_files_bind;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub mod finance_service_receipt_files;

#[cfg(feature = "existing-business")]
pub mod portal_support_commands;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_evidence_command;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_evidence_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_incident_command;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_incident_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_read_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_session_command;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_session_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_sla_command;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_sla_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_ticket_command;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_ticket_http;
#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod support_ticket_read;
