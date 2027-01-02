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
mod legal_owner_writes;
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

pub mod mods_finance;
pub use mods_finance::*;
#[cfg(feature = "field-service")]
pub(crate) use mods_finance::finance_field_service_lineage;
#[cfg(feature = "field-service")]
pub(crate) use mods_finance::finance_journal_actor;
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub(crate) use mods_finance::finance_service_no_charge_read;
#[cfg(feature = "field-service")]
pub(crate) use mods_finance::finance_field_journal_history;
pub(crate) use mods_finance::finance_generic_history;
#[cfg(feature = "field-service")]
pub(crate) use mods_finance::finance_service_invoice_history;
#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
pub(crate) use mods_finance::finance_field_journal_files_bind;
pub mod people_ports;
#[cfg(feature = "existing-business")]
pub mod front_catchall;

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
pub mod holding_route_mounts;
#[cfg(feature = "private-field-api")]
pub mod hospitality_tax_documents;
#[cfg(feature = "private-field-api")]
pub mod people_mounts;
#[cfg(feature = "private-field-api")]
pub mod assets_page;
#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
pub mod projects_page;
#[cfg(feature = "private-field-api")]
pub mod leave_requests;
#[cfg(feature = "private-field-api")]
pub mod expenses_owner_commands;
#[cfg(feature = "private-field-api")]
pub mod overtime_requests;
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
pub mod work_snapshot;
#[cfg(feature = "existing-business")]
pub mod work_summary;
#[cfg(feature = "existing-business")]
pub mod work_report;
#[cfg(feature = "existing-business")]
pub mod work_reports;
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
pub mod billing_forecast;
#[cfg(feature = "private-field-api")]
pub mod files_sanitization_attestation;
#[cfg(feature = "private-field-api")]
pub mod media_publications;
#[cfg(feature = "private-field-api")]
pub mod account_preferences;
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
pub mod collaboration_owner_writes;
#[cfg(feature = "existing-business")]
pub mod beta_uploads;
#[cfg(feature = "existing-business")]
pub mod company_money;
#[cfg(feature = "existing-business")]
mod company_plugins;
#[cfg(feature = "existing-business")]
pub mod financial_asset_ports;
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
pub mod customer_authority_owner_writes;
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
pub mod files_owner_commands;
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
pub mod workflow_owner_writes;
#[cfg(feature = "existing-business")]
pub mod workflow_install;
#[cfg(feature = "existing-business")]
pub mod manufacturing_owner_writes;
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
pub mod people_payroll_owner_commands;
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
pub mod runtime_owner_commands;
pub mod crm_owner_commands;
pub mod inventory_owner_commands;
pub mod commerce_warehouse_save;
pub mod agent_quota_commands;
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
pub mod commercial_grant_save;
pub mod manage_erpx_email_delivery;
pub mod platform_engineering_verification;
#[cfg(feature = "existing-business")]
pub mod marketing_owner_commands;
#[cfg(feature = "existing-business")]
pub mod marketing_wave2;
#[cfg(feature = "existing-business")]
pub mod ecommerce_checkout_commands;
pub mod executive_evidence_commands;
pub mod work_home_read_cursor;
pub mod procurement_owner_commands;
pub mod records_owner_commands;
#[cfg(feature = "existing-business")]
pub mod rfq_bind;
pub mod flow_http_bind;
#[cfg(feature = "existing-business")]
pub mod supplier_bill_workspace_bind;
#[cfg(feature = "existing-business")]
pub mod customer_portal_attachments;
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


#[cfg(feature = "existing-business")]
pub mod maintenance_parts;

#[cfg(feature = "directory-ldaps")]
pub mod directory_connection_administration;
#[cfg(feature = "directory-ldaps")]
pub mod directory_source_administration;
#[cfg(feature = "field-service")]
pub mod files_system_scan;

#[cfg(feature = "files-scan-worker")]
pub mod attachment_scan_worker;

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
pub mod work_roles;

#[cfg(feature = "field-service-http")]
pub mod work_roles_http;

#[cfg(feature = "field-service")]
pub mod workspace_preferences;

#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
pub mod session_context;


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

pub mod agent {
    pub use super::agent_ai_gateway as ai_gateway;
    #[cfg(feature = "existing-business")]
    pub use super::agent_ai_providers as ai_providers;
    #[cfg(feature = "existing-business")]
    pub use super::agent_ai_transport as ai_transport;
    #[cfg(feature = "existing-business")]
    pub use super::agent_governance as governance;
    #[cfg(feature = "existing-business")]
    pub use super::agent_menu_generation as menu_generation;
    pub use super::agent_supplementary_menu as supplementary_menu;
    pub use super::agent_quota_commands as wave2;
}

pub mod assets {
    pub use super::asset_http as http;
    #[cfg(feature = "existing-business")]
    pub use super::asset_purchase_image as purchase_image;
    #[cfg(feature = "existing-business")]
    pub use super::asset_retirement_work as retirement_work;
    #[cfg(feature = "private-field-api")]
    pub use super::assets_page as page;
    #[cfg(feature = "existing-business")]
    pub use super::assets_read as read;
}

pub mod brand {
    #[cfg(feature = "existing-business")]
    pub use super::brand_identity as identity;
    #[cfg(feature = "existing-business")]
    pub use super::brand_identity_http as identity_http;
}

pub mod collaboration_group {
    #[cfg(feature = "existing-business")]
    pub use super::collaboration_owner_writes as wf1a7;
}

pub mod commerce_group {
    #[cfg(feature = "existing-business")]
    pub use super::commerce_invoicing as invoicing;
    #[cfg(feature = "existing-business")]
    pub use super::commerce_masters as masters;
    #[cfg(feature = "existing-business")]
    pub use super::commerce_owner_write as owner_write;
    #[cfg(feature = "existing-business")]
    pub use super::commerce_posting_setup as posting_setup;
    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub use super::commerce_reads as reads;
    #[cfg(feature = "existing-business")]
    pub use super::commerce_request_linkage as request_linkage;
    #[cfg(feature = "existing-business")]
    pub use super::commerce_sales_service_products as sales_service_products;
    pub use super::commerce_warehouse_save as wave2;
}

pub mod commercial_group {
    #[cfg(feature = "existing-business")]
    pub use super::commercial_owner_read as owner_read;
    #[cfg(feature = "existing-business")]
    pub use super::commercial_owner_write as owner_write;
    #[cfg(feature = "existing-business")]
    pub use super::commercial_package_settlement as package_settlement;
    pub use super::commercial_grant_save as wave2;
}

pub mod crm_group {
    #[cfg(feature = "existing-business")]
    pub use super::crm_activity_workspace as activity_workspace;
    #[cfg(feature = "existing-business")]
    pub use super::crm_attachment_policy as attachment_policy;
    #[cfg(feature = "existing-business")]
    pub use super::crm_calendar_lead_facts as calendar_lead_facts;
    #[cfg(feature = "existing-business")]
    pub use super::crm_collaboration_lead as collaboration_lead;
    #[cfg(feature = "existing-business")]
    pub use super::crm_intake as intake;
    #[cfg(feature = "existing-business")]
    pub use super::crm_reassign_wire as reassign_wire;
    #[cfg(feature = "existing-business")]
    pub use super::crm_recipient_eligibility as recipient_eligibility;
    #[cfg(feature = "existing-business")]
    pub use super::crm_sales_projection as sales_projection;
    pub use super::crm_owner_commands as wave2_native;
    #[cfg(feature = "existing-business")]
    pub use super::crm_work as work;
}

pub mod customer {
    #[cfg(feature = "existing-business")]
    pub use super::customer_360 as customer_360;
    #[cfg(feature = "existing-business")]
    pub use super::customer_360_notes as customer_360_notes;
    #[cfg(feature = "existing-business")]
    pub use super::customer_authority as authority;
    #[cfg(feature = "existing-business")]
    pub use super::customer_authority_owner_writes as authority_wave3;
    #[cfg(feature = "existing-business")]
    pub use super::customer_portal as portal;
    #[cfg(feature = "existing-business")]
    pub use super::customer_portal_invitation_worker as portal_invitation_worker;
    #[cfg(feature = "existing-business")]
    pub use super::customer_portal_locks as portal_locks;
    #[cfg(feature = "existing-business")]
    pub use super::customer_portal_mode as portal_mode;
    #[cfg(all(feature = "private-field-api", feature = "existing-business"))]
    pub use super::customer_portal_page as portal_page;
}

pub mod directory {
    #[cfg(feature = "directory-ldaps")]
    pub use super::directory_connection_administration as connection_administration;
    #[cfg(feature = "position-gpo-connector")]
    pub use super::directory_operation_worker as operation_worker;
    #[cfg(feature = "directory-ldaps")]
    pub use super::directory_source_administration as source_administration;
    #[cfg(all(feature = "directory-ldaps", feature = "business-http"))]
    pub use super::directory_source_http as source_http;
    #[cfg(feature = "directory-ldaps")]
    pub use super::directory_source_wire as source_wire;
}

pub mod ecommerce_group {
    #[cfg(feature = "existing-business")]
    pub use super::ecommerce_listing as listing;
    #[cfg(feature = "existing-business")]
    pub use super::ecommerce_route as route;
    #[cfg(feature = "existing-business")]
    pub use super::ecommerce_checkout_commands as wave2;
}

pub mod executive {
    #[cfg(feature = "existing-business")]
    pub use super::executive_connections as connections;
    pub use super::executive_evidence_commands as evidence_wave2;
    #[cfg(feature = "existing-business")]
    pub use super::executive_generation as generation;
    #[cfg(feature = "existing-business")]
    pub use super::executive_generation_worker as generation_worker;
    #[cfg(feature = "existing-business")]
    pub use super::executive_reads as reads;
    #[cfg(feature = "existing-business")]
    pub use super::executive_report_commands as report_commands;
    #[cfg(feature = "existing-business")]
    pub use super::executive_reports as reports;
    #[cfg(feature = "existing-business")]
    pub use super::executive_seams as seams;
}

pub mod field {
    #[cfg(feature = "field-service")]
    pub use super::field_attachment as attachment;
    #[cfg(feature = "field-service")]
    pub use super::field_attachment_bind as attachment_bind;
    #[cfg(feature = "existing-business")]
    pub use super::field_attachment_global_marker as attachment_global_marker;
    #[cfg(feature = "field-service")]
    pub use super::field_attachment_intake as attachment_intake;
    #[cfg(feature = "field-service")]
    pub use super::field_attachment_intake_command as attachment_intake_command;
    #[cfg(feature = "field-service")]
    pub use super::field_attachment_intake_contracts as attachment_intake_contracts;
    #[cfg(feature = "field-service-http")]
    pub use super::field_attachment_intake_http as attachment_intake_http;
    #[cfg(feature = "existing-business")]
    pub use super::field_attachment_link_routing as attachment_link_routing;
    #[cfg(feature = "field-service")]
    pub use super::field_collaboration_command as collaboration_command;
    #[cfg(feature = "field-service")]
    pub use super::field_collaboration_read as collaboration_read;
    #[cfg(feature = "field-service")]
    pub use super::field_dependency_worker as dependency_worker;
    #[cfg(feature = "field-service")]
    pub use super::field_executive_evidence as executive_evidence;
    #[cfg(feature = "field-service")]
    pub use super::field_executive_read as executive_read;
    #[cfg(feature = "files-scan-worker")]
    pub use super::field_files_cleanup_worker as files_cleanup_worker;
    #[cfg(feature = "files-scan-worker")]
    pub use super::field_files_runtime_configuration as files_runtime_configuration;
    #[cfg(feature = "field-service")]
    pub use super::field_finance_history as finance_history;
    #[cfg(feature = "field-service")]
    pub use super::field_inbox_command as inbox_command;
    #[cfg(feature = "field-service")]
    pub use super::field_inbox_read as inbox_read;
    #[cfg(feature = "field-service")]
    pub use super::field_operations_command as operations_command;
    #[cfg(feature = "field-push-worker")]
    pub use super::field_push_worker as push_worker;
    #[cfg(feature = "field-service")]
    pub use super::field_reservation_alerts as reservation_alerts;
    #[cfg(feature = "field-service")]
    pub use super::field_service_detail as service_detail;
    #[cfg(feature = "field-service-http")]
    pub use super::field_service_http as service_http;
    #[cfg(feature = "field-service-http")]
    pub use super::field_service_package_http as service_package_http;
    #[cfg(feature = "field-service")]
    pub use super::field_service_package_settlement as service_package_settlement;
    #[cfg(feature = "field-service")]
    pub use super::field_service_parts as service_parts;
    #[cfg(feature = "field-service")]
    pub use super::field_service_reservation_read as service_reservation_read;
    #[cfg(feature = "field-service-http")]
    pub use super::field_service_reservation_read_http as service_reservation_read_http;
    #[cfg(feature = "field-service")]
    pub use super::field_service_source_record as service_source_record;
    #[cfg(feature = "field-service")]
    pub use super::field_service_workspace as service_workspace;
    #[cfg(feature = "field-service")]
    pub use super::field_support_read as support_read;
    #[cfg(feature = "field-service-http")]
    pub use super::field_upload_http as upload_http;
}

pub mod files_group {
    #[cfg(feature = "existing-business")]
    pub use super::files_link_set as link_set;
    #[cfg(feature = "files-scan-worker")]
    pub use super::files_scan_native as scan_native;
    #[cfg(feature = "files-scan-worker")]
    pub use super::files_scan_worker as scan_worker;
    #[cfg(feature = "field-service")]
    pub use super::files_system_scan as system_scan;
    pub use super::files_owner_commands as wave1b;
}

pub mod graph {
    #[cfg(feature = "existing-business")]
    pub use super::graph_approval as approval;
    #[cfg(feature = "existing-business")]
    pub use super::graph_event as event;
    #[cfg(feature = "existing-business")]
    pub use super::graph_inbox_http as inbox_http;
    #[cfg(feature = "existing-business")]
    pub use super::graph_loop as graph_loop;
    #[cfg(feature = "existing-business")]
    pub use super::graph_monitor as monitor;
    #[cfg(feature = "existing-business")]
    pub use super::graph_outbox as outbox;
    #[cfg(feature = "existing-business")]
    pub use super::graph_publication as publication;
    #[cfg(feature = "existing-business")]
    pub use super::graph_publication_http as publication_http;
    #[cfg(feature = "existing-business")]
    pub use super::graph_reconcile as reconcile;
    #[cfg(feature = "existing-business")]
    pub use super::graph_recovery as recovery;
    #[cfg(feature = "existing-business")]
    pub use super::graph_resume as resume;
    #[cfg(feature = "existing-business")]
    pub use super::graph_subflow as subflow;
    #[cfg(feature = "existing-business")]
    pub use super::graph_wake as wake;
    #[cfg(feature = "existing-business")]
    pub use super::graph_webhook as webhook;
}

pub mod incident {
    #[cfg(feature = "existing-business")]
    pub use super::incident_attachment_sources as attachment_sources;
}

pub mod inventory {
    #[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
    pub use super::inventory_availability_http as availability_http;
    pub use super::inventory_availability_read as availability_read;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_count_commands as count_commands;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_count_http as count_http;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_count_reads as count_reads;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_initial_physical_commands as initial_physical_commands;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_initial_physical_reads as initial_physical_reads;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_landed_cost_commands as landed_cost_commands;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_owner_commands_http as owner_commands_http;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_reorder_commands as reorder_commands;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_reorder_reads as reorder_reads;
    pub use super::inventory_reservation_alerts as reservation_alerts;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_stock_http as stock_http;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_stock_read as stock_read;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_transfer_commands as transfer_commands;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_transit_commands as transit_commands;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::inventory_transit_http as transit_http;
    pub use super::inventory_owner_commands as wave2;
}

pub mod legal_group {
    #[cfg(feature = "legal-document-worker")]
    pub use super::legal_destruction_worker as destruction_worker;
    #[cfg(feature = "legal-document-worker")]
    pub use super::legal_document_bridge as document_bridge;
    #[cfg(feature = "legal-document-worker")]
    pub use super::legal_document_worker as document_worker;
    #[cfg(any(feature = "legal-queue", feature = "legal-pdf-worker", feature = "legal-document-worker"))]
    pub use super::legal_owner_policy as owner_policy;
    #[cfg(all(feature = "private-field-api", feature = "existing-business"))]
    pub use super::legal_page as page;
    #[cfg(feature = "legal-pdf-worker")]
    pub use super::legal_pdf_bridge as pdf_bridge;
    #[cfg(feature = "legal-pdf-worker")]
    pub use super::legal_pdf_worker as pdf_worker;
    #[cfg(feature = "existing-business")]
    pub use super::legal_portal_authority as portal_authority;
    #[cfg(feature = "existing-business")]
    pub use super::legal_portal_preferences as portal_preferences;
    #[cfg(feature = "legal-queue")]
    pub use super::legal_processing_status as processing_status;
    #[cfg(feature = "legal-queue")]
    pub use super::legal_queue_administration as queue_administration;
    #[cfg(feature = "existing-business")]
    pub use super::legal_queue_source as queue_source;
    #[cfg(feature = "existing-business")]
    pub use super::legal_read as read;
    #[cfg(feature = "legal-document-worker")]
    pub use super::legal_runtime_worker as runtime_worker;
    #[cfg(any(feature = "legal-pdf-worker", feature = "legal-document-worker"))]
    pub use super::legal_system_worker as system_worker;
    #[cfg(feature = "legal-document-worker")]
    pub use super::legal_worker_bootstrap as worker_bootstrap;
}

pub mod maintenance_group {
    #[cfg(feature = "existing-business")]
    pub use super::maintenance_asset_purchase_image as asset_purchase_image;
    #[cfg(feature = "existing-business")]
    pub use super::maintenance_create as create;
    #[cfg(feature = "existing-business")]
    pub use super::maintenance_parts as parts;
    #[cfg(feature = "existing-business")]
    pub use super::maintenance_settlement as settlement;
    #[cfg(feature = "existing-business")]
    pub use super::maintenance_transitions as transitions;
}

pub mod manufacturing_group {
    #[cfg(feature = "existing-business")]
    pub use super::manufacturing_initial_stock as initial_stock;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::manufacturing_order_commands as order_commands;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::manufacturing_order_http as order_http;
    #[cfg(any(feature = "private-field-api", all(test, feature = "existing-business")))]
    pub use super::manufacturing_posting_prereq as posting_prereq;
    #[cfg(any(feature = "private-field-api", all(test, feature = "existing-business")))]
    pub use super::manufacturing_posting_setup as posting_setup;
    #[cfg(feature = "existing-business")]
    pub use super::manufacturing_read as read;
    #[cfg(feature = "existing-business")]
    pub use super::manufacturing_owner_writes as wave3;
}

pub mod marketing_group {
    #[cfg(feature = "existing-business")]
    pub use super::marketing_read as read;
    #[cfg(feature = "existing-business")]
    pub use super::marketing_wave2 as wave2;
    #[cfg(feature = "existing-business")]
    pub use super::marketing_owner_commands as wave2_native;
}

pub mod messaging {
    #[cfg(feature = "existing-business")]
    pub use super::messaging_attachment_history as attachment_history;
    #[cfg(feature = "existing-business")]
    pub use super::messaging_attachment_leases as attachment_leases;
}

pub mod native {
    #[cfg(feature = "field-service")]
    pub use super::workspace_preferences as account_preferences;
    #[cfg(feature = "private-field-api")]
    pub use super::holding_route_mounts as lane_mounts;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::session_context as session_context;
    #[cfg(feature = "existing-business")]
    pub use super::work_report as work_report;
    #[cfg(feature = "field-service")]
    pub use super::work_roles as work_roles;
    #[cfg(feature = "field-service-http")]
    pub use super::work_roles_http as work_roles_http;
    #[cfg(feature = "existing-business")]
    pub use super::work_snapshot as work_snapshot;
    #[cfg(feature = "existing-business")]
    pub use super::work_summary as work_summary;
}

pub mod organization {
    #[cfg(feature = "existing-business")]
    pub use super::organization_access as access;
    pub use super::organization_nodes as nodes;
    #[cfg(any(feature = "existing-business", feature = "business-http"))]
    pub use super::organization_nodes_http as nodes_http;
    #[cfg(feature = "existing-business")]
    pub use super::organization_owner_write as owner_write;
    #[cfg(feature = "existing-business")]
    pub use super::organization_position as position;
    #[cfg(feature = "existing-business")]
    pub use super::organization_setup as setup;
}

pub mod pair {
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pair_command_transport as command_transport;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pair_field_masking as field_masking;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pair_handshake as handshake;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pair_inbox_bridge as inbox_bridge;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pair_pms_owner as pms_owner;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pair_pos_inbox as pos_inbox;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pair_pos_submit as pos_submit;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pair_pos_verify as pos_verify;
}

pub mod people {
    #[cfg(feature = "existing-business")]
    pub use super::people_access_data as access_data;
    pub use super::people_commands as commands;
    pub use super::people_evaluation as evaluation;
    pub use super::people_explorer_bindings as explorer_bindings;
    #[cfg(feature = "existing-business")]
    pub use super::people_lifecycle_worker as lifecycle_worker;
    #[cfg(feature = "private-field-api")]
    pub use super::people_mounts as mounts;
    #[cfg(feature = "existing-business")]
    pub use super::people_payroll as payroll;
    pub use super::people_payroll_owner_commands as payroll_axum_wave4;
    pub use super::people_ports as ports;
    #[cfg(feature = "existing-business")]
    pub use super::people_workforce as workforce;
    pub use super::people_workforce_ports as workforce_ports;
}

pub mod platform {
    #[cfg(feature = "existing-business")]
    pub use super::platform_administration as administration;
    pub use super::platform_engineering_verification as administration_wave2;
    #[cfg(feature = "existing-business")]
    pub use super::platform_assignments_active_http as assignments_active_http;
    #[cfg(feature = "existing-business")]
    pub use super::platform_iam as iam;
    #[cfg(feature = "private-field-api")]
    pub use super::platform_layouts_r3 as layouts_r3;
}

pub mod pms_group {
    #[cfg(feature = "existing-business")]
    pub use super::pms_import_http as import_http;
    pub use super::pms_night_audit_guard as night_audit_guard;
    #[cfg(feature = "existing-business")]
    pub use super::pms_owner_write as owner_write;
    pub use super::pms_workspace_facts as workspace_facts;
}

pub mod pos_group {
    #[cfg(feature = "existing-business")]
    pub use super::pos_day_close_http as day_close_http;
    pub use super::pos_effects as effects;
    #[cfg(any(feature = "business-http", feature = "finance-field-write"))]
    pub use super::pos_images as images;
    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub use super::pos_initial_stock as initial_stock;
    #[cfg(feature = "existing-business")]
    pub use super::pos_owner_writes as owner_writes;
    #[cfg(feature = "existing-business")]
    pub use super::pos_stripe as stripe;
    #[cfg(feature = "existing-business")]
    pub use super::pos_stripe_oauth as stripe_oauth;
    pub use super::pos_stripe_worker as stripe_worker;
}

pub mod procurement_group {
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::procurement_request_progress as request_progress;
    pub use super::procurement_owner_commands as wave2;
}

pub mod projects_group {
    #[cfg(feature = "existing-business")]
    pub use super::project_catchall_tasks as catchall_tasks;
    #[cfg(feature = "existing-business")]
    pub use super::project_members as members;
    #[cfg(feature = "existing-business")]
    pub use super::project_read as read;
    #[cfg(feature = "existing-business")]
    pub use super::project_task_creation as task_creation;
    #[cfg(all(feature = "private-field-api", feature = "existing-business"))]
    pub use super::projects_page as page;
}

pub mod quality_group {
    #[cfg(feature = "private-field-api")]
    pub use super::quality_alert_worker as alert_worker;
    #[cfg(feature = "existing-business")]
    pub use super::quality_commands as commands;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::quality_count_notices as count_notices;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::quality_count_origin as count_origin;
    #[cfg(feature = "existing-business")]
    pub use super::quality_work_context_read as work_context_read;
}

pub mod records_group {
    #[cfg(any(feature = "existing-business", feature = "records-command"))]
    pub use super::records_command as command;
    #[cfg(any(feature = "existing-business", feature = "records-command"))]
    pub use super::records_override as records_override;
    #[cfg(any(feature = "existing-business", feature = "records-command"))]
    pub use super::records_request_ai as request_ai;
    pub use super::records_request_ai_provider as request_ai_provider;
    #[cfg(any(feature = "existing-business", feature = "records-command"))]
    pub use super::records_requests_http as requests_http;
    pub use super::records_owner_commands as wave2;
}

pub mod sales_group {
    #[cfg(feature = "existing-business")]
    pub use super::sales_cancellation as cancellation;
    #[cfg(feature = "existing-business")]
    pub use super::sales_followups as followups;
    #[cfg(feature = "existing-business")]
    pub use super::sales_notification_commands as notification_commands;
    #[cfg(feature = "existing-business")]
    pub use super::sales_notification_reconciliation as notification_reconciliation;
    #[cfg(feature = "existing-business")]
    pub use super::sales_notification_worker as notification_worker;
    #[cfg(feature = "private-field-api")]
    pub use super::sales_order_page as order_page;
}

pub mod service {
    #[cfg(feature = "field-service")]
    pub use super::service_company_ownership as company_ownership;
    #[cfg(feature = "field-service")]
    pub use super::service_count_worker as count_worker;
    #[cfg(feature = "field-service")]
    pub use super::service_customer_preparation as customer_preparation;
    #[cfg(feature = "field-service")]
    pub use super::service_initial_physical_stock as initial_physical_stock;
    #[cfg(feature = "field-service")]
    pub use super::service_initial_physical_stock_contracts as initial_physical_stock_contracts;
    #[cfg(feature = "field-service-http")]
    pub use super::service_initial_physical_stock_transport as initial_physical_stock_transport;
    #[cfg(feature = "field-service")]
    pub use super::service_initial_physical_stock_update as initial_physical_stock_update;
    #[cfg(feature = "field-service")]
    pub use super::service_parts_posting_setup as parts_posting_setup;
    #[cfg(feature = "field-service")]
    pub use super::service_parts_prerequisite_setup as parts_prerequisite_setup;
    #[cfg(feature = "field-service")]
    pub use super::service_stock_setup as stock_setup;
}

pub mod staff_task {
    pub use super::staff_task_alert_worker as alert_worker;
    #[cfg(feature = "existing-business")]
    pub use super::staff_task_files_owner_bind as files_owner_bind;
    #[cfg(feature = "existing-business")]
    pub use super::staff_task_files_social_history as files_social_history;
    #[cfg(feature = "existing-business")]
    pub use super::staff_task_record_origin as record_origin;
    #[cfg(feature = "existing-business")]
    pub use super::staff_task_record_project_policy as record_project_policy;
    #[cfg(feature = "existing-business")]
    pub use super::staff_task_record_work_policy as record_work_policy;
    #[cfg(feature = "existing-business")]
    pub use super::staff_task_social_handover as social_handover;
    #[cfg(feature = "existing-business")]
    pub use super::staff_task_social_owner_history as social_owner_history;
    #[cfg(feature = "existing-business")]
    pub use super::staff_task_social_post_authority as social_post_authority;
}

pub mod supplier_bill {
    #[cfg(feature = "existing-business")]
    pub use super::supplier_bill_attachment_history as attachment_history;
    #[cfg(feature = "existing-business")]
    pub use super::supplier_bill_attachment_leases as attachment_leases;
    #[cfg(feature = "existing-business")]
    pub use super::supplier_bill_attachment_sources as attachment_sources;
    #[cfg(feature = "existing-business")]
    pub use super::supplier_bill_workspace_bind as workspace_bind;
}

pub mod support {
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_evidence_command as evidence_command;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_evidence_http as evidence_http;
    #[cfg(feature = "files-scan-worker")]
    pub use super::support_files as files;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_incident_command as incident_command;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_incident_http as incident_http;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_read_http as read_http;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_session_command as session_command;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_session_http as session_http;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_sla_command as sla_command;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_sla_http as sla_http;
    #[cfg(feature = "existing-business")]
    pub use super::support_ticket_attachment_policy as ticket_attachment_policy;
    #[cfg(feature = "existing-business")]
    pub use super::support_ticket_attachment_sources as ticket_attachment_sources;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_ticket_command as ticket_command;
    #[cfg(feature = "existing-business")]
    pub use super::support_ticket_files_bind as ticket_files_bind;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_ticket_http as ticket_http;
    #[cfg(any(feature = "existing-business", feature = "private-field-api"))]
    pub use super::support_ticket_read as ticket_read;
    #[cfg(feature = "existing-business")]
    pub use super::support_ticket_staff_task_origin as ticket_staff_task_origin;
    #[cfg(feature = "existing-business")]
    pub use super::support_workspace as workspace;
}

pub mod talent_group {
    #[cfg(feature = "existing-business")]
    pub use super::talent_attachment_content as attachment_content;
    #[cfg(feature = "existing-business")]
    pub use super::talent_attachment_leases as attachment_leases;
    #[cfg(feature = "existing-business")]
    pub use super::talent_detail_browser as detail_browser;
    #[cfg(feature = "existing-business")]
    pub use super::talent_lifecycle as lifecycle;
}

pub mod workspace {
    #[cfg(feature = "existing-business")]
    pub use super::workspace_event_bridge as event_bridge;
    #[cfg(feature = "existing-business")]
    pub use super::workspace_publication as publication;
    #[cfg(feature = "existing-business")]
    pub use super::workspace_publication_http as publication_http;
    #[cfg(feature = "existing-business")]
    pub use super::workspace_query as query;
    #[cfg(feature = "existing-business")]
    pub use super::workspace_query_http as query_http;
    #[cfg(feature = "existing-business")]
    pub use super::workspace_submission as submission;
    #[cfg(feature = "existing-business")]
    pub use super::workspace_submission_http as submission_http;
    #[cfg(feature = "existing-business")]
    pub use super::workspace_trigger as trigger;
}
