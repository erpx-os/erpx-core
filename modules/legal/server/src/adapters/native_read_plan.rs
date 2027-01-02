//! Native-owned Legal read contracts.
//!
//! The package-obligation statement and the fixed portal/service reads lived in
//! TypeScript. The SQL now lives in this owner's JSON contracts, bound into Rust
//! with `include_str!` and imported by the TypeScript adapter as its native
//! contract source. No statement token remains in TypeScript. The caller still
//! prepares the returned statement on its own open unit, so every read keeps
//! observing uncommitted effects under the same caller transaction and locks as
//! the retired literal.
use crate::adapters::native_r3_legal_portal::domain::BUILT_ROLLOUT_ACTIVE_TEMPLATE;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Allow-listed package-obligation read kind.
pub const RD_PACKAGE_OBLIGATIONS: &str = "legal_package_obligations";

/// Native-owned SQL contract for the retained package-obligation read.
pub const PACKAGE_OBLIGATION_SOURCES_JSON: &str =
    include_str!("package-obligation-plan-sources.json");

/// Exact opening of the retired statement. The caller binds
/// `[companyId, now]` and rejects any other plan.
pub const PACKAGE_OBLIGATION_PREFIX: &str =
    "WITH scope AS(SELECT ?::text company_id,?::bigint now_ms)";

#[derive(serde::Deserialize)]
struct PackageObligationSources {
    sql: String,
}

static PACKAGE_OBLIGATIONS: OnceLock<PackageObligationSources> = OnceLock::new();

fn package_obligations() -> &'static PackageObligationSources {
    PACKAGE_OBLIGATIONS.get_or_init(|| {
        serde_json::from_str(PACKAGE_OBLIGATION_SOURCES_JSON)
            .expect("legal package-obligation SQL contract must be valid JSON")
    })
}

/// Exact owner statement for the package-obligation read.
pub fn package_obligation_plan_sql() -> &'static str {
    &package_obligations().sql
}

/// Native-owned fixed Legal read contract. Each kind is one complete read-only
/// statement; TypeScript selects the kind and executes the statement on the
/// caller's already-open unit.
pub const LEGAL_READ_PLAN_SOURCES_JSON: &str = include_str!("legal-read-plan-sources.json");

/// Allow-listed fixed Legal read kind ids.
pub const LEGAL_RD_PORTAL_DOCUMENT_SUMMARY: &str = "legal_rd_portal_document_summary";
pub const LEGAL_RD_PORTAL_COMMENTS: &str = "legal_rd_portal_comments";
pub const LEGAL_RD_PORTAL_ENVELOPES: &str = "legal_rd_portal_envelopes";
pub const LEGAL_RD_PORTAL_BILLING: &str = "legal_rd_portal_billing";
pub const LEGAL_RD_PORTAL_DOCUMENT: &str = "legal_rd_portal_document";
pub const LEGAL_RD_PORTAL_RECEIPT: &str = "legal_rd_portal_receipt";
pub const LEGAL_RD_PORTAL_ENABLED: &str = "legal_rd_portal_enabled";
pub const LEGAL_RD_PORTAL_ACTIONABLE_ENVELOPE: &str = "legal_rd_portal_actionable_envelope";
pub const LEGAL_RD_PORTAL_UPLOAD_RECEIPT: &str = "legal_rd_portal_upload_receipt";
pub const LEGAL_RD_PORTAL_ITEM: &str = "legal_rd_portal_item";
pub const LEGAL_RD_PORTAL_RETENTION_FROZEN: &str = "legal_rd_portal_retention_frozen";
pub const LEGAL_RD_SERVICE_DOCUMENTS: &str = "legal_rd_service_documents";
pub const LEGAL_RD_SERVICE_EVENTS: &str = "legal_rd_service_events";
pub const LEGAL_RD_SERVICE_MEMBERS: &str = "legal_rd_service_members";
pub const LEGAL_RD_SERVICE_COMMENTS: &str = "legal_rd_service_comments";
pub const LEGAL_RD_SERVICE_ENVELOPES: &str = "legal_rd_service_envelopes";
pub const LEGAL_RD_SERVICE_SIGNERS: &str = "legal_rd_service_signers";
pub const LEGAL_RD_SERVICE_SHARES: &str = "legal_rd_service_shares";
pub const LEGAL_RD_LAW_INSPECTION_OCR: &str = "legal_rd_law_inspection_ocr";
pub const LEGAL_RD_LAW_SOURCE_ACTIVE: &str = "legal_rd_law_source_active";
pub const LEGAL_RD_LAW_SOURCE_CHECK_PENDING: &str = "legal_rd_law_source_check_pending";
pub const LEGAL_RD_LAW_REVISION_APPROVED: &str = "legal_rd_law_revision_approved";
pub const LEGAL_RD_LAW_APPLICABILITY_POINT: &str = "legal_rd_law_applicability_point";
pub const LEGAL_RD_OPS_DOCUMENTS: &str = "legal_rd_ops_documents";
pub const LEGAL_RD_OPS_EVENTS: &str = "legal_rd_ops_events";
pub const LEGAL_RD_OPS_ACCESSES: &str = "legal_rd_ops_accesses";
pub const LEGAL_RD_OPS_RETENTION: &str = "legal_rd_ops_retention";
pub const LEGAL_RD_NEXT_DOCUMENT_VERSION: &str = "legal_rd_next_document_version";
pub const LEGAL_RD_APPROVED_VERSION: &str = "legal_rd_approved_version";
pub const LEGAL_RD_DOCUMENT: &str = "legal_rd_document";
pub const LEGAL_RD_DOCUMENT_DISPOSED: &str = "legal_rd_document_disposed";
pub const LEGAL_RD_DOCUMENT_DESTROYING: &str = "legal_rd_document_destroying";
pub const LEGAL_RD_ITEM_IMAGE: &str = "legal_rd_item_image";
pub const LEGAL_RD_SETTINGS_ENABLED: &str = "legal_rd_settings_enabled";
pub const LEGAL_RD_MANAGER_AVAILABLE: &str = "legal_rd_manager_available";
pub const LEGAL_RD_DESTRUCTION_DOCUMENTS: &str = "legal_rd_destruction_documents";
pub const LEGAL_RD_DESTRUCTION_UPLOADS: &str = "legal_rd_destruction_uploads";
pub const LEGAL_RD_DESTRUCTION_DOCUMENT_CURRENT: &str = "legal_rd_destruction_document_current";
pub const LEGAL_RD_DESTRUCTION_UPLOAD_CURRENT: &str = "legal_rd_destruction_upload_current";
pub const LEGAL_RD_PORTAL_SNAPSHOT_IMAGE_OPEN: &str = "legal_rd_portal_snapshot_image_open";
pub const LEGAL_RD_PORTAL_SNAPSHOT_IMAGE_ENFORCED: &str = "legal_rd_portal_snapshot_image_enforced";
pub const LEGAL_RD_PORTAL_SHARE_SOURCE: &str = "legal_rd_portal_share_source";
pub const LEGAL_RD_PORTAL_RECEIPT_OWNER: &str = "legal_rd_portal_receipt_owner";
pub const LEGAL_RD_PORTAL_RELEASE_PROBE: &str = "legal_rd_portal_release_probe";
pub const LEGAL_RD_FEATURE_COUNT_CASE_EVENTS: &str = "legal_rd_feature_count_case_events";
pub const LEGAL_RD_FEATURE_LIST_CASE_EVENTS: &str = "legal_rd_feature_list_case_events";
pub const LEGAL_RD_FEATURE_ROW_CASE_EVENTS: &str = "legal_rd_feature_row_case_events";
pub const LEGAL_RD_FEATURE_OWNER_CASE_EVENTS: &str = "legal_rd_feature_owner_case_events";
pub const LEGAL_RD_FEATURE_COUNT_COMPLIANCE_ACTIONS: &str =
    "legal_rd_feature_count_compliance_actions";
pub const LEGAL_RD_FEATURE_LIST_COMPLIANCE_ACTIONS: &str =
    "legal_rd_feature_list_compliance_actions";
pub const LEGAL_RD_FEATURE_ROW_COMPLIANCE_ACTIONS: &str = "legal_rd_feature_row_compliance_actions";
pub const LEGAL_RD_FEATURE_OWNER_COMPLIANCE_ACTIONS: &str =
    "legal_rd_feature_owner_compliance_actions";
pub const LEGAL_RD_FEATURE_COUNT_PRIVACY_CASES: &str = "legal_rd_feature_count_privacy_cases";
pub const LEGAL_RD_FEATURE_LIST_PRIVACY_CASES: &str = "legal_rd_feature_list_privacy_cases";
pub const LEGAL_RD_FEATURE_ROW_PRIVACY_CASES: &str = "legal_rd_feature_row_privacy_cases";
pub const LEGAL_RD_FEATURE_OWNER_PRIVACY_CASES: &str = "legal_rd_feature_owner_privacy_cases";
pub const LEGAL_RD_FEATURE_COUNT_CORPORATE_ACTIONS: &str =
    "legal_rd_feature_count_corporate_actions";
pub const LEGAL_RD_FEATURE_LIST_CORPORATE_ACTIONS: &str = "legal_rd_feature_list_corporate_actions";
pub const LEGAL_RD_FEATURE_ROW_CORPORATE_ACTIONS: &str = "legal_rd_feature_row_corporate_actions";
pub const LEGAL_RD_FEATURE_OWNER_CORPORATE_ACTIONS: &str =
    "legal_rd_feature_owner_corporate_actions";
pub const LEGAL_RD_FEATURE_COUNT_IP_ACTIONS: &str = "legal_rd_feature_count_ip_actions";
pub const LEGAL_RD_FEATURE_LIST_IP_ACTIONS: &str = "legal_rd_feature_list_ip_actions";
pub const LEGAL_RD_FEATURE_ROW_IP_ACTIONS: &str = "legal_rd_feature_row_ip_actions";
pub const LEGAL_RD_FEATURE_OWNER_IP_ACTIONS: &str = "legal_rd_feature_owner_ip_actions";
pub const LEGAL_RD_FEATURE_COUNT_COUNSEL_ENTRIES: &str = "legal_rd_feature_count_counsel_entries";
pub const LEGAL_RD_FEATURE_LIST_COUNSEL_ENTRIES: &str = "legal_rd_feature_list_counsel_entries";
pub const LEGAL_RD_FEATURE_ROW_COUNSEL_ENTRIES: &str = "legal_rd_feature_row_counsel_entries";
pub const LEGAL_RD_FEATURE_OWNER_COUNSEL_ENTRIES: &str = "legal_rd_feature_owner_counsel_entries";
pub const LEGAL_RD_FEATURE_COUNT_OBLIGATION_SCHEDULE: &str =
    "legal_rd_feature_count_obligation_schedule";
pub const LEGAL_RD_FEATURE_LIST_OBLIGATION_SCHEDULE: &str =
    "legal_rd_feature_list_obligation_schedule";
pub const LEGAL_RD_FEATURE_ROW_OBLIGATION_SCHEDULE: &str =
    "legal_rd_feature_row_obligation_schedule";
pub const LEGAL_RD_FEATURE_OWNER_OBLIGATION_SCHEDULE: &str =
    "legal_rd_feature_owner_obligation_schedule";
pub const LEGAL_RD_FEATURE_COUNT_CUSTODY_EVENTS: &str = "legal_rd_feature_count_custody_events";
pub const LEGAL_RD_FEATURE_LIST_CUSTODY_EVENTS: &str = "legal_rd_feature_list_custody_events";
pub const LEGAL_RD_FEATURE_ROW_CUSTODY_EVENTS: &str = "legal_rd_feature_row_custody_events";
pub const LEGAL_RD_FEATURE_OWNER_CUSTODY_EVENTS: &str = "legal_rd_feature_owner_custody_events";
pub const LEGAL_RD_FEATURE_COUNT_POLICY_ACKNOWLEDGEMENTS: &str =
    "legal_rd_feature_count_policy_acknowledgements";
pub const LEGAL_RD_FEATURE_LIST_POLICY_ACKNOWLEDGEMENTS: &str =
    "legal_rd_feature_list_policy_acknowledgements";
pub const LEGAL_RD_FEATURE_ROW_POLICY_ACKNOWLEDGEMENTS: &str =
    "legal_rd_feature_row_policy_acknowledgements";
pub const LEGAL_RD_FEATURE_OWNER_POLICY_ACKNOWLEDGEMENTS: &str =
    "legal_rd_feature_owner_policy_acknowledgements";
pub const LEGAL_RD_FEATURE_COUNT_INTAKE_QUESTIONS: &str = "legal_rd_feature_count_intake_questions";
pub const LEGAL_RD_FEATURE_LIST_INTAKE_QUESTIONS: &str = "legal_rd_feature_list_intake_questions";
pub const LEGAL_RD_FEATURE_ROW_INTAKE_QUESTIONS: &str = "legal_rd_feature_row_intake_questions";
pub const LEGAL_RD_FEATURE_OWNER_INTAKE_QUESTIONS: &str = "legal_rd_feature_owner_intake_questions";
pub const LEGAL_RD_RETENTION_SAME_PERSON: &str = "legal_rd_retention_same_person";
pub const LEGAL_RD_RETENTION_AUTHORIZATION: &str = "legal_rd_retention_authorization";
pub const LEGAL_RD_RETENTION_HOLD_ACTIVE: &str = "legal_rd_retention_hold_active";
pub const LEGAL_RD_SERVICE_SUBMISSIONS: &str = "legal_rd_service_submissions";
pub const LEGAL_RD_MEMBER_EDIT_POINT: &str = "legal_rd_member_edit_point";
pub const LEGAL_RD_ELIGIBLE_PROBE: &str = "legal_rd_eligible_probe";
pub const LEGAL_RD_OPS_ENVELOPES: &str = "legal_rd_ops_envelopes";
pub const LEGAL_RD_OPS_FEATURE_HISTORY: &str = "legal_rd_ops_feature_history";
pub const LEGAL_RD_OPS_PROPOSED_AI: &str = "legal_rd_ops_proposed_ai";
pub const LEGAL_RD_DOCUMENT_SUBMISSION: &str = "legal_rd_document_submission";
pub const LEGAL_RD_COMMAND_RECEIPT: &str = "legal_rd_command_receipt";
pub const LEGAL_RD_LAW_REVIEW: &str = "legal_rd_law_review";
pub const LEGAL_RD_LAW_TEXT_REVIEW: &str = "legal_rd_law_text_review";
pub const LEGAL_RD_RETENTION_POLICY: &str = "legal_rd_retention_policy";
pub const LEGAL_RD_RETENTION_POLICY_APPROVED: &str = "legal_rd_retention_policy_approved";
pub const LEGAL_RD_RETENTION_ASSIGNMENT_ELIGIBLE: &str = "legal_rd_retention_assignment_eligible";
pub const LEGAL_RD_RETENTION_DESTRUCTION: &str = "legal_rd_retention_destruction";
pub const LEGAL_RD_SIGNING_ENVELOPE: &str = "legal_rd_signing_envelope";
pub const LEGAL_RD_DESTRUCTION_ASSIGNMENT_ELIGIBLE: &str =
    "legal_rd_destruction_assignment_eligible";
pub const LEGAL_RD_LAW_SOURCE: &str = "legal_rd_law_source";
pub const LEGAL_RD_LAW_SOURCE_CHECK_UNCHANGED: &str = "legal_rd_law_source_check_unchanged";
pub const LEGAL_RD_RUNTIME_PRESERVATION: &str = "legal_rd_runtime_preservation";
pub const LEGAL_RD_RUNTIME_MINIO_PRESERVATION: &str = "legal_rd_runtime_minio_preservation";
pub const LEGAL_RD_SETTINGS_AI_ENABLED: &str = "legal_rd_settings_ai_enabled";
pub const LEGAL_RD_SETTINGS_ENABLED_AI: &str = "legal_rd_settings_enabled_ai";
pub const LEGAL_RD_FACT_REQUEST: &str = "legal_rd_fact_request";
pub const LEGAL_RD_FACT_MATTER: &str = "legal_rd_fact_matter";
pub const LEGAL_RD_FACT_CONTRACT: &str = "legal_rd_fact_contract";
pub const LEGAL_RD_FACT_OBLIGATION: &str = "legal_rd_fact_obligation";
pub const LEGAL_RD_FACT_COMPLIANCE: &str = "legal_rd_fact_compliance";
pub const LEGAL_RD_FACT_LICENSE: &str = "legal_rd_fact_license";
pub const LEGAL_RD_FACT_CORPORATE: &str = "legal_rd_fact_corporate";
pub const LEGAL_RD_FACT_IP: &str = "legal_rd_fact_ip";
pub const LEGAL_RD_FACT_PRIVACY: &str = "legal_rd_fact_privacy";
pub const LEGAL_RD_FACT_COUNSEL: &str = "legal_rd_fact_counsel";
pub const LEGAL_RD_FACT_TEMPLATE: &str = "legal_rd_fact_template";
pub const LEGAL_RD_FACT_RULE: &str = "legal_rd_fact_rule";
pub const LEGAL_RD_CONFIGURATION_SETTINGS: &str = "legal_rd_configuration_settings";
pub const LEGAL_RD_CONFIGURATION_INTAKE_FORM: &str = "legal_rd_configuration_intake_form";
pub const LEGAL_RD_CONFIGURATION_RETENTION_POLICY: &str = "legal_rd_configuration_retention_policy";
pub const LEGAL_RD_MEMBER_PRESENT: &str = "legal_rd_member_present";
pub const LEGAL_RD_DOCUMENT_ITEM_PAIR: &str = "legal_rd_document_item_pair";
pub const LEGAL_RD_COUNSEL_CONFLICT: &str = "legal_rd_counsel_conflict";
pub const LEGAL_RD_COUNSEL_FEES: &str = "legal_rd_counsel_fees";
pub const LEGAL_RD_INTAKE_FORM: &str = "legal_rd_intake_form";
pub const LEGAL_RD_INTAKE_FORM_APPROVED: &str = "legal_rd_intake_form_approved";
pub const LEGAL_RD_AUTHORITY: &str = "legal_rd_authority";
pub const LEGAL_RD_ITEM_KIND: &str = "legal_rd_item_kind";
pub const LEGAL_RD_SETTINGS_ENABLED_FLAG: &str = "legal_rd_settings_enabled_flag";
pub const LEGAL_RD_RETENTION_EXECUTION_SOURCE: &str = "legal_rd_retention_execution_source";
pub const LEGAL_RD_DESTRUCTION_DRAIN: &str = "legal_rd_destruction_drain";
pub const LEGAL_RD_EVIDENCE_ATTACHMENT_LINK: &str = "legal_rd_evidence_attachment_link";
pub const LEGAL_RD_PORTAL_ACCESS_AUDIT: &str = "legal_rd_portal_access_audit";
pub const LEGAL_RD_ATTACHMENT_FILE_PRESERVATIONS: &str = "legal_rd_attachment_file_preservations";
pub const LEGAL_RD_BACKFILL_ATTACHMENT_DOCUMENTS: &str = "legal_rd_backfill_attachment_documents";
pub const LEGAL_RD_BACKFILL_ATTACHMENT_EXTERNAL: &str = "legal_rd_backfill_attachment_external";
pub const LEGAL_RD_QUEUED_JOB_AI: &str = "legal_rd_queued_job_ai";
pub const LEGAL_RD_QUEUED_JOB_PROCESSING: &str = "legal_rd_queued_job_processing";
pub const LEGAL_RD_QUEUED_PROCESSING_SOURCE_GUARD: &str = "legal_rd_queued_processing_source_guard";
pub const LEGAL_RD_RUNTIME_CAPABILITY: &str = "legal_rd_runtime_capability";
pub const LEGAL_RD_RUNTIME_CAPABILITY_AI: &str = "legal_rd_runtime_capability_ai";
pub const LEGAL_RD_RUNTIME_HEALTH: &str = "legal_rd_runtime_health";
pub const LEGAL_RD_VISIBLE_ITEM: &str = "legal_rd_visible_item";
pub const LEGAL_RD_VISIBLE_ITEM_REQUEST: &str = "legal_rd_visible_item_request";
pub const LEGAL_RD_PORTAL_SHARE_OPEN: &str = "legal_rd_portal_share_open";
pub const LEGAL_RD_PORTAL_SHARE_ENFORCED: &str = "legal_rd_portal_share_enforced";
pub const LEGAL_RD_PORTAL_SHARES_OPEN: &str = "legal_rd_portal_shares_open";
pub const LEGAL_RD_PORTAL_SHARES_ENFORCED: &str = "legal_rd_portal_shares_enforced";
pub const LEGAL_RD_ATTACHMENT_PURCHASE_SOURCE: &str = "legal_rd_attachment_purchase_source";
pub const LEGAL_RD_CANONICAL_ATTACHMENT_IMAGE: &str = "legal_rd_canonical_attachment_image";
pub const LEGAL_RD_CANONICAL_CURRENT_SCOPE_BASE: &str = "legal_rd_canonical_current_scope_base";
pub const LEGAL_RD_CANONICAL_CURRENT_SCOPE_AUTH: &str = "legal_rd_canonical_current_scope_auth";
pub const LEGAL_RD_CANONICAL_CURRENT_SCOPE_HR: &str = "legal_rd_canonical_current_scope_hr";
pub const LEGAL_RD_CANONICAL_CURRENT_SCOPE_BOTH: &str = "legal_rd_canonical_current_scope_both";
pub const LEGAL_RD_INVITATION_SHARE: &str = "legal_rd_invitation_share";
pub const LEGAL_RD_INVITATION_SHARE_ENFORCED: &str = "legal_rd_invitation_share_enforced";
pub const LEGAL_RD_SERVICE_ITEMS_N_OPEN: &str = "legal_rd_service_items_n_open";
pub const LEGAL_RD_SERVICE_ITEMS_N_ENF: &str = "legal_rd_service_items_n_enf";
pub const LEGAL_RD_SERVICE_TOTAL_N_OPEN: &str = "legal_rd_service_total_n_open";
pub const LEGAL_RD_SERVICE_TOTAL_N_ENF: &str = "legal_rd_service_total_n_enf";
pub const LEGAL_RD_SERVICE_COUNTS_N_OPEN: &str = "legal_rd_service_counts_n_open";
pub const LEGAL_RD_SERVICE_COUNTS_N_ENF: &str = "legal_rd_service_counts_n_enf";
pub const LEGAL_RD_SERVICE_HOLDS_N: &str = "legal_rd_service_holds_n";
pub const LEGAL_RD_SERVICE_LINKS_N: &str = "legal_rd_service_links_n";
pub const LEGAL_RD_SERVICE_ITEMS_R_OPEN: &str = "legal_rd_service_items_r_open";
pub const LEGAL_RD_SERVICE_ITEMS_R_ENF: &str = "legal_rd_service_items_r_enf";
pub const LEGAL_RD_SERVICE_TOTAL_R_OPEN: &str = "legal_rd_service_total_r_open";
pub const LEGAL_RD_SERVICE_TOTAL_R_ENF: &str = "legal_rd_service_total_r_enf";
pub const LEGAL_RD_SERVICE_COUNTS_R_OPEN: &str = "legal_rd_service_counts_r_open";
pub const LEGAL_RD_SERVICE_COUNTS_R_ENF: &str = "legal_rd_service_counts_r_enf";
pub const LEGAL_RD_SERVICE_HOLDS_R: &str = "legal_rd_service_holds_r";
pub const LEGAL_RD_SERVICE_LINKS_R: &str = "legal_rd_service_links_r";
pub const LEGAL_RD_OPS_HOLD_PREVIEW_N_OPEN: &str = "legal_rd_ops_hold_preview_n_open";
pub const LEGAL_RD_OPS_HOLD_PREVIEW_N_ENF: &str = "legal_rd_ops_hold_preview_n_enf";
pub const LEGAL_RD_OPS_HOLD_PREVIEW_R_OPEN: &str = "legal_rd_ops_hold_preview_r_open";
pub const LEGAL_RD_OPS_HOLD_PREVIEW_R_ENF: &str = "legal_rd_ops_hold_preview_r_enf";
pub const LEGAL_RD_EVIDENCE_DOCUMENT_AVAILABLE: &str = "legal_rd_evidence_document_available";
pub const LEGAL_RD_OPS_SIGNER_ACCESS: &str = "legal_rd_ops_signer_access";
pub const LEGAL_RD_PURCHASE_RELEASED_ITEM: &str = "legal_rd_purchase_released_item";
pub const LEGAL_RD_PURCHASE_RELEASED_ITEM_HOLDING_MANAGER: &str =
    "legal_rd_purchase_released_item_holding_manager";
pub const LEGAL_RD_PURCHASE_AUTHORITY_AI: &str = "legal_rd_purchase_authority_ai";
pub const LEGAL_RD_PURCHASE_AUTHORITY_APPROVE: &str = "legal_rd_purchase_authority_approve";
pub const LEGAL_RD_PURCHASE_AUTHORITY_CREATE: &str = "legal_rd_purchase_authority_create";
pub const LEGAL_RD_PURCHASE_AUTHORITY_DESTROY: &str = "legal_rd_purchase_authority_destroy";
pub const LEGAL_RD_PURCHASE_AUTHORITY_EDIT: &str = "legal_rd_purchase_authority_edit";
pub const LEGAL_RD_PURCHASE_AUTHORITY_HOLD: &str = "legal_rd_purchase_authority_hold";
pub const LEGAL_RD_PURCHASE_AUTHORITY_HOLD_RELEASE: &str =
    "legal_rd_purchase_authority_hold_release";
pub const LEGAL_RD_PURCHASE_AUTHORITY_MANAGE: &str = "legal_rd_purchase_authority_manage";
pub const LEGAL_RD_PURCHASE_AUTHORITY_READ: &str = "legal_rd_purchase_authority_read";
pub const LEGAL_RD_PURCHASE_AUTHORITY_REVIEW: &str = "legal_rd_purchase_authority_review";
pub const LEGAL_RD_PURCHASE_AUTHORITY_SHARE: &str = "legal_rd_purchase_authority_share";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_REQUEST: &str =
    "legal_rd_purchase_source_witness_request";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_MATTER: &str = "legal_rd_purchase_source_witness_matter";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_CONTRACT: &str =
    "legal_rd_purchase_source_witness_contract";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_OBLIGATION: &str =
    "legal_rd_purchase_source_witness_obligation";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_COMPLIANCE: &str =
    "legal_rd_purchase_source_witness_compliance";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_LICENSE: &str =
    "legal_rd_purchase_source_witness_license";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_CORPORATE: &str =
    "legal_rd_purchase_source_witness_corporate";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_IP: &str = "legal_rd_purchase_source_witness_ip";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_PRIVACY: &str =
    "legal_rd_purchase_source_witness_privacy";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_COUNSEL: &str =
    "legal_rd_purchase_source_witness_counsel";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_TEMPLATE: &str =
    "legal_rd_purchase_source_witness_template";
pub const LEGAL_RD_PURCHASE_SOURCE_WITNESS_RULE: &str = "legal_rd_purchase_source_witness_rule";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_N_OPEN: &str = "legal_rd_integrations_records_n_open";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_N_ENF: &str = "legal_rd_integrations_records_n_enf";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_N_MGR: &str = "legal_rd_integrations_records_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_R_OPEN: &str = "legal_rd_integrations_records_r_open";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_R_ENF: &str = "legal_rd_integrations_records_r_enf";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_R_MGR: &str = "legal_rd_integrations_records_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_N_OPEN: &str = "legal_rd_integrations_approvals_n_open";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENF: &str = "legal_rd_integrations_approvals_n_enf";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_N_MGR: &str = "legal_rd_integrations_approvals_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_R_OPEN: &str = "legal_rd_integrations_approvals_r_open";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENF: &str = "legal_rd_integrations_approvals_r_enf";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_R_MGR: &str = "legal_rd_integrations_approvals_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_N_OPEN: &str = "legal_rd_integrations_calendar_n_open";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENF: &str = "legal_rd_integrations_calendar_n_enf";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_N_MGR: &str = "legal_rd_integrations_calendar_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_R_OPEN: &str = "legal_rd_integrations_calendar_r_open";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENF: &str = "legal_rd_integrations_calendar_r_enf";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_R_MGR: &str = "legal_rd_integrations_calendar_r_mgr";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN: &str =
    "legal_rd_evidence_obligation_search_n_open";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_Q: &str =
    "legal_rd_evidence_obligation_search_n_open_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_C: &str =
    "legal_rd_evidence_obligation_search_n_open_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_QC: &str =
    "legal_rd_evidence_obligation_search_n_open_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF: &str =
    "legal_rd_evidence_obligation_search_n_enf";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_Q: &str =
    "legal_rd_evidence_obligation_search_n_enf_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_C: &str =
    "legal_rd_evidence_obligation_search_n_enf_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_QC: &str =
    "legal_rd_evidence_obligation_search_n_enf_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR: &str =
    "legal_rd_evidence_obligation_search_n_mgr";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_Q: &str =
    "legal_rd_evidence_obligation_search_n_mgr_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_C: &str =
    "legal_rd_evidence_obligation_search_n_mgr_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_QC: &str =
    "legal_rd_evidence_obligation_search_n_mgr_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN: &str =
    "legal_rd_evidence_obligation_search_r_open";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_Q: &str =
    "legal_rd_evidence_obligation_search_r_open_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_C: &str =
    "legal_rd_evidence_obligation_search_r_open_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_QC: &str =
    "legal_rd_evidence_obligation_search_r_open_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF: &str =
    "legal_rd_evidence_obligation_search_r_enf";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_Q: &str =
    "legal_rd_evidence_obligation_search_r_enf_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_C: &str =
    "legal_rd_evidence_obligation_search_r_enf_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_QC: &str =
    "legal_rd_evidence_obligation_search_r_enf_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR: &str =
    "legal_rd_evidence_obligation_search_r_mgr";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_Q: &str =
    "legal_rd_evidence_obligation_search_r_mgr_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_C: &str =
    "legal_rd_evidence_obligation_search_r_mgr_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_QC: &str =
    "legal_rd_evidence_obligation_search_r_mgr_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_OPEN: &str =
    "legal_rd_evidence_obligation_point_n_open";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENF: &str =
    "legal_rd_evidence_obligation_point_n_enf";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_MGR: &str =
    "legal_rd_evidence_obligation_point_n_mgr";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_OPEN: &str =
    "legal_rd_evidence_obligation_point_r_open";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENF: &str =
    "legal_rd_evidence_obligation_point_r_enf";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_MGR: &str =
    "legal_rd_evidence_obligation_point_r_mgr";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN: &str = "legal_rd_evidence_hold_search_n_open";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_Q: &str = "legal_rd_evidence_hold_search_n_open_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_C: &str = "legal_rd_evidence_hold_search_n_open_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_QC: &str = "legal_rd_evidence_hold_search_n_open_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF: &str = "legal_rd_evidence_hold_search_n_enf";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_Q: &str = "legal_rd_evidence_hold_search_n_enf_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_C: &str = "legal_rd_evidence_hold_search_n_enf_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_QC: &str = "legal_rd_evidence_hold_search_n_enf_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR: &str = "legal_rd_evidence_hold_search_n_mgr";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_Q: &str = "legal_rd_evidence_hold_search_n_mgr_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_C: &str = "legal_rd_evidence_hold_search_n_mgr_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_QC: &str = "legal_rd_evidence_hold_search_n_mgr_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN: &str = "legal_rd_evidence_hold_search_r_open";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_Q: &str = "legal_rd_evidence_hold_search_r_open_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_C: &str = "legal_rd_evidence_hold_search_r_open_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_QC: &str = "legal_rd_evidence_hold_search_r_open_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF: &str = "legal_rd_evidence_hold_search_r_enf";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_Q: &str = "legal_rd_evidence_hold_search_r_enf_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_C: &str = "legal_rd_evidence_hold_search_r_enf_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_QC: &str = "legal_rd_evidence_hold_search_r_enf_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR: &str = "legal_rd_evidence_hold_search_r_mgr";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_Q: &str = "legal_rd_evidence_hold_search_r_mgr_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_C: &str = "legal_rd_evidence_hold_search_r_mgr_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_QC: &str = "legal_rd_evidence_hold_search_r_mgr_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_N_OPEN: &str = "legal_rd_evidence_hold_point_n_open";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENF: &str = "legal_rd_evidence_hold_point_n_enf";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_N_MGR: &str = "legal_rd_evidence_hold_point_n_mgr";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_R_OPEN: &str = "legal_rd_evidence_hold_point_r_open";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENF: &str = "legal_rd_evidence_hold_point_r_enf";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_R_MGR: &str = "legal_rd_evidence_hold_point_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_OPEN: &str =
    "legal_rd_integrations_tasks_case_event_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_OPEN: &str =
    "legal_rd_integrations_tasks_case_event_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_OPEN: &str =
    "legal_rd_integrations_tasks_compliance_action_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_OPEN: &str =
    "legal_rd_integrations_tasks_compliance_action_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_OPEN: &str =
    "legal_rd_integrations_tasks_privacy_case_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_OPEN: &str =
    "legal_rd_integrations_tasks_privacy_case_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_OPEN: &str =
    "legal_rd_integrations_tasks_corporate_action_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_OPEN: &str =
    "legal_rd_integrations_tasks_corporate_action_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_OPEN: &str =
    "legal_rd_integrations_tasks_ip_action_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_OPEN: &str =
    "legal_rd_integrations_tasks_ip_action_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_OPEN: &str =
    "legal_rd_integrations_tasks_counsel_entry_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_OPEN: &str =
    "legal_rd_integrations_tasks_counsel_entry_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_OPEN: &str =
    "legal_rd_integrations_tasks_schedule_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_OPEN: &str =
    "legal_rd_integrations_tasks_schedule_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_OPEN: &str =
    "legal_rd_integrations_tasks_custody_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_OPEN: &str =
    "legal_rd_integrations_tasks_custody_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_OPEN: &str =
    "legal_rd_integrations_tasks_policy_ack_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_OPEN: &str =
    "legal_rd_integrations_tasks_policy_ack_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_OPEN: &str =
    "legal_rd_integrations_tasks_intake_n_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_OPEN: &str =
    "legal_rd_integrations_tasks_intake_r_open";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENF: &str =
    "legal_rd_integrations_tasks_case_event_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENF: &str =
    "legal_rd_integrations_tasks_case_event_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENF: &str =
    "legal_rd_integrations_tasks_compliance_action_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENF: &str =
    "legal_rd_integrations_tasks_compliance_action_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENF: &str =
    "legal_rd_integrations_tasks_privacy_case_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENF: &str =
    "legal_rd_integrations_tasks_privacy_case_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENF: &str =
    "legal_rd_integrations_tasks_corporate_action_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENF: &str =
    "legal_rd_integrations_tasks_corporate_action_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENF: &str =
    "legal_rd_integrations_tasks_ip_action_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENF: &str =
    "legal_rd_integrations_tasks_ip_action_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENF: &str =
    "legal_rd_integrations_tasks_counsel_entry_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENF: &str =
    "legal_rd_integrations_tasks_counsel_entry_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENF: &str =
    "legal_rd_integrations_tasks_schedule_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENF: &str =
    "legal_rd_integrations_tasks_schedule_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENF: &str =
    "legal_rd_integrations_tasks_custody_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENF: &str =
    "legal_rd_integrations_tasks_custody_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENF: &str =
    "legal_rd_integrations_tasks_policy_ack_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENF: &str =
    "legal_rd_integrations_tasks_policy_ack_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENF: &str =
    "legal_rd_integrations_tasks_intake_n_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENF: &str =
    "legal_rd_integrations_tasks_intake_r_enf";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_MGR: &str =
    "legal_rd_integrations_tasks_case_event_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_MGR: &str =
    "legal_rd_integrations_tasks_case_event_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_MGR: &str =
    "legal_rd_integrations_tasks_compliance_action_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_MGR: &str =
    "legal_rd_integrations_tasks_compliance_action_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_MGR: &str =
    "legal_rd_integrations_tasks_privacy_case_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_MGR: &str =
    "legal_rd_integrations_tasks_privacy_case_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_MGR: &str =
    "legal_rd_integrations_tasks_corporate_action_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_MGR: &str =
    "legal_rd_integrations_tasks_corporate_action_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_MGR: &str =
    "legal_rd_integrations_tasks_ip_action_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_MGR: &str =
    "legal_rd_integrations_tasks_ip_action_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_MGR: &str =
    "legal_rd_integrations_tasks_counsel_entry_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_MGR: &str =
    "legal_rd_integrations_tasks_counsel_entry_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_MGR: &str =
    "legal_rd_integrations_tasks_schedule_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_MGR: &str =
    "legal_rd_integrations_tasks_schedule_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_MGR: &str =
    "legal_rd_integrations_tasks_custody_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_MGR: &str =
    "legal_rd_integrations_tasks_custody_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_MGR: &str =
    "legal_rd_integrations_tasks_policy_ack_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_MGR: &str =
    "legal_rd_integrations_tasks_policy_ack_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_MGR: &str =
    "legal_rd_integrations_tasks_intake_n_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_MGR: &str =
    "legal_rd_integrations_tasks_intake_r_mgr";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_case_event_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_case_event_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_compliance_action_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_compliance_action_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_privacy_case_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_privacy_case_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_corporate_action_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_corporate_action_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_ip_action_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_ip_action_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_counsel_entry_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_counsel_entry_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_schedule_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_schedule_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_custody_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_custody_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_policy_ack_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_policy_ack_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENF_PROD: &str =
    "legal_rd_integrations_tasks_intake_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENF_PROD: &str =
    "legal_rd_integrations_tasks_intake_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_case_event_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_case_event_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_compliance_action_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_compliance_action_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_privacy_case_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_privacy_case_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_corporate_action_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_corporate_action_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_ip_action_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_ip_action_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_counsel_entry_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_counsel_entry_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_schedule_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_schedule_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_custody_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_custody_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_policy_ack_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_policy_ack_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_MGR_PROD: &str =
    "legal_rd_integrations_tasks_intake_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_MGR_PROD: &str =
    "legal_rd_integrations_tasks_intake_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG: &str = "legal_rd_integrations_records_n_eng";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_R_ENG: &str = "legal_rd_integrations_records_r_eng";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENG: &str = "legal_rd_integrations_approvals_n_eng";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENG: &str = "legal_rd_integrations_approvals_r_eng";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENG: &str = "legal_rd_integrations_calendar_n_eng";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENG: &str = "legal_rd_integrations_calendar_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENG: &str =
    "legal_rd_integrations_tasks_case_event_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENG: &str =
    "legal_rd_integrations_tasks_case_event_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENG: &str =
    "legal_rd_integrations_tasks_compliance_action_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENG: &str =
    "legal_rd_integrations_tasks_compliance_action_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENG: &str =
    "legal_rd_integrations_tasks_privacy_case_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENG: &str =
    "legal_rd_integrations_tasks_privacy_case_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENG: &str =
    "legal_rd_integrations_tasks_corporate_action_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENG: &str =
    "legal_rd_integrations_tasks_corporate_action_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENG: &str =
    "legal_rd_integrations_tasks_ip_action_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENG: &str =
    "legal_rd_integrations_tasks_ip_action_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENG: &str =
    "legal_rd_integrations_tasks_counsel_entry_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENG: &str =
    "legal_rd_integrations_tasks_counsel_entry_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENG: &str =
    "legal_rd_integrations_tasks_schedule_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENG: &str =
    "legal_rd_integrations_tasks_schedule_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENG: &str =
    "legal_rd_integrations_tasks_custody_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENG: &str =
    "legal_rd_integrations_tasks_custody_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENG: &str =
    "legal_rd_integrations_tasks_policy_ack_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENG: &str =
    "legal_rd_integrations_tasks_policy_ack_r_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENG: &str =
    "legal_rd_integrations_tasks_intake_n_eng";
pub const LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENG: &str =
    "legal_rd_integrations_tasks_intake_r_eng";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENF_PROD: &str =
    "legal_rd_evidence_obligation_point_n_enf_prod";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_MGR_PROD: &str =
    "legal_rd_evidence_obligation_point_n_mgr_prod";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENF_PROD: &str =
    "legal_rd_evidence_obligation_point_r_enf_prod";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_MGR_PROD: &str =
    "legal_rd_evidence_obligation_point_r_mgr_prod";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENF_PROD: &str = "legal_rd_evidence_hold_point_n_enf_prod";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_N_MGR_PROD: &str = "legal_rd_evidence_hold_point_n_mgr_prod";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENF_PROD: &str = "legal_rd_evidence_hold_point_r_enf_prod";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_R_MGR_PROD: &str = "legal_rd_evidence_hold_point_r_mgr_prod";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD: &str =
    "legal_rd_evidence_obligation_search_n_enf_prod";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_Q: &str =
    "legal_rd_evidence_obligation_search_n_enf_prod_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_C: &str =
    "legal_rd_evidence_obligation_search_n_enf_prod_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_QC: &str =
    "legal_rd_evidence_obligation_search_n_enf_prod_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD: &str =
    "legal_rd_evidence_obligation_search_r_enf_prod";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_Q: &str =
    "legal_rd_evidence_obligation_search_r_enf_prod_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_C: &str =
    "legal_rd_evidence_obligation_search_r_enf_prod_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_QC: &str =
    "legal_rd_evidence_obligation_search_r_enf_prod_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD: &str =
    "legal_rd_evidence_obligation_search_n_mgr_prod";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_Q: &str =
    "legal_rd_evidence_obligation_search_n_mgr_prod_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_C: &str =
    "legal_rd_evidence_obligation_search_n_mgr_prod_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_QC: &str =
    "legal_rd_evidence_obligation_search_n_mgr_prod_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD: &str =
    "legal_rd_evidence_obligation_search_r_mgr_prod";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_Q: &str =
    "legal_rd_evidence_obligation_search_r_mgr_prod_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_C: &str =
    "legal_rd_evidence_obligation_search_r_mgr_prod_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_QC: &str =
    "legal_rd_evidence_obligation_search_r_mgr_prod_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD: &str =
    "legal_rd_evidence_hold_search_n_enf_prod";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_Q: &str =
    "legal_rd_evidence_hold_search_n_enf_prod_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_C: &str =
    "legal_rd_evidence_hold_search_n_enf_prod_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_QC: &str =
    "legal_rd_evidence_hold_search_n_enf_prod_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD: &str =
    "legal_rd_evidence_hold_search_r_enf_prod";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_Q: &str =
    "legal_rd_evidence_hold_search_r_enf_prod_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_C: &str =
    "legal_rd_evidence_hold_search_r_enf_prod_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_QC: &str =
    "legal_rd_evidence_hold_search_r_enf_prod_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD: &str =
    "legal_rd_evidence_hold_search_n_mgr_prod";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_Q: &str =
    "legal_rd_evidence_hold_search_n_mgr_prod_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_C: &str =
    "legal_rd_evidence_hold_search_n_mgr_prod_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_QC: &str =
    "legal_rd_evidence_hold_search_n_mgr_prod_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD: &str =
    "legal_rd_evidence_hold_search_r_mgr_prod";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_Q: &str =
    "legal_rd_evidence_hold_search_r_mgr_prod_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_C: &str =
    "legal_rd_evidence_hold_search_r_mgr_prod_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_QC: &str =
    "legal_rd_evidence_hold_search_r_mgr_prod_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG: &str =
    "legal_rd_evidence_obligation_point_n_eng";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENG: &str =
    "legal_rd_evidence_obligation_point_r_eng";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENG: &str = "legal_rd_evidence_hold_point_n_eng";
pub const LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENG: &str = "legal_rd_evidence_hold_point_r_eng";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG: &str =
    "legal_rd_evidence_obligation_search_n_eng";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_Q: &str =
    "legal_rd_evidence_obligation_search_n_eng_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_C: &str =
    "legal_rd_evidence_obligation_search_n_eng_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_QC: &str =
    "legal_rd_evidence_obligation_search_n_eng_qc";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG: &str =
    "legal_rd_evidence_obligation_search_r_eng";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_Q: &str =
    "legal_rd_evidence_obligation_search_r_eng_q";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_C: &str =
    "legal_rd_evidence_obligation_search_r_eng_c";
pub const LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_QC: &str =
    "legal_rd_evidence_obligation_search_r_eng_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG: &str = "legal_rd_evidence_hold_search_n_eng";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_Q: &str = "legal_rd_evidence_hold_search_n_eng_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_C: &str = "legal_rd_evidence_hold_search_n_eng_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_QC: &str = "legal_rd_evidence_hold_search_n_eng_qc";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG: &str = "legal_rd_evidence_hold_search_r_eng";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_Q: &str = "legal_rd_evidence_hold_search_r_eng_q";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_C: &str = "legal_rd_evidence_hold_search_r_eng_c";
pub const LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_QC: &str = "legal_rd_evidence_hold_search_r_eng_qc";
pub const LEGAL_RD_DESTRUCTION_HELD: &str = "legal_rd_destruction_held";
pub const LEGAL_RD_ENROLLMENT_SHARE_OPEN: &str = "legal_rd_enrollment_share_open";
pub const LEGAL_RD_ENROLLMENT_SHARE_ENF: &str = "legal_rd_enrollment_share_enf";
pub const LEGAL_RD_ENROLLMENT_SHARE_PROD: &str = "legal_rd_enrollment_share_prod";
pub const LEGAL_RD_ENROLLMENT_SHARE_ENG: &str = "legal_rd_enrollment_share_eng";
pub const LEGAL_RD_ENROLLMENT_CONTINUATION_OPEN: &str = "legal_rd_enrollment_continuation_open";
pub const LEGAL_RD_ENROLLMENT_CONTINUATION_ENF: &str = "legal_rd_enrollment_continuation_enf";
pub const LEGAL_RD_ENROLLMENT_CONTINUATION_PROD: &str = "legal_rd_enrollment_continuation_prod";
pub const LEGAL_RD_ENROLLMENT_CONTINUATION_ENG: &str = "legal_rd_enrollment_continuation_eng";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_OPEN: &str =
    "legal_rd_knowledge_document_available_n_open";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF: &str =
    "legal_rd_knowledge_document_available_n_enf";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR: &str =
    "legal_rd_knowledge_document_available_n_mgr";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_FALSE: &str =
    "legal_rd_knowledge_document_available_n_false";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_OPEN: &str =
    "legal_rd_knowledge_document_available_r_open";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF: &str =
    "legal_rd_knowledge_document_available_r_enf";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR: &str =
    "legal_rd_knowledge_document_available_r_mgr";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_FALSE: &str =
    "legal_rd_knowledge_document_available_r_false";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_PROD: &str =
    "legal_rd_knowledge_document_available_n_enf_prod";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF_PROD: &str =
    "legal_rd_knowledge_document_available_r_enf_prod";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR_PROD: &str =
    "legal_rd_knowledge_document_available_n_mgr_prod";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR_PROD: &str =
    "legal_rd_knowledge_document_available_r_mgr_prod";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_BUILT: &str =
    "legal_rd_knowledge_document_available_n_enf_built";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF_BUILT: &str =
    "legal_rd_knowledge_document_available_r_enf_built";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR_BUILT: &str =
    "legal_rd_knowledge_document_available_n_mgr_built";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR_BUILT: &str =
    "legal_rd_knowledge_document_available_r_mgr_built";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENG: &str =
    "legal_rd_knowledge_document_available_n_eng";
pub const LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENG: &str =
    "legal_rd_knowledge_document_available_r_eng";
pub const LEGAL_RD_WORK_ROWS_N_ENG: &str = "legal_rd_work_rows_n_eng";
pub const LEGAL_RD_WORK_ROWS_R_ENG: &str = "legal_rd_work_rows_r_eng";
pub const LEGAL_RD_METRIC_RECORDS: &str = "legal_rd_metric_records";
pub const LEGAL_RD_METRIC_CONTRACT_VALUE: &str = "legal_rd_metric_contract_value";
pub const LEGAL_RD_METRIC_EXPOSURE: &str = "legal_rd_metric_exposure";
pub const LEGAL_RD_METRIC_OBLIGATIONS: &str = "legal_rd_metric_obligations";
pub const LEGAL_RD_METRIC_HOLDS: &str = "legal_rd_metric_holds";
pub const LEGAL_RD_OPS_REGISTER_ROWS_OPEN: &str = "legal_rd_ops_register_rows_open";
pub const LEGAL_RD_OPS_REGISTER_ROWS_ENF: &str = "legal_rd_ops_register_rows_enf";
pub const LEGAL_RD_RUNTIME_MUTATION_HELD: &str = "legal_rd_runtime_mutation_held";
pub const LEGAL_RD_RUNTIME_MINIO_HELD: &str = "legal_rd_runtime_minio_held";
pub const LEGAL_RD_RETENTION_SOURCE_ACCESS_N: &str = "legal_rd_retention_source_access_n";
pub const LEGAL_RD_RETENTION_SOURCE_ACCESS_R: &str = "legal_rd_retention_source_access_r";
pub const LEGAL_RD_RETENTION_SOURCE_ACCESS_N_PROD: &str = "legal_rd_retention_source_access_n_prod";
pub const LEGAL_RD_RETENTION_SOURCE_ACCESS_R_PROD: &str = "legal_rd_retention_source_access_r_prod";
pub const LEGAL_RD_RETENTION_SOURCE_ACCESS_N_ENG: &str = "legal_rd_retention_source_access_n_eng";
pub const LEGAL_RD_RETENTION_SOURCE_ACCESS_R_ENG: &str = "legal_rd_retention_source_access_r_eng";
pub const LEGAL_RD_PORTAL_ORIGINAL_IMAGE: &str = "legal_rd_portal_original_image_open";
pub const LEGAL_RD_PORTAL_ORIGINAL_IMAGE_ENF: &str = "legal_rd_portal_original_image_enf";
pub const LEGAL_RD_PORTAL_ORIGINAL_IMAGE_PROD: &str = "legal_rd_portal_original_image_prod";
pub const LEGAL_RD_PORTAL_ORIGINAL_IMAGE_ENG: &str = "legal_rd_portal_original_image_eng";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF: &str =
    "legal_rd_record_workspace_guard_n_true_enf";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF: &str =
    "legal_rd_record_workspace_guard_r_true_enf";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR: &str =
    "legal_rd_record_workspace_guard_n_true_mgr";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR: &str =
    "legal_rd_record_workspace_guard_r_true_mgr";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF: &str =
    "legal_rd_record_workspace_guard_n_false_enf";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF: &str =
    "legal_rd_record_workspace_guard_r_false_enf";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR: &str =
    "legal_rd_record_workspace_guard_n_false_mgr";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR: &str =
    "legal_rd_record_workspace_guard_r_false_mgr";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_PROD: &str =
    "legal_rd_record_workspace_guard_n_true_enf_prod";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF_PROD: &str =
    "legal_rd_record_workspace_guard_r_true_enf_prod";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR_PROD: &str =
    "legal_rd_record_workspace_guard_n_true_mgr_prod";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR_PROD: &str =
    "legal_rd_record_workspace_guard_r_true_mgr_prod";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF_PROD: &str =
    "legal_rd_record_workspace_guard_n_false_enf_prod";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF_PROD: &str =
    "legal_rd_record_workspace_guard_r_false_enf_prod";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR_PROD: &str =
    "legal_rd_record_workspace_guard_n_false_mgr_prod";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR_PROD: &str =
    "legal_rd_record_workspace_guard_r_false_mgr_prod";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG: &str =
    "legal_rd_record_workspace_guard_n_true_eng";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENG: &str =
    "legal_rd_record_workspace_guard_r_true_eng";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENG: &str =
    "legal_rd_record_workspace_guard_n_false_eng";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENG: &str =
    "legal_rd_record_workspace_guard_r_false_eng";
pub const LEGAL_RD_WORK_ROWS_N_ENF: &str = "legal_rd_work_rows_n_enf";
pub const LEGAL_RD_WORK_ROWS_N_MGR: &str = "legal_rd_work_rows_n_mgr";
pub const LEGAL_RD_WORK_ROWS_R_ENF: &str = "legal_rd_work_rows_r_enf";
pub const LEGAL_RD_WORK_ROWS_R_MGR: &str = "legal_rd_work_rows_r_mgr";
pub const LEGAL_RD_WORK_ROWS_N_ENF_PROD: &str = "legal_rd_work_rows_n_enf_prod";
pub const LEGAL_RD_WORK_ROWS_N_MGR_PROD: &str = "legal_rd_work_rows_n_mgr_prod";
pub const LEGAL_RD_WORK_ROWS_R_ENF_PROD: &str = "legal_rd_work_rows_r_enf_prod";
pub const LEGAL_RD_WORK_ROWS_R_MGR_PROD: &str = "legal_rd_work_rows_r_mgr_prod";
pub const LEGAL_RD_WORK_ROWS_N_ENF_BUILT: &str = "legal_rd_work_rows_n_enf_built";
pub const LEGAL_RD_WORK_ROWS_N_MGR_BUILT: &str = "legal_rd_work_rows_n_mgr_built";
pub const LEGAL_RD_WORK_ROWS_R_ENF_BUILT: &str = "legal_rd_work_rows_r_enf_built";
pub const LEGAL_RD_WORK_ROWS_R_MGR_BUILT: &str = "legal_rd_work_rows_r_mgr_built";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT: &str =
    "legal_rd_record_workspace_guard_n_true_enf_built";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF_BUILT: &str =
    "legal_rd_record_workspace_guard_r_true_enf_built";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR_BUILT: &str =
    "legal_rd_record_workspace_guard_n_true_mgr_built";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR_BUILT: &str =
    "legal_rd_record_workspace_guard_r_true_mgr_built";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF_BUILT: &str =
    "legal_rd_record_workspace_guard_n_false_enf_built";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF_BUILT: &str =
    "legal_rd_record_workspace_guard_r_false_enf_built";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR_BUILT: &str =
    "legal_rd_record_workspace_guard_n_false_mgr_built";
pub const LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR_BUILT: &str =
    "legal_rd_record_workspace_guard_r_false_mgr_built";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_N_ENF_PROD: &str =
    "legal_rd_integrations_records_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_N_MGR_PROD: &str =
    "legal_rd_integrations_records_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_R_ENF_PROD: &str =
    "legal_rd_integrations_records_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_RECORDS_R_MGR_PROD: &str =
    "legal_rd_integrations_records_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENF_PROD: &str =
    "legal_rd_integrations_approvals_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_N_MGR_PROD: &str =
    "legal_rd_integrations_approvals_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENF_PROD: &str =
    "legal_rd_integrations_approvals_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_APPROVALS_R_MGR_PROD: &str =
    "legal_rd_integrations_approvals_r_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENF_PROD: &str =
    "legal_rd_integrations_calendar_n_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_N_MGR_PROD: &str =
    "legal_rd_integrations_calendar_n_mgr_prod";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENF_PROD: &str =
    "legal_rd_integrations_calendar_r_enf_prod";
pub const LEGAL_RD_INTEGRATIONS_CALENDAR_R_MGR_PROD: &str =
    "legal_rd_integrations_calendar_r_mgr_prod";
pub const LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_DOCUMENTS: &str =
    "legal_rd_hospitality_projection_legal_documents";
pub const LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_FILE_PRESERVATIONS: &str =
    "legal_rd_hospitality_projection_legal_file_preservations";
pub const LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_HOLD_TARGETS: &str =
    "legal_rd_hospitality_projection_legal_hold_targets";
pub const LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_HOLDS: &str =
    "legal_rd_hospitality_projection_legal_holds";

/// Every fixed read kind in contract order.
pub const LEGAL_RD_KINDS: [&str; 575] = [
    LEGAL_RD_PORTAL_DOCUMENT_SUMMARY,
    LEGAL_RD_PORTAL_COMMENTS,
    LEGAL_RD_PORTAL_ENVELOPES,
    LEGAL_RD_PORTAL_BILLING,
    LEGAL_RD_PORTAL_DOCUMENT,
    LEGAL_RD_PORTAL_RECEIPT,
    LEGAL_RD_PORTAL_ENABLED,
    LEGAL_RD_PORTAL_ACTIONABLE_ENVELOPE,
    LEGAL_RD_PORTAL_UPLOAD_RECEIPT,
    LEGAL_RD_PORTAL_ITEM,
    LEGAL_RD_PORTAL_RETENTION_FROZEN,
    LEGAL_RD_SERVICE_DOCUMENTS,
    LEGAL_RD_SERVICE_EVENTS,
    LEGAL_RD_SERVICE_MEMBERS,
    LEGAL_RD_SERVICE_COMMENTS,
    LEGAL_RD_SERVICE_ENVELOPES,
    LEGAL_RD_SERVICE_SIGNERS,
    LEGAL_RD_SERVICE_SHARES,
    LEGAL_RD_LAW_INSPECTION_OCR,
    LEGAL_RD_LAW_SOURCE_ACTIVE,
    LEGAL_RD_LAW_SOURCE_CHECK_PENDING,
    LEGAL_RD_LAW_REVISION_APPROVED,
    LEGAL_RD_LAW_APPLICABILITY_POINT,
    LEGAL_RD_OPS_DOCUMENTS,
    LEGAL_RD_OPS_EVENTS,
    LEGAL_RD_OPS_ACCESSES,
    LEGAL_RD_OPS_RETENTION,
    LEGAL_RD_NEXT_DOCUMENT_VERSION,
    LEGAL_RD_APPROVED_VERSION,
    LEGAL_RD_DOCUMENT,
    LEGAL_RD_DOCUMENT_DISPOSED,
    LEGAL_RD_DOCUMENT_DESTROYING,
    LEGAL_RD_ITEM_IMAGE,
    LEGAL_RD_SETTINGS_ENABLED,
    LEGAL_RD_SERVICE_SUBMISSIONS,
    LEGAL_RD_MEMBER_EDIT_POINT,
    LEGAL_RD_ELIGIBLE_PROBE,
    LEGAL_RD_OPS_ENVELOPES,
    LEGAL_RD_OPS_FEATURE_HISTORY,
    LEGAL_RD_OPS_PROPOSED_AI,
    LEGAL_RD_DOCUMENT_SUBMISSION,
    LEGAL_RD_COMMAND_RECEIPT,
    LEGAL_RD_LAW_REVIEW,
    LEGAL_RD_LAW_TEXT_REVIEW,
    LEGAL_RD_RETENTION_POLICY,
    LEGAL_RD_RETENTION_POLICY_APPROVED,
    LEGAL_RD_RETENTION_ASSIGNMENT_ELIGIBLE,
    LEGAL_RD_RETENTION_DESTRUCTION,
    LEGAL_RD_SIGNING_ENVELOPE,
    LEGAL_RD_DESTRUCTION_ASSIGNMENT_ELIGIBLE,
    LEGAL_RD_LAW_SOURCE,
    LEGAL_RD_LAW_SOURCE_CHECK_UNCHANGED,
    LEGAL_RD_RUNTIME_PRESERVATION,
    LEGAL_RD_RUNTIME_MINIO_PRESERVATION,
    LEGAL_RD_SETTINGS_AI_ENABLED,
    LEGAL_RD_SETTINGS_ENABLED_AI,
    LEGAL_RD_FACT_REQUEST,
    LEGAL_RD_FACT_MATTER,
    LEGAL_RD_FACT_CONTRACT,
    LEGAL_RD_FACT_OBLIGATION,
    LEGAL_RD_FACT_COMPLIANCE,
    LEGAL_RD_FACT_LICENSE,
    LEGAL_RD_FACT_CORPORATE,
    LEGAL_RD_FACT_IP,
    LEGAL_RD_FACT_PRIVACY,
    LEGAL_RD_FACT_COUNSEL,
    LEGAL_RD_FACT_TEMPLATE,
    LEGAL_RD_FACT_RULE,
    LEGAL_RD_CONFIGURATION_SETTINGS,
    LEGAL_RD_CONFIGURATION_INTAKE_FORM,
    LEGAL_RD_CONFIGURATION_RETENTION_POLICY,
    LEGAL_RD_MEMBER_PRESENT,
    LEGAL_RD_DOCUMENT_ITEM_PAIR,
    LEGAL_RD_COUNSEL_CONFLICT,
    LEGAL_RD_COUNSEL_FEES,
    LEGAL_RD_INTAKE_FORM,
    LEGAL_RD_INTAKE_FORM_APPROVED,
    LEGAL_RD_AUTHORITY,
    LEGAL_RD_ITEM_KIND,
    LEGAL_RD_SETTINGS_ENABLED_FLAG,
    LEGAL_RD_RETENTION_EXECUTION_SOURCE,
    LEGAL_RD_DESTRUCTION_DRAIN,
    LEGAL_RD_EVIDENCE_ATTACHMENT_LINK,
    LEGAL_RD_PORTAL_ACCESS_AUDIT,
    LEGAL_RD_MANAGER_AVAILABLE,
    LEGAL_RD_RETENTION_SAME_PERSON,
    LEGAL_RD_RETENTION_AUTHORIZATION,
    LEGAL_RD_RETENTION_HOLD_ACTIVE,
    LEGAL_RD_DESTRUCTION_DOCUMENTS,
    LEGAL_RD_DESTRUCTION_UPLOADS,
    LEGAL_RD_DESTRUCTION_DOCUMENT_CURRENT,
    LEGAL_RD_DESTRUCTION_UPLOAD_CURRENT,
    LEGAL_RD_PORTAL_SNAPSHOT_IMAGE_OPEN,
    LEGAL_RD_PORTAL_SNAPSHOT_IMAGE_ENFORCED,
    LEGAL_RD_PORTAL_SHARE_SOURCE,
    LEGAL_RD_PORTAL_RECEIPT_OWNER,
    LEGAL_RD_PORTAL_RELEASE_PROBE,
    LEGAL_RD_FEATURE_COUNT_CASE_EVENTS,
    LEGAL_RD_FEATURE_LIST_CASE_EVENTS,
    LEGAL_RD_FEATURE_ROW_CASE_EVENTS,
    LEGAL_RD_FEATURE_OWNER_CASE_EVENTS,
    LEGAL_RD_FEATURE_COUNT_COMPLIANCE_ACTIONS,
    LEGAL_RD_FEATURE_LIST_COMPLIANCE_ACTIONS,
    LEGAL_RD_FEATURE_ROW_COMPLIANCE_ACTIONS,
    LEGAL_RD_FEATURE_OWNER_COMPLIANCE_ACTIONS,
    LEGAL_RD_FEATURE_COUNT_PRIVACY_CASES,
    LEGAL_RD_FEATURE_LIST_PRIVACY_CASES,
    LEGAL_RD_FEATURE_ROW_PRIVACY_CASES,
    LEGAL_RD_FEATURE_OWNER_PRIVACY_CASES,
    LEGAL_RD_FEATURE_COUNT_CORPORATE_ACTIONS,
    LEGAL_RD_FEATURE_LIST_CORPORATE_ACTIONS,
    LEGAL_RD_FEATURE_ROW_CORPORATE_ACTIONS,
    LEGAL_RD_FEATURE_OWNER_CORPORATE_ACTIONS,
    LEGAL_RD_FEATURE_COUNT_IP_ACTIONS,
    LEGAL_RD_FEATURE_LIST_IP_ACTIONS,
    LEGAL_RD_FEATURE_ROW_IP_ACTIONS,
    LEGAL_RD_FEATURE_OWNER_IP_ACTIONS,
    LEGAL_RD_FEATURE_COUNT_COUNSEL_ENTRIES,
    LEGAL_RD_FEATURE_LIST_COUNSEL_ENTRIES,
    LEGAL_RD_FEATURE_ROW_COUNSEL_ENTRIES,
    LEGAL_RD_FEATURE_OWNER_COUNSEL_ENTRIES,
    LEGAL_RD_FEATURE_COUNT_OBLIGATION_SCHEDULE,
    LEGAL_RD_FEATURE_LIST_OBLIGATION_SCHEDULE,
    LEGAL_RD_FEATURE_ROW_OBLIGATION_SCHEDULE,
    LEGAL_RD_FEATURE_OWNER_OBLIGATION_SCHEDULE,
    LEGAL_RD_FEATURE_COUNT_CUSTODY_EVENTS,
    LEGAL_RD_FEATURE_LIST_CUSTODY_EVENTS,
    LEGAL_RD_FEATURE_ROW_CUSTODY_EVENTS,
    LEGAL_RD_FEATURE_OWNER_CUSTODY_EVENTS,
    LEGAL_RD_FEATURE_COUNT_POLICY_ACKNOWLEDGEMENTS,
    LEGAL_RD_FEATURE_LIST_POLICY_ACKNOWLEDGEMENTS,
    LEGAL_RD_FEATURE_ROW_POLICY_ACKNOWLEDGEMENTS,
    LEGAL_RD_FEATURE_OWNER_POLICY_ACKNOWLEDGEMENTS,
    LEGAL_RD_FEATURE_COUNT_INTAKE_QUESTIONS,
    LEGAL_RD_FEATURE_LIST_INTAKE_QUESTIONS,
    LEGAL_RD_FEATURE_ROW_INTAKE_QUESTIONS,
    LEGAL_RD_FEATURE_OWNER_INTAKE_QUESTIONS,
    LEGAL_RD_ATTACHMENT_FILE_PRESERVATIONS,
    LEGAL_RD_BACKFILL_ATTACHMENT_DOCUMENTS,
    LEGAL_RD_BACKFILL_ATTACHMENT_EXTERNAL,
    LEGAL_RD_QUEUED_JOB_AI,
    LEGAL_RD_QUEUED_JOB_PROCESSING,
    LEGAL_RD_QUEUED_PROCESSING_SOURCE_GUARD,
    LEGAL_RD_RUNTIME_CAPABILITY,
    LEGAL_RD_RUNTIME_CAPABILITY_AI,
    LEGAL_RD_RUNTIME_HEALTH,
    LEGAL_RD_VISIBLE_ITEM,
    LEGAL_RD_VISIBLE_ITEM_REQUEST,
    LEGAL_RD_PORTAL_SHARE_OPEN,
    LEGAL_RD_PORTAL_SHARE_ENFORCED,
    LEGAL_RD_PORTAL_SHARES_OPEN,
    LEGAL_RD_PORTAL_SHARES_ENFORCED,
    LEGAL_RD_ATTACHMENT_PURCHASE_SOURCE,
    LEGAL_RD_CANONICAL_ATTACHMENT_IMAGE,
    LEGAL_RD_CANONICAL_CURRENT_SCOPE_BASE,
    LEGAL_RD_CANONICAL_CURRENT_SCOPE_AUTH,
    LEGAL_RD_CANONICAL_CURRENT_SCOPE_HR,
    LEGAL_RD_CANONICAL_CURRENT_SCOPE_BOTH,
    LEGAL_RD_INVITATION_SHARE,
    LEGAL_RD_INVITATION_SHARE_ENFORCED,
    LEGAL_RD_SERVICE_ITEMS_N_OPEN,
    LEGAL_RD_SERVICE_ITEMS_N_ENF,
    LEGAL_RD_SERVICE_TOTAL_N_OPEN,
    LEGAL_RD_SERVICE_TOTAL_N_ENF,
    LEGAL_RD_SERVICE_COUNTS_N_OPEN,
    LEGAL_RD_SERVICE_COUNTS_N_ENF,
    LEGAL_RD_SERVICE_HOLDS_N,
    LEGAL_RD_SERVICE_LINKS_N,
    LEGAL_RD_SERVICE_ITEMS_R_OPEN,
    LEGAL_RD_SERVICE_ITEMS_R_ENF,
    LEGAL_RD_SERVICE_TOTAL_R_OPEN,
    LEGAL_RD_SERVICE_TOTAL_R_ENF,
    LEGAL_RD_SERVICE_COUNTS_R_OPEN,
    LEGAL_RD_SERVICE_COUNTS_R_ENF,
    LEGAL_RD_SERVICE_HOLDS_R,
    LEGAL_RD_SERVICE_LINKS_R,
    LEGAL_RD_OPS_HOLD_PREVIEW_N_OPEN,
    LEGAL_RD_OPS_HOLD_PREVIEW_N_ENF,
    LEGAL_RD_OPS_HOLD_PREVIEW_R_OPEN,
    LEGAL_RD_OPS_HOLD_PREVIEW_R_ENF,
    LEGAL_RD_EVIDENCE_DOCUMENT_AVAILABLE,
    LEGAL_RD_OPS_SIGNER_ACCESS,
    LEGAL_RD_PURCHASE_RELEASED_ITEM,
    LEGAL_RD_PURCHASE_RELEASED_ITEM_HOLDING_MANAGER,
    LEGAL_RD_PURCHASE_AUTHORITY_AI,
    LEGAL_RD_PURCHASE_AUTHORITY_APPROVE,
    LEGAL_RD_PURCHASE_AUTHORITY_CREATE,
    LEGAL_RD_PURCHASE_AUTHORITY_DESTROY,
    LEGAL_RD_PURCHASE_AUTHORITY_EDIT,
    LEGAL_RD_PURCHASE_AUTHORITY_HOLD,
    LEGAL_RD_PURCHASE_AUTHORITY_HOLD_RELEASE,
    LEGAL_RD_PURCHASE_AUTHORITY_MANAGE,
    LEGAL_RD_PURCHASE_AUTHORITY_READ,
    LEGAL_RD_PURCHASE_AUTHORITY_REVIEW,
    LEGAL_RD_PURCHASE_AUTHORITY_SHARE,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_REQUEST,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_MATTER,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_CONTRACT,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_OBLIGATION,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_COMPLIANCE,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_LICENSE,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_CORPORATE,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_IP,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_PRIVACY,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_COUNSEL,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_TEMPLATE,
    LEGAL_RD_PURCHASE_SOURCE_WITNESS_RULE,
    LEGAL_RD_INTEGRATIONS_RECORDS_N_OPEN,
    LEGAL_RD_INTEGRATIONS_RECORDS_N_ENF,
    LEGAL_RD_INTEGRATIONS_RECORDS_N_MGR,
    LEGAL_RD_INTEGRATIONS_RECORDS_R_OPEN,
    LEGAL_RD_INTEGRATIONS_RECORDS_R_ENF,
    LEGAL_RD_INTEGRATIONS_RECORDS_R_MGR,
    LEGAL_RD_INTEGRATIONS_APPROVALS_N_OPEN,
    LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENF,
    LEGAL_RD_INTEGRATIONS_APPROVALS_N_MGR,
    LEGAL_RD_INTEGRATIONS_APPROVALS_R_OPEN,
    LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENF,
    LEGAL_RD_INTEGRATIONS_APPROVALS_R_MGR,
    LEGAL_RD_INTEGRATIONS_CALENDAR_N_OPEN,
    LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENF,
    LEGAL_RD_INTEGRATIONS_CALENDAR_N_MGR,
    LEGAL_RD_INTEGRATIONS_CALENDAR_R_OPEN,
    LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENF,
    LEGAL_RD_INTEGRATIONS_CALENDAR_R_MGR,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_OPEN,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENF,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_MGR,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_OPEN,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENF,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_MGR,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_QC,
    LEGAL_RD_EVIDENCE_HOLD_POINT_N_OPEN,
    LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENF,
    LEGAL_RD_EVIDENCE_HOLD_POINT_N_MGR,
    LEGAL_RD_EVIDENCE_HOLD_POINT_R_OPEN,
    LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENF,
    LEGAL_RD_EVIDENCE_HOLD_POINT_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_OPEN,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENF,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_MGR,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_MGR,
    LEGAL_RD_INTEGRATIONS_RECORDS_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_RECORDS_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_RECORDS_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_RECORDS_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_APPROVALS_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_APPROVALS_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_CALENDAR_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_CALENDAR_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENF_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_MGR_PROD,
    LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG,
    LEGAL_RD_INTEGRATIONS_RECORDS_R_ENG,
    LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENG,
    LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENG,
    LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENG,
    LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENF_PROD,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_MGR_PROD,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENF_PROD,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_MGR_PROD,
    LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENF_PROD,
    LEGAL_RD_EVIDENCE_HOLD_POINT_N_MGR_PROD,
    LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENF_PROD,
    LEGAL_RD_EVIDENCE_HOLD_POINT_R_MGR_PROD,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENG,
    LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENG,
    LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_QC,
    LEGAL_RD_RUNTIME_MUTATION_HELD,
    LEGAL_RD_RUNTIME_MINIO_HELD,
    LEGAL_RD_RETENTION_SOURCE_ACCESS_N,
    LEGAL_RD_RETENTION_SOURCE_ACCESS_R,
    LEGAL_RD_RETENTION_SOURCE_ACCESS_N_PROD,
    LEGAL_RD_RETENTION_SOURCE_ACCESS_R_PROD,
    LEGAL_RD_RETENTION_SOURCE_ACCESS_N_ENG,
    LEGAL_RD_RETENTION_SOURCE_ACCESS_R_ENG,
    LEGAL_RD_PORTAL_ORIGINAL_IMAGE,
    LEGAL_RD_PORTAL_ORIGINAL_IMAGE_ENF,
    LEGAL_RD_PORTAL_ORIGINAL_IMAGE_PROD,
    LEGAL_RD_PORTAL_ORIGINAL_IMAGE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_PROD,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF_PROD,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR_PROD,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR_PROD,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF_PROD,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF_PROD,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR_PROD,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR_PROD,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENG,
    LEGAL_RD_WORK_ROWS_N_ENF,
    LEGAL_RD_WORK_ROWS_N_MGR,
    LEGAL_RD_WORK_ROWS_R_ENF,
    LEGAL_RD_WORK_ROWS_R_MGR,
    LEGAL_RD_WORK_ROWS_N_ENF_PROD,
    LEGAL_RD_WORK_ROWS_N_MGR_PROD,
    LEGAL_RD_WORK_ROWS_R_ENF_PROD,
    LEGAL_RD_WORK_ROWS_R_MGR_PROD,
    LEGAL_RD_WORK_ROWS_N_ENF_BUILT,
    LEGAL_RD_WORK_ROWS_N_MGR_BUILT,
    LEGAL_RD_WORK_ROWS_R_ENF_BUILT,
    LEGAL_RD_WORK_ROWS_R_MGR_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR_BUILT,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_PROD,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF_PROD,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR_PROD,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR_PROD,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_BUILT,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF_BUILT,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR_BUILT,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR_BUILT,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENG,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENG,
    LEGAL_RD_WORK_ROWS_N_ENG,
    LEGAL_RD_WORK_ROWS_R_ENG,
    LEGAL_RD_METRIC_RECORDS,
    LEGAL_RD_METRIC_CONTRACT_VALUE,
    LEGAL_RD_METRIC_EXPOSURE,
    LEGAL_RD_METRIC_OBLIGATIONS,
    LEGAL_RD_METRIC_HOLDS,
    LEGAL_RD_OPS_REGISTER_ROWS_OPEN,
    LEGAL_RD_OPS_REGISTER_ROWS_ENF,
    LEGAL_RD_DESTRUCTION_HELD,
    LEGAL_RD_ENROLLMENT_SHARE_OPEN,
    LEGAL_RD_ENROLLMENT_SHARE_ENF,
    LEGAL_RD_ENROLLMENT_SHARE_PROD,
    LEGAL_RD_ENROLLMENT_SHARE_ENG,
    LEGAL_RD_ENROLLMENT_CONTINUATION_OPEN,
    LEGAL_RD_ENROLLMENT_CONTINUATION_ENF,
    LEGAL_RD_ENROLLMENT_CONTINUATION_PROD,
    LEGAL_RD_ENROLLMENT_CONTINUATION_ENG,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_OPEN,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_FALSE,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_OPEN,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_FALSE,
    LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_DOCUMENTS,
    LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_FILE_PRESERVATIONS,
    LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_HOLD_TARGETS,
    LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_HOLDS,
];

static LEGAL_READS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn legal_reads() -> &'static BTreeMap<String, String> {
    LEGAL_READS.get_or_init(|| {
        serde_json::from_str(LEGAL_READ_PLAN_SOURCES_JSON)
            .expect("legal read-plan SQL contract must be valid JSON")
    })
}

/// Exact owner statement for one allow-listed fixed read kind.
pub fn legal_read_plan_sql(kind: &str) -> Option<&'static str> {
    legal_reads().get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed fixed read kind.
pub fn legal_read_plan_bind_count(kind: &str) -> Option<usize> {
    legal_read_plan_sql(kind).map(|sql| sql.matches('?').count())
}

/// Native-owned caller-unit guard condition contract. Each kind is one exact
/// assertion condition handed to the Workflow assertion writer, which records
/// the audit row and executes the condition on the caller's open unit.
pub const LEGAL_GUARD_PLAN_SOURCES_JSON: &str = include_str!("legal-guard-plan-sources.json");

pub const LEGAL_GUARD_LAW_SOURCE_CURRENT: &str = "legal_guard_law_source_current";
pub const LEGAL_GUARD_LAW_SOURCE_CHECK_CURRENT: &str = "legal_guard_law_source_check_current";
pub const LEGAL_GUARD_SETTINGS_ENABLED: &str = "legal_guard_settings_enabled";
pub const LEGAL_GUARD_MANAGER_AVAILABLE: &str = "legal_guard_manager_available";
pub const LEGAL_GUARD_SETTINGS_ENABLED_TRUE: &str = "legal_guard_settings_enabled_true";
pub const LEGAL_GUARD_VISIBLE_ITEM_CURRENT: &str = "legal_guard_visible_item_current";
pub const LEGAL_GUARD_VISIBLE_ITEM_CURRENT_EDIT: &str = "legal_guard_visible_item_current_edit";
pub const LEGAL_GUARD_VISIBLE_ITEM_REQUEST_CURRENT: &str =
    "legal_guard_visible_item_request_current";
pub const LEGAL_GUARD_VISIBLE_ITEM_REQUEST_CURRENT_EDIT: &str =
    "legal_guard_visible_item_request_current_edit";
pub const LEGAL_GUARD_CORPUS_SOURCE_CLEAN: &str = "legal_guard_corpus_source_clean";
pub const LEGAL_GUARD_ATTACHMENT_PURCHASE_SOURCE: &str = "legal_guard_attachment_purchase_source";
pub const LEGAL_GUARD_ITEMS_PREPARATION: &str = "legal_guard_items_preparation";
pub const LEGAL_GUARD_DESTRUCTION_ACTIVE: &str = "legal_guard_destruction_active";
pub const LEGAL_GUARD_HOLD_PRESERVABLE: &str = "legal_guard_hold_preservable";
pub const LEGAL_GUARD_HOLD_SOURCES_PRESERVABLE: &str = "legal_guard_hold_sources_preservable";
pub const LEGAL_GUARD_EXECUTED_APPROVAL: &str = "legal_guard_executed_approval";
pub const LEGAL_GUARD_EXECUTED_AUTHORITY: &str = "legal_guard_executed_authority";
pub const LEGAL_GUARD_LAW_REVISION_CURRENT: &str = "legal_guard_law_revision_current";
pub const LEGAL_GUARD_LAW_APPLICABILITY_CURRENT: &str = "legal_guard_law_applicability_current";
pub const LEGAL_GUARD_RETENTION_POLICY_VERSION: &str = "legal_guard_retention_policy_version";
pub const LEGAL_GUARD_RETENTION_NO_HOLD: &str = "legal_guard_retention_no_hold";
pub const LEGAL_GUARD_SIGNING_ENVELOPE: &str = "legal_guard_signing_envelope";
pub const LEGAL_GUARD_LAW_REVIEW_RETIRING: &str = "legal_guard_law_review_retiring";
pub const LEGAL_GUARD_LAW_REVIEW_CURRENT: &str = "legal_guard_law_review_current";
pub const LEGAL_GUARD_TEXT_REVIEW_RETIRING: &str = "legal_guard_text_review_retiring";
pub const LEGAL_GUARD_TEXT_REVIEW_CURRENT: &str = "legal_guard_text_review_current";
pub const LEGAL_GUARD_FORM_DRAFT: &str = "legal_guard_form_draft";
pub const LEGAL_GUARD_AUTHORITY_VERSION: &str = "legal_guard_authority_version";
pub const LEGAL_GUARD_TRUST_VERSION: &str = "legal_guard_trust_version";
pub const LEGAL_GUARD_MEMBER_PRESENT: &str = "legal_guard_member_present";
pub const LEGAL_GUARD_ATTACHMENT_OWNER_VERSION: &str = "legal_guard_attachment_owner_version";
pub const LEGAL_GUARD_TRUST_LIMIT: &str = "legal_guard_trust_limit";
pub const LEGAL_GUARD_REFERENCE_LIMIT: &str = "legal_guard_reference_limit";
pub const LEGAL_GUARD_PROCESSING_RATE: &str = "legal_guard_processing_rate";
pub const LEGAL_GUARD_AI_LIMIT: &str = "legal_guard_ai_limit";
pub const LEGAL_GUARD_EXECUTED_CURRENT: &str = "legal_guard_executed_current";

/// Every fixed guard kind in contract order.
pub const LEGAL_GUARD_KINDS: [&str; 36] = [
    LEGAL_GUARD_LAW_SOURCE_CURRENT,
    LEGAL_GUARD_LAW_SOURCE_CHECK_CURRENT,
    LEGAL_GUARD_SETTINGS_ENABLED,
    LEGAL_GUARD_SETTINGS_ENABLED_TRUE,
    LEGAL_GUARD_VISIBLE_ITEM_CURRENT,
    LEGAL_GUARD_VISIBLE_ITEM_CURRENT_EDIT,
    LEGAL_GUARD_VISIBLE_ITEM_REQUEST_CURRENT,
    LEGAL_GUARD_VISIBLE_ITEM_REQUEST_CURRENT_EDIT,
    LEGAL_GUARD_ITEMS_PREPARATION,
    LEGAL_GUARD_DESTRUCTION_ACTIVE,
    LEGAL_GUARD_HOLD_PRESERVABLE,
    LEGAL_GUARD_HOLD_SOURCES_PRESERVABLE,
    LEGAL_GUARD_EXECUTED_APPROVAL,
    LEGAL_GUARD_EXECUTED_AUTHORITY,
    LEGAL_GUARD_LAW_REVISION_CURRENT,
    LEGAL_GUARD_LAW_APPLICABILITY_CURRENT,
    LEGAL_GUARD_RETENTION_POLICY_VERSION,
    LEGAL_GUARD_RETENTION_NO_HOLD,
    LEGAL_GUARD_SIGNING_ENVELOPE,
    LEGAL_GUARD_LAW_REVIEW_RETIRING,
    LEGAL_GUARD_LAW_REVIEW_CURRENT,
    LEGAL_GUARD_TEXT_REVIEW_RETIRING,
    LEGAL_GUARD_TEXT_REVIEW_CURRENT,
    LEGAL_GUARD_FORM_DRAFT,
    LEGAL_GUARD_AUTHORITY_VERSION,
    LEGAL_GUARD_TRUST_VERSION,
    LEGAL_GUARD_MEMBER_PRESENT,
    LEGAL_GUARD_MANAGER_AVAILABLE,
    LEGAL_GUARD_ATTACHMENT_OWNER_VERSION,
    LEGAL_GUARD_CORPUS_SOURCE_CLEAN,
    LEGAL_GUARD_ATTACHMENT_PURCHASE_SOURCE,
    LEGAL_GUARD_TRUST_LIMIT,
    LEGAL_GUARD_REFERENCE_LIMIT,
    LEGAL_GUARD_PROCESSING_RATE,
    LEGAL_GUARD_AI_LIMIT,
    LEGAL_GUARD_EXECUTED_CURRENT,
];

static LEGAL_GUARDS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn legal_guards() -> &'static BTreeMap<String, String> {
    LEGAL_GUARDS.get_or_init(|| {
        serde_json::from_str(LEGAL_GUARD_PLAN_SOURCES_JSON)
            .expect("legal guard-plan SQL contract must be valid JSON")
    })
}

/// Exact owner condition for one allow-listed caller-unit guard kind.
pub fn legal_guard_plan_sql(kind: &str) -> Option<&'static str> {
    legal_guards().get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed caller-unit guard kind.
pub fn legal_guard_plan_bind_count(kind: &str) -> Option<usize> {
    legal_guard_plan_sql(kind).map(|sql| sql.matches('?').count())
}

fn valid_read_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(value) => !value.is_empty() && value.chars().count() <= 200,
        Value::Number(value) => value.as_i64().is_some_and(|value| value >= 0),
        _ => false,
    }
}

/// One planned owner read. `sql` is the exact statement the retired TypeScript
/// literal bound and `values` is the positional payload in bind order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalReadStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

/// One planned owner guard. `sql` is the exact condition the retired
/// TypeScript literal bound and `values` is the positional payload in bind order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalGuardStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_READ_PLAN_INVALID",
        "Use one bounded native Legal read plan.",
    )
}

/// Whether stored SQL matches any TypeScript WRITE pattern (insert-into,
/// delete-from, update-set, lock-table, for-update/share, pg_advisory;
/// case-insensitive, mirroring `statement` in `native-legal-read.ts`).
fn is_write_sql(sql: &str) -> bool {
    let normalized: String = sql
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    if normalized.contains("pg_advisory") {
        return true;
    }
    let words: Vec<&str> = normalized.split_whitespace().collect();
    for pair in words.windows(2) {
        if (pair[0] == "insert" && pair[1] == "into")
            || (pair[0] == "delete" && pair[1] == "from")
            || (pair[0] == "lock" && pair[1] == "table")
            || (pair[0] == "for" && (pair[1] == "update" || pair[1] == "share"))
        {
            return true;
        }
    }
    words
        .windows(3)
        .any(|w| w[0] == "update" && w[2].starts_with("set"))
}

/// Plan one registered Legal guard through the guard branch only, mirroring
/// the TypeScript `planned(GUARDS, ...)` rule: unknown kind, over-length or
/// WRITE-matching stored SQL, a bind-count mismatch, and any bind failing
/// `valid_read_value` fail closed. Read and write kinds never resolve here.
pub fn plan_legal_guard(
    kind: &str,
    values: &[Value],
) -> Result<LegalGuardStatement, BusinessError> {
    let sql = legal_guard_plan_sql(kind).ok_or_else(invalid)?;
    if sql.chars().count() > 20_000 || is_write_sql(sql) {
        return Err(invalid());
    }
    if values.len() != sql.matches('?').count() || !values.iter().all(valid_read_value) {
        return Err(invalid());
    }
    Ok(LegalGuardStatement {
        sql: sql.to_owned(),
        values: values.to_vec(),
    })
}

/// Engineering-context kinds planned from a validated scheduled fragment
/// supplied as the trailing value (Stage 1: records/approvals/calendar,
/// no-roster identity only). The fragment is produced by the renderer's own
/// `engineeringVerificationPredicate` in the caller, never by caller SQL;
/// this planner re-validates its fixed segments and literal formats and
/// reconstructs it before substitution (fail-closed on any mismatch).
const ENG_KINDS: [&str; 59] = [
    LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG,
    LEGAL_RD_INTEGRATIONS_RECORDS_R_ENG,
    LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENG,
    LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENG,
    LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENG,
    LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENG,
    LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENG,
    LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENG,
    LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_QC,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_Q,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_C,
    LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_QC,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_Q,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_C,
    LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_QC,
    LEGAL_RD_RETENTION_SOURCE_ACCESS_N_ENG,
    LEGAL_RD_RETENTION_SOURCE_ACCESS_R_ENG,
    LEGAL_RD_PORTAL_ORIGINAL_IMAGE_ENG,
    LEGAL_RD_ENROLLMENT_SHARE_ENG,
    LEGAL_RD_ENROLLMENT_CONTINUATION_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENG,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENG,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENG,
    LEGAL_RD_WORK_ROWS_N_ENG,
    LEGAL_RD_WORK_ROWS_R_ENG,
];

/// Record-workspace ENG kinds scope their scheduled fragment to
/// `legal_native.company_id` (not the planner-default `i.company_id`) and
/// their manager slot releases `legal_native.kind`.
const RECORD_ENG_KINDS: [&str; 4] = [
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENG,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENG,
];

/// Work-purchases id-list slot (retire.legal.work-purchases-inlist): the
/// retired variable-length IN-list is ONE comma-joined text bind at
/// position 1 (`source.work_id = ANY(string_to_array(?::text,','))`) in
/// all 14 work kinds (prod here, TRUE-sched/built/eng in their own
/// planners below), so the bind count stays arity-invariant (n-vis 8,
/// r-vis 9) for any n>=1. This ANY rewrite is the slot design instead of
/// a moduleCount-style IN expansion: records caps its generated IN-list
/// at 1..128 and regenerates the statement per arity, while work ids
/// are unbounded, so the only bounds here are token-wise (non-empty,
/// total <=1MiB, token 1..200; see `valid_id_list_text`), mirrored by
/// `validIdListText` in `native-legal-read.ts`.
const WORK_KINDS: [&str; 4] = [
    LEGAL_RD_WORK_ROWS_N_ENF_PROD,
    LEGAL_RD_WORK_ROWS_N_MGR_PROD,
    LEGAL_RD_WORK_ROWS_R_ENF_PROD,
    LEGAL_RD_WORK_ROWS_R_MGR_PROD,
];
/// Built-artifact work kinds: prod ANY templates with the scheduled segment
/// slotted; binds keep the idsText bind at position 1.
const WORK_BUILT_KINDS: [&str; 4] = [
    LEGAL_RD_WORK_ROWS_N_ENF_BUILT,
    LEGAL_RD_WORK_ROWS_N_MGR_BUILT,
    LEGAL_RD_WORK_ROWS_R_ENF_BUILT,
    LEGAL_RD_WORK_ROWS_R_MGR_BUILT,
];

/// Built-artifact knowledge kinds: prod templates with the scheduled
/// segment slotted, scoped to `i.company_id`.
const KNOWLEDGE_BUILT_KINDS: [&str; 4] = [
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_BUILT,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR_BUILT,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF_BUILT,
    LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR_BUILT,
];

/// Work ENG kinds keep the idsText bind at position 1 inside the ENG
/// trailing-bind shape; `plan_eng` validates it token-wise.
const WORK_ENG_KINDS: [&str; 2] = [LEGAL_RD_WORK_ROWS_N_ENG, LEGAL_RD_WORK_ROWS_R_ENG];

/// Executive-metric fragment templates: visibility and purchase segments are
/// planner-reconstructed from trailing fragment binds (stripped on return).
/// Census (retire.legal.remaining-misc-sites): 5 kinds x 2 vis x
/// (open + enf/mgr x prod/built/eng) with label multiplicity = 112 caller
/// shapes (144 planner shapes incl. TRUE-scheduled enf/mgr); no per-shape
/// kinds are exploded.
const METRIC_FRAGMENT_KINDS: [&str; 5] = [
    LEGAL_RD_METRIC_RECORDS,
    LEGAL_RD_METRIC_CONTRACT_VALUE,
    LEGAL_RD_METRIC_EXPOSURE,
    LEGAL_RD_METRIC_OBLIGATIONS,
    LEGAL_RD_METRIC_HOLDS,
];

/// Metric kinds whose template carries a `__LABEL__` slot.
const METRIC_LABEL_KINDS: [&str; 2] = [LEGAL_RD_METRIC_OBLIGATIONS, LEGAL_RD_METRIC_HOLDS];

/// Operations registerRows fragment templates (open + enf). Census
/// (retire.legal.remaining-misc-sites): 12 tables x 2 vis x
/// (open + enf/mgr x prod/built/eng) = 168 caller shapes (216 planner
/// shapes incl. TRUE-scheduled enf/mgr); no per-shape kinds are exploded.
const OPS_FRAGMENT_KINDS: [&str; 2] = [
    LEGAL_RD_OPS_REGISTER_ROWS_OPEN,
    LEGAL_RD_OPS_REGISTER_ROWS_ENF,
];

/// Closed fact-table allow-list for the operations `__TABLE__` slot
/// (byte-equal to the owner `tables` map values, in map order).
const OPS_TABLES: [&str; 12] = [
    "legal_requests",
    "legal_matters",
    "legal_contracts",
    "legal_obligations",
    "legal_compliance",
    "legal_licenses",
    "legal_corporate",
    "legal_ip_assets",
    "legal_privacy",
    "legal_counsel",
    "legal_templates",
    "legal_rules",
];

/// Built-artifact record kinds: prod templates with the scheduled segment
/// slotted, scoped to `legal_native.company_id`.
const RECORD_BUILT_KINDS: [&str; 8] = [
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF_BUILT,
    LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR_BUILT,
];

pub(crate) fn artifact_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.chars().count() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn extract_literal<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    let start = s.find(marker)? + marker.len();
    let rest = &s[start..];
    let stop = rest.find('\'')?;
    Some(&rest[..stop])
}

fn validate_roster_identity(identity: &str) -> bool {
    let Some(rest) = identity.strip_prefix(
        "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=",
    ) else {
        return false;
    };
    const MS_END: &str = " AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (";
    let Some(ms_end) = rest.find(MS_END) else {
        return false;
    };
    let ms_str = &rest[..ms_end];
    let Ok(ms) = ms_str.parse::<u64>() else {
        return false;
    };
    if ms == 0 || ms > 9007199254740991 || ms.to_string() != ms_str {
        return false;
    }
    let Some(entries_str) = rest[ms_end + MS_END.len()..].strip_suffix(")))") else {
        return false;
    };
    let mut rest_entries = entries_str;
    let mut count = 0;
    let mut tokens: Vec<&str> = Vec::new();
    let mut oids: Vec<u64> = Vec::new();
    loop {
        let Some(r1) = rest_entries.strip_prefix("(d.datname='erpx_dev_rust_") else {
            return false;
        };
        let Some(tok_end) = r1.find("' AND d.oid=") else {
            return false;
        };
        let token = &r1[..tok_end];
        if !is_lower_hex(token, 32) || tokens.contains(&token) {
            return false;
        }
        let r2 = &r1[tok_end + "' AND d.oid=".len()..];
        const OID_END: &str = "::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:";
        let Some(oid_end) = r2.find(OID_END) else {
            return false;
        };
        let oid_str = &r2[..oid_end];
        let Ok(oid) = oid_str.parse::<u64>() else {
            return false;
        };
        if oid == 0 || oid > 4294967295 || oid.to_string() != oid_str || oids.contains(&oid) {
            return false;
        }
        let r3 = &r2[oid_end + OID_END.len()..];
        let Some(tok2_end) = r3.find("')") else {
            return false;
        };
        if &r3[..tok2_end] != token {
            return false;
        }
        tokens.push(token);
        oids.push(oid);
        count += 1;
        let after = &r3[tok2_end + 2..];
        if after.is_empty() {
            break;
        }
        let Some(next) = after.strip_prefix(" OR ") else {
            return false;
        };
        rest_entries = next;
    }
    count == 3
}

pub(crate) fn validate_eng_scheduled(scheduled: &str, artifact: &str, subject: &str) -> bool {
    if scheduled.is_empty() || scheduled.chars().count() > 32768 {
        return false;
    }
    const FENCE: &str = "/*erpx-native-engineering-fence*/";
    if scheduled.matches(FENCE).count() > 1 {
        return false;
    }
    let ban_checked = scheduled.replace(FENCE, "");
    if ban_checked.contains(';')
        || ban_checked.contains("--")
        || ban_checked.contains("/*")
        || ban_checked.contains("*/")
    {
        return false;
    }
    const PREFIX: &str = "(SELECT (";
    if !scheduled.starts_with(PREFIX)
        || !scheduled.ends_with(&format!(
            "FROM (SELECT {subject}::text company_id) engineering_subject)"
        ))
    {
        return false;
    }
    let (Some(run), Some(fingerprint), Some(version), Some(manifest)) = (
        extract_literal(scheduled, "engineering.run_id='"),
        extract_literal(scheduled, "engineering.source_fingerprint='"),
        extract_literal(scheduled, "engineering.software_version='"),
        extract_literal(scheduled, "engineering.release_manifest_sha256='"),
    ) else {
        return false;
    };
    if !is_lower_hex(run, 12) || !is_lower_hex(fingerprint, 64) || !is_lower_hex(manifest, 64) {
        return false;
    }
    if version != format!("release-{fingerprint}") || version != artifact {
        return false;
    }
    const ENG_MARKER: &str =
        " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ";
    let Some(eng_idx) = scheduled.find(ENG_MARKER) else {
        return false;
    };
    let db_marker = " OR (current_database() IN (";
    let fence_marker = " OR (/*erpx-native-engineering-fence*/ (";
    let (identity, or_idx) = match (scheduled.find(db_marker), scheduled.find(fence_marker)) {
        (Some(idx), None) if idx < eng_idx => (&scheduled[idx + " OR (".len()..eng_idx], idx),
        (None, Some(idx)) if idx < eng_idx => (&scheduled[idx + " OR (".len()..eng_idx], idx),
        _ => return false,
    };
    if identity.starts_with("current_database() IN (") {
        let expected_identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        if identity != expected_identity {
            return false;
        }
    } else if !validate_roster_identity(identity) {
        return false;
    }
    let accepted = &scheduled[PREFIX.len()..or_idx];
    if !accepted.starts_with(
        "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND ",
    ) {
        return false;
    }
    let expected = format!(
        "(SELECT ({accepted} OR ({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT {subject}::text company_id) engineering_subject)"
    );
    expected == scheduled
}

fn plan_eng(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    let template = legal_read_plan_sql(kind).ok_or_else(invalid)?;
    if template.matches("__ENG_SCHEDULED__").count() != 1 {
        return Err(invalid());
    }
    let binds = template.matches('?').count();
    if values.len() != binds + 2 {
        return Err(invalid());
    }
    let dim = values[binds].as_str().ok_or_else(invalid)?;
    if dim != "enf" && dim != "mgr" {
        return Err(invalid());
    }
    let scheduled = values[binds + 1].as_str().ok_or_else(invalid)?;
    let record = RECORD_ENG_KINDS.contains(&kind);
    let subject = if record {
        "legal_native.company_id"
    } else {
        "i.company_id"
    };
    let binds_ok = if WORK_ENG_KINDS.contains(&kind) {
        binds >= 2
            && valid_read_value(&values[0])
            && valid_id_list_text(&values[1])
            && values[2..binds].iter().all(valid_read_value)
    } else {
        values[..binds].iter().all(valid_read_value)
    };
    if !validate_eng_scheduled(scheduled, artifact, subject) || !binds_ok {
        return Err(invalid());
    }
    let slot = if dim == "mgr" {
        if record {
            format!("({scheduled} OR legal_native.kind IN ('rule','template'))")
        } else {
            format!("({scheduled} OR i.kind IN ('rule','template'))")
        }
    } else {
        scheduled.to_owned()
    };
    Ok(LegalReadStatement {
        sql: template.replace("__ENG_SCHEDULED__", &slot),
        values: values[..binds].to_vec(),
    })
}

fn is_release_stamp(value: &str) -> bool {
    value.strip_prefix("release-").is_some_and(|hex| {
        hex.chars().count() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// Validate one built-artifact scheduled segment by byte-equality against
/// reconstruction from the compiled artifact stamp. Fails closed while the
/// artifact is unbuilt (no valid stamp exists).
pub(crate) fn validate_built_scheduled(scheduled: &str, artifact: &str, subject: &str) -> bool {
    if !is_release_stamp(artifact) {
        return false;
    }
    if scheduled.is_empty() || scheduled.chars().count() > 32768 {
        return false;
    }
    if scheduled.contains(';')
        || scheduled.contains("--")
        || scheduled.contains("/*")
        || scheduled.contains("*/")
    {
        return false;
    }
    let expected = format!(
        "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={subject} AND f.module_id='legal' AND {})",
        BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", artifact)
    );
    scheduled == expected
}

/// Plan one built-artifact template kind. The trailing scheduled bind is
/// validated and stripped; returned binds are the template binds unchanged
/// (work kinds keep their idsText bind at position 1).
fn plan_built(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    let template = legal_read_plan_sql(kind).ok_or_else(invalid)?;
    if template.matches("__BUILT_SCHEDULED__").count() != 1 {
        return Err(invalid());
    }
    let binds = template.matches('?').count();
    if values.len() != binds + 1 {
        return Err(invalid());
    }
    let scheduled = values[binds].as_str().ok_or_else(invalid)?;
    let record = RECORD_BUILT_KINDS.contains(&kind);
    let subject = if record {
        "legal_native.company_id"
    } else {
        "i.company_id"
    };
    if !validate_built_scheduled(scheduled, artifact, subject) {
        return Err(invalid());
    }
    let head = &values[..binds];
    if WORK_BUILT_KINDS.contains(&kind) {
        if head.len() < 2 || !valid_read_value(&head[0]) || !valid_id_list_text(&head[1]) {
            return Err(invalid());
        }
        if !head[2..].iter().all(valid_read_value) {
            return Err(invalid());
        }
    } else if !head.iter().all(valid_read_value) {
        return Err(invalid());
    }
    Ok(LegalReadStatement {
        sql: template.replace("__BUILT_SCHEDULED__", scheduled),
        values: head.to_vec(),
    })
}

/// Metric fragment planner consts (censused byte-exact from the owner
/// helpers): the fixed purchase predicate, the two close visibility
/// fragments, and the unbuilt prod scheduled segment for `i.company_id`.
const METRIC_PROC: &str = r#"EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1))))))"#;
const METRIC_VIS_N: &str = r#"i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?))"#;
const METRIC_VIS_R: &str = r#"i.company_id=? AND (?::text IS NULL OR i.branch_id=?) AND (?::text IS NULL OR i.department_id=?) AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=?)) AND i.kind='request' AND i.created_by=?"#;
const METRIC_PROD_SCHEDULED_I: &str = r#"EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"#;

/// Scheduled-form validation shared by the metric/ops fragment planners:
/// TRUE literal, the unbuilt prod segment byte-equal, the built segment
/// (artifact reconstruction), or the eng segment (ENG validation).
fn valid_fragment_scheduled(scheduled: &str, artifact: &str) -> bool {
    scheduled == "TRUE"
        || scheduled == METRIC_PROD_SCHEDULED_I
        || validate_built_scheduled(scheduled, artifact, "i.company_id")
        || validate_eng_scheduled(scheduled, artifact, "i.company_id")
}

/// Purchase-segment validation shared by the metric/ops fragment planners
/// (retire.legal.next-read-family-21): the segment is `TRUE` (metric open
/// only) or the fixed `METRIC_PROC` predicate plus a validated scheduled
/// tail, in enforced or manager form. Byte-exact here; the TypeScript
/// planner shape-validates the same segment.
fn valid_purchase_segment(segment: &str, allow_true: bool, artifact: &str) -> bool {
    if segment == "TRUE" {
        return allow_true;
    }
    let Some(rest) = segment
        .strip_prefix(METRIC_PROC)
        .and_then(|rest| rest.strip_prefix(" AND "))
    else {
        return false;
    };
    if let Some(scheduled) = rest
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(" OR i.kind IN ('rule','template'))"))
    {
        return valid_fragment_scheduled(scheduled, artifact);
    }
    valid_fragment_scheduled(rest, artifact)
}

/// Runtime-capability fragment kinds (retire.legal.next-read-family-11): the
/// settings probe splices one validated scheduled segment scoped to
/// `runtime_legal_settings.company_id`. The retired TS adapter rendered
/// `scheduledFeaturePredicate('runtime_legal_settings.company_id','legal')`
/// into this slot via the runtime-gate contract; the fixed kinds that
/// replaced it hardcoded `TRUE`, dropping the rollout segment in production.
const RUNTIME_CAPABILITY_KINDS: [&str; 2] =
    [LEGAL_RD_RUNTIME_CAPABILITY, LEGAL_RD_RUNTIME_CAPABILITY_AI];

/// Invitation-share fragment kinds (retire.legal.next-read-family-12): the
/// share lookup embeds the same runtime-settings predicate
/// (`legalRuntimePredicate('i.company_id','invitations')` in the retired TS
/// adapter), so its scheduled slot is scoped to
/// `runtime_legal_settings.company_id` exactly like the capability probe.
/// The open kind's trailing `AND TRUE` and the enforced kind's queued
/// purchase EXISTS are separate fixed segments and stay untouched.
const INVITATION_SHARE_KINDS: [&str; 2] = [
    LEGAL_RD_INVITATION_SHARE,
    LEGAL_RD_INVITATION_SHARE_ENFORCED,
];

/// Portal enforced scheduled kinds (retire.legal.next-read-family-13):
/// `legal_rd_portal_share_enforced`, `legal_rd_portal_shares_enforced` and
/// `legal_rd_portal_snapshot_image_enforced` embed
/// `legalPortalPurchasePredicate('i')`, whose final segment is
/// `scheduledFeaturePredicate('i.company_id','legal')`. The fixed
/// templates hardcoded that segment as `TRUE`, dropping the rollout
/// segment in production; the slot now splices one validated scheduled
/// segment scoped to `i.company_id` (the `METRIC_PROD_SCHEDULED_I`
/// subject), exactly like the metric fragment planner. The open kinds
/// keep their fixed `TRUE` purchase tails.
const PORTAL_ENFORCED_SCHED_KINDS: [&str; 3] = [
    LEGAL_RD_PORTAL_SHARE_ENFORCED,
    LEGAL_RD_PORTAL_SHARES_ENFORCED,
    LEGAL_RD_PORTAL_SNAPSHOT_IMAGE_ENFORCED,
];

/// Read-scope enforced scheduled kinds (retire.legal.next-read-family-14):
/// the service register reads (`legal_rd_service_items|total|counts_*_enf`)
/// and the operations hold preview (`legal_rd_ops_hold_preview_*_enf`) embed
/// `legalReadScope`'s where clause —
/// `${legalItemPurchasePredicate} AND ${legalReleasePredicate}` — whose
/// final segment is the release predicate: `scheduledFeaturePredicate(
/// 'i.company_id','legal')` for ordinary actors, or
/// `(scheduled OR i.kind IN ('rule','template'))` for a branch/department-
/// free `legal.manage` holder. The fixed templates hardcoded that segment
/// as `TRUE`, dropping the rollout segment (and the manager release) in
/// production. The slot now splices one validated scheduled segment scoped
/// to `i.company_id`, reconstructed by dim (`enf`/`mgr`) exactly like the
/// metric/ops fragment planners. The open kinds keep their fixed `TRUE`
/// where tails.
const READ_SCOPE_ENFORCED_SCHED_KINDS: [&str; 8] = [
    LEGAL_RD_SERVICE_ITEMS_N_ENF,
    LEGAL_RD_SERVICE_TOTAL_N_ENF,
    LEGAL_RD_SERVICE_COUNTS_N_ENF,
    LEGAL_RD_SERVICE_ITEMS_R_ENF,
    LEGAL_RD_SERVICE_TOTAL_R_ENF,
    LEGAL_RD_SERVICE_COUNTS_R_ENF,
    LEGAL_RD_OPS_HOLD_PREVIEW_N_ENF,
    LEGAL_RD_OPS_HOLD_PREVIEW_R_ENF,
];

/// Released-item scheduled kinds (retire.legal.next-read-family-17): the
/// purchase released-item probes embed `legalReleasePredicate(actor, 'i')`
/// — the scheduled segment scoped to `i.company_id`, or
/// `(scheduled OR i.kind IN ('rule','template'))` for a
/// branch/department-free manager. The fixed templates hardcoded that
/// segment as `TRUE`, dropping the rollout segment in production. The
/// slot now splices one validated scheduled segment scoped to
/// `i.company_id`; the manager kind keeps its fixed OR tail around the
/// slot.
const RELEASED_ITEM_SCHED_KINDS: [&str; 2] = [
    LEGAL_RD_PURCHASE_RELEASED_ITEM,
    LEGAL_RD_PURCHASE_RELEASED_ITEM_HOLDING_MANAGER,
];

/// Work-rows TRUE scheduled kinds (retire.legal.next-read-family-16):
/// the work register rows embed the purchase EXISTS plus
/// `scheduledFeaturePredicate('i.company_id', 'legal')` — or
/// `(scheduled OR i.kind IN ('rule','template'))` for the manager
/// kinds. The fixed templates hardcoded that segment as `TRUE`; the
/// slot now splices one validated scheduled segment scoped to
/// `i.company_id`. The id-list bind at position 1 keeps its token-wise
/// validation (`plan_work_rows_scheduled`).
const WORK_ROWS_SCHED_KINDS: [&str; 4] = [
    LEGAL_RD_WORK_ROWS_N_ENF,
    LEGAL_RD_WORK_ROWS_N_MGR,
    LEGAL_RD_WORK_ROWS_R_ENF,
    LEGAL_RD_WORK_ROWS_R_MGR,
];

/// Unbuilt prod scheduled segment for the runtime-settings subject (the
/// `METRIC_PROD_SCHEDULED_I` const with its subject substituted).
const RUNTIME_PROD_SCHEDULED: &str = r#"EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=runtime_legal_settings.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"#;

fn valid_runtime_scheduled(scheduled: &str, artifact: &str) -> bool {
    scheduled == "TRUE"
        || scheduled == RUNTIME_PROD_SCHEDULED
        || validate_built_scheduled(scheduled, artifact, "runtime_legal_settings.company_id")
        || validate_eng_scheduled(scheduled, artifact, "runtime_legal_settings.company_id")
}

/// Plan one runtime-settings probe (capability kinds and, since
/// retire.legal.next-read-family-12, the invitation-share kinds, which embed
/// the same settings predicate). Trailing value is the scheduled segment; it
/// is validated against the closed scheduled forms and stripped, so returned
/// binds are the template binds unchanged.
fn plan_runtime_capability(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    plan_scheduled_slot(kind, values, artifact, valid_runtime_scheduled)
}

/// Plan one portal enforced kind (retire.legal.next-read-family-13): same
/// trailing-scheduled splice, but the segment is scoped to `i.company_id`
/// (the portal purchase predicate's subject), so validation is the metric
/// fragment validator (`valid_fragment_scheduled`).
fn plan_portal_enforced_scheduled(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    plan_scheduled_slot(kind, values, artifact, valid_fragment_scheduled)
}

/// Plan one read-scope enforced kind (retire.legal.next-read-family-14):
/// trailing values are `[dim, scheduled]`; the release segment is
/// reconstructed from the validated scheduled form scoped to
/// `i.company_id` (`scheduled` for `enf`, `(scheduled OR i.kind IN
/// ('rule','template'))` for `mgr`), exactly as the retired
/// `legalReleasePredicate` rendered it inline. Returned binds are the
/// template binds unchanged.
fn plan_read_scope_enforced_scheduled(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    let template = legal_read_plan_sql(kind).ok_or_else(invalid)?;
    if template.matches("__SCHED__").count() != 1 {
        return Err(invalid());
    }
    let binds = template.matches('?').count();
    if values.len() != binds + 2 {
        return Err(invalid());
    }
    let dim = values[binds].as_str().ok_or_else(invalid)?;
    let scheduled = values[binds + 1].as_str().ok_or_else(invalid)?;
    if !valid_fragment_scheduled(scheduled, artifact)
        || !values[..binds].iter().all(valid_read_value)
    {
        return Err(invalid());
    }
    let segment = match dim {
        "enf" => scheduled.to_owned(),
        "mgr" => format!("({scheduled} OR i.kind IN ('rule','template'))"),
        _ => return Err(invalid()),
    };
    Ok(LegalReadStatement {
        sql: template.replace("__SCHED__", &segment),
        values: values[..binds].to_vec(),
    })
}

/// Plan one released-item kind (retire.legal.next-read-family-17): same
/// trailing-scheduled splice as the portal enforced kinds, scoped to
/// `i.company_id` (the `legal_items` alias subject), so validation is the
/// metric fragment validator (`valid_fragment_scheduled`).
fn plan_released_item_scheduled(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    plan_scheduled_slot(kind, values, artifact, valid_fragment_scheduled)
}

/// Plan one work-rows TRUE kind (retire.legal.next-read-family-16): same
/// trailing-scheduled splice scoped to `i.company_id`, but the head
/// keeps the work id-list slot validation at position 1 (it exceeds
/// the ordinary read-value bound by design), exactly like the prod
/// `WORK_KINDS` branch.
fn plan_work_rows_scheduled(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    let template = legal_read_plan_sql(kind).ok_or_else(invalid)?;
    if template.matches("__SCHED__").count() != 1 {
        return Err(invalid());
    }
    let binds = template.matches('?').count();
    if binds < 2 || values.len() != binds + 1 {
        return Err(invalid());
    }
    let scheduled = values[binds].as_str().ok_or_else(invalid)?;
    if !valid_fragment_scheduled(scheduled, artifact)
        || !valid_read_value(&values[0])
        || !valid_id_list_text(&values[1])
        || !values[2..binds].iter().all(valid_read_value)
    {
        return Err(invalid());
    }
    Ok(LegalReadStatement {
        sql: template.replace("__SCHED__", scheduled),
        values: values[..binds].to_vec(),
    })
}

/// Shared scheduled-slot planner: the trailing value is validated against
/// the closed scheduled forms for the kind's subject and stripped, so
/// returned binds are the template binds unchanged and the spliced SQL is
/// byte-identical to the retired adapter's inline rendering.
fn plan_scheduled_slot(
    kind: &str,
    values: &[Value],
    artifact: &str,
    valid_scheduled: fn(&str, &str) -> bool,
) -> Result<LegalReadStatement, BusinessError> {
    let template = legal_read_plan_sql(kind).ok_or_else(invalid)?;
    if template.matches("__SCHED__").count() != 1 {
        return Err(invalid());
    }
    let binds = template.matches('?').count();
    if values.len() != binds + 1 {
        return Err(invalid());
    }
    let scheduled = values[binds].as_str().ok_or_else(invalid)?;
    if !valid_scheduled(scheduled, artifact) || !values[..binds].iter().all(valid_read_value) {
        return Err(invalid());
    }
    Ok(LegalReadStatement {
        sql: template.replace("__SCHED__", scheduled),
        values: values[..binds].to_vec(),
    })
}

/// Plan one operations registerRows fragment template. Trailing values are
/// `[tableFragment, visFragment]` (open) or
/// `[tableFragment, visFragment, purchaseSegment]` (enf); they are validated
/// against closed allow-lists / the purchase-segment validator and stripped,
/// so returned binds are the original binds (`[...vis.values, kind]`) unchanged.
fn plan_ops_fragment(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    let template = legal_read_plan_sql(kind).ok_or_else(invalid)?;
    let enf = kind == LEGAL_RD_OPS_REGISTER_ROWS_ENF;
    if template.matches("__TABLE__").count() != 1
        || template.matches("__VISIBILITY__").count() != 1
        || template.matches("__SCHED__").count() != usize::from(enf)
    {
        return Err(invalid());
    }
    let trailing = if enf { 3 } else { 2 };
    if values.len() < trailing {
        return Err(invalid());
    }
    let binds = values.len() - trailing;
    let table = values[binds].as_str().ok_or_else(invalid)?;
    if !OPS_TABLES.contains(&table) {
        return Err(invalid());
    }
    let vis = values[binds + 1].as_str().ok_or_else(invalid)?;
    if vis != METRIC_VIS_N && vis != METRIC_VIS_R {
        return Err(invalid());
    }
    if vis.matches('?').count() + template.matches('?').count() != binds {
        return Err(invalid());
    }
    let purchase = if enf {
        let segment = values[binds + 2].as_str().ok_or_else(invalid)?;
        if !valid_purchase_segment(segment, false, artifact) {
            return Err(invalid());
        }
        segment.to_owned()
    } else {
        String::new()
    };
    if !values[..binds].iter().all(valid_read_value) {
        return Err(invalid());
    }
    let mut sql = template
        .replace("__TABLE__", table)
        .replace("__VISIBILITY__", vis);
    if enf {
        sql = sql.replace("__SCHED__", &purchase);
    }
    Ok(LegalReadStatement {
        sql,
        values: values[..binds].to_vec(),
    })
}

/// Plan one executive-metric fragment template. Trailing values are
/// `[visibilityFragment, purchaseSegment(, label)]`; they are validated
/// against closed allow-lists / the purchase-segment validator and stripped,
/// so the returned binds are the template binds unchanged. The purchase
/// segment is caller-rendered (`TRUE` for open, otherwise the fixed PROC
/// const plus the validated release segment) and byte-validated here.
fn plan_fragment(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<LegalReadStatement, BusinessError> {
    let template = legal_read_plan_sql(kind).ok_or_else(invalid)?;
    if template.matches("__VISIBILITY__").count() != 1 || template.matches("__SCHED__").count() != 1
    {
        return Err(invalid());
    }
    let has_label = METRIC_LABEL_KINDS.contains(&kind);
    if template.matches("__LABEL__").count() != usize::from(has_label) {
        return Err(invalid());
    }
    let template_binds = template.matches('?').count();
    let trailing = if has_label { 3 } else { 2 };
    // Values layout: [originalBinds..., visFragment, purchaseSegment(, label)].
    // Original binds are the visibility binds followed by the template binds
    // (dates/currency), exactly as the retired call site bound them.
    if values.len() < trailing {
        return Err(invalid());
    }
    let binds = values.len() - trailing;
    let vis = values[binds].as_str().ok_or_else(invalid)?;
    if vis != METRIC_VIS_N && vis != METRIC_VIS_R {
        return Err(invalid());
    }
    if vis.matches('?').count() + template_binds != binds {
        return Err(invalid());
    }
    let segment = values[binds + 1].as_str().ok_or_else(invalid)?;
    if !valid_purchase_segment(segment, true, artifact) {
        return Err(invalid());
    }
    let purchase = segment.to_owned();
    let label = if has_label {
        let label = values[binds + 2].as_str().ok_or_else(invalid)?;
        let allowed: &[&str] = if kind == LEGAL_RD_METRIC_OBLIGATIONS {
            &[
                "s.state",
                "coalesce(to_char(to_date(s.due_date,'YYYY-MM-DD'),'YYYY-MM'),'No due date')",
                "s.category",
            ]
        } else {
            &["h.state", "i.kind"]
        };
        if !allowed.contains(&label) {
            return Err(invalid());
        }
        Some(label)
    } else {
        None
    };
    if !values[..binds].iter().all(valid_read_value) {
        return Err(invalid());
    }
    let mut sql = template
        .replace("__VISIBILITY__", vis)
        .replace("__SCHED__", &purchase);
    if let Some(label) = label {
        sql = sql.replace("__LABEL__", label);
    }
    Ok(LegalReadStatement {
        sql,
        values: values[..binds].to_vec(),
    })
}

/// Id-list slot validator: a non-empty comma-joined id list whose every
/// token is a non-empty bounded id (DB-generated ids never contain
/// commas), total <=1MiB. Mirrors `validIdListText` in TypeScript.
fn valid_id_list_text(value: &Value) -> bool {
    let Some(value) = value.as_str() else {
        return false;
    };
    if value.is_empty() || value.chars().count() > 1_048_576 {
        return false;
    }
    value
        .split(',')
        .all(|token| !token.is_empty() && token.chars().count() <= 200)
}

/// Plan one registered Legal read. Only the allow-listed kind and its exact
/// positional payload are accepted; every statement is read-only.
pub fn plan_legal_read(kind: &str, values: &[Value]) -> Result<LegalReadStatement, BusinessError> {
    match kind {
        RD_PACKAGE_OBLIGATIONS => {
            if values.len() != 2 {
                return Err(invalid());
            }
            values[0]
                .as_str()
                .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                .ok_or_else(invalid)?;
            values[1]
                .as_i64()
                .filter(|value| *value >= 0)
                .ok_or_else(invalid)?;
            Ok(LegalReadStatement {
                sql: package_obligation_plan_sql().to_owned(),
                values: values.to_vec(),
            })
        }
        kind if WORK_BUILT_KINDS.contains(&kind)
            || RECORD_BUILT_KINDS.contains(&kind)
            || KNOWLEDGE_BUILT_KINDS.contains(&kind) =>
        {
            plan_built(kind, values, artifact_version())
        }
        kind if METRIC_FRAGMENT_KINDS.contains(&kind) => {
            plan_fragment(kind, values, artifact_version())
        }
        kind if OPS_FRAGMENT_KINDS.contains(&kind) => {
            plan_ops_fragment(kind, values, artifact_version())
        }
        kind if RUNTIME_CAPABILITY_KINDS.contains(&kind) => {
            plan_runtime_capability(kind, values, artifact_version())
        }
        kind if INVITATION_SHARE_KINDS.contains(&kind) => {
            plan_runtime_capability(kind, values, artifact_version())
        }
        kind if PORTAL_ENFORCED_SCHED_KINDS.contains(&kind) => {
            plan_portal_enforced_scheduled(kind, values, artifact_version())
        }
        kind if READ_SCOPE_ENFORCED_SCHED_KINDS.contains(&kind) => {
            plan_read_scope_enforced_scheduled(kind, values, artifact_version())
        }
        kind if RELEASED_ITEM_SCHED_KINDS.contains(&kind) => {
            plan_released_item_scheduled(kind, values, artifact_version())
        }
        kind if WORK_ROWS_SCHED_KINDS.contains(&kind) => {
            plan_work_rows_scheduled(kind, values, artifact_version())
        }
        kind if ENG_KINDS.contains(&kind) => plan_eng(kind, values, artifact_version()),
        kind if WORK_KINDS.contains(&kind) => {
            let sql = legal_read_plan_sql(kind).ok_or_else(invalid)?;
            if values.len() != sql.matches('?').count() || values.len() < 2 {
                return Err(invalid());
            }
            if !valid_read_value(&values[0]) || !valid_id_list_text(&values[1]) {
                return Err(invalid());
            }
            if !values[2..].iter().all(valid_read_value) {
                return Err(invalid());
            }
            Ok(LegalReadStatement {
                sql: sql.to_owned(),
                values: values.to_vec(),
            })
        }
        _ => {
            let sql = legal_read_plan_sql(kind).ok_or_else(invalid)?;
            if values.len() != sql.matches('?').count() || !values.iter().all(valid_read_value) {
                return Err(invalid());
            }
            Ok(LegalReadStatement {
                sql: sql.to_owned(),
                values: values.to_vec(),
            })
        }
    }
}

/// Native-owned caller-unit write contract. Separate from the read and guard
/// registries above (whose read-only invariants stay intact): these are the
/// only statements resolved through the write branch below, mirroring the
/// Projects separate-writes precedent. The TypeScript bridge plans the same
/// JSON contract locally and executes on the caller's open unit; no SQL is
/// ever accepted from a caller and an unknown kind or bind mismatch fails
/// closed. Binds are state/actor/timestamp/reason/id in positional order;
/// the reason bind intentionally allows up to the application limit (4000),
/// unlike the id-scoped read binds.
pub const LEGAL_WRITE_PLAN_SOURCES_JSON: &str = include_str!("legal-write-plan-sources.json");

pub const LEGAL_WRITE_LAW_REVIEW_UPDATE: &str = "legal_write_law_review_update";
pub const LEGAL_WRITE_DOC_REVIEW_UPDATE: &str = "legal_write_doc_review_update";

/// Every fixed write kind in contract order.
pub const LEGAL_WRITE_KINDS: [&str; 2] =
    [LEGAL_WRITE_LAW_REVIEW_UPDATE, LEGAL_WRITE_DOC_REVIEW_UPDATE];

static LEGAL_WRITES: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn legal_writes() -> &'static BTreeMap<String, String> {
    LEGAL_WRITES.get_or_init(|| {
        serde_json::from_str(LEGAL_WRITE_PLAN_SOURCES_JSON)
            .expect("legal write-plan SQL contract must be valid JSON")
    })
}

/// Exact owner statement for one allow-listed fixed write kind.
pub fn legal_write_plan_sql(kind: &str) -> Option<&'static str> {
    legal_writes().get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed fixed write kind.
pub fn legal_write_plan_bind_count(kind: &str) -> Option<usize> {
    legal_write_plan_sql(kind).map(|sql| sql.matches('?').count())
}

fn valid_write_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(value) => !value.is_empty() && value.chars().count() <= 4000,
        Value::Number(value) => value.as_i64().is_some_and(|value| value >= 0),
        _ => false,
    }
}

/// One planned owner write. `sql` is the exact statement the retired TypeScript
/// literal bound and `values` is the positional payload in bind order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalWriteStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

/// Plan one registered Legal write through the write branch only. Read and
/// guard kinds never resolve here, and write kinds never resolve as reads.
pub fn plan_legal_write(
    kind: &str,
    values: &[Value],
) -> Result<LegalWriteStatement, BusinessError> {
    let sql = legal_write_plan_sql(kind).ok_or_else(invalid)?;
    if values.len() != sql.matches('?').count() || !values.iter().all(valid_write_value) {
        return Err(invalid());
    }
    Ok(LegalWriteStatement {
        sql: sql.to_owned(),
        values: values.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};

    /// Feature tables in `featureSpecs` declaration order. Test oracle for the
    /// native-owned contract.
    const FEATURE_TABLES: [&str; 10] = [
        "legal_case_events",
        "legal_compliance_actions",
        "legal_privacy_cases",
        "legal_corporate_actions",
        "legal_ip_actions",
        "legal_counsel_entries",
        "legal_obligation_schedule",
        "legal_custody_events",
        "legal_policy_acknowledgements",
        "legal_intake_questions",
    ];

    fn values(value: Value) -> Vec<Value> {
        value.as_array().cloned().unwrap_or_default()
    }

    fn digest(sql: &str) -> String {
        format!("{:x}", Sha256::digest(sql.as_bytes()))
    }

    #[test]
    fn package_obligations_contract_is_bounded_read_only_and_complete() {
        let sql = package_obligation_plan_sql();
        assert_eq!(
            digest(sql),
            "3fdd9e28883538f8789b109976a8f6075cafc4e63e906cf9eb1e42c2fd787ed7"
        );
        assert_eq!(sql.len(), 6505);
        assert_eq!(sql.matches('?').count(), 2);
        assert!(sql.starts_with(PACKAGE_OBLIGATION_PREFIX));
        assert!(sql.ends_with(" ORDER BY kind,id,fact"));
        for table in FEATURE_TABLES {
            assert_eq!(
                sql.matches(&format!("FROM {table} f")).count(),
                1,
                "{table}"
            );
            assert_eq!(
                sql.matches(&format!("'{table}' kind")).count(),
                1,
                "{table}"
            );
        }
        for kind in [
            "'item'",
            "'hold'",
            "'share'",
            "'executed-review'",
            "'approval'",
            "'ai-job'",
            "'processing-job'",
            "'invitation-job'",
            "'destruction'",
            "'intake-form'",
            "'retention-policy'",
        ] {
            assert!(sql.contains(kind), "{kind}");
        }
        assert_eq!(sql.matches(" UNION ALL ").count(), 20);
        for write in [
            "INSERT INTO",
            "UPDATE ",
            "DELETE FROM",
            "LOCK TABLE",
            "FOR UPDATE",
            "FOR SHARE",
        ] {
            assert!(!sql.contains(write), "{write}");
        }
    }

    #[test]
    fn package_obligations_plan_returns_the_contract_and_binds() {
        let statement = plan_legal_read(
            RD_PACKAGE_OBLIGATIONS,
            &values(json!(["company", 1700000000000i64])),
        )
        .unwrap();
        assert_eq!(statement.sql, package_obligation_plan_sql());
        assert_eq!(
            statement.values,
            vec![json!("company"), json!(1700000000000i64)]
        );
    }

    #[test]
    fn package_obligations_plan_rejects_unknown_kinds_and_invalid_values() {
        assert!(plan_legal_read("legal_other", &values(json!(["company", 1]))).is_err());
        assert!(plan_legal_read(RD_PACKAGE_OBLIGATIONS, &[]).is_err());
        assert!(plan_legal_read(RD_PACKAGE_OBLIGATIONS, &values(json!(["company"]))).is_err());
        assert!(
            plan_legal_read(RD_PACKAGE_OBLIGATIONS, &values(json!(["company", 1, 2]))).is_err()
        );
        assert!(plan_legal_read(RD_PACKAGE_OBLIGATIONS, &values(json!([1, 1]))).is_err());
        assert!(plan_legal_read(RD_PACKAGE_OBLIGATIONS, &values(json!(["", 1]))).is_err());
        assert!(plan_legal_read(RD_PACKAGE_OBLIGATIONS, &values(json!(["company", -1]))).is_err());
        assert!(
            plan_legal_read(RD_PACKAGE_OBLIGATIONS, &values(json!(["x".repeat(201), 1]))).is_err()
        );
    }

    #[test]
    fn fixed_read_contract_is_complete_bounded_and_read_only() {
        assert_eq!(
            digest(LEGAL_READ_PLAN_SOURCES_JSON),
            "86a1e77037d74e0da5870530ae1c7f11dc5544e47976d60789ee4cc31ef5e56a"
        );
        let reads = legal_reads();
        assert_eq!(reads.len(), LEGAL_RD_KINDS.len());
        for kind in LEGAL_RD_KINDS {
            let sql = legal_read_plan_sql(kind).unwrap_or_else(|| panic!("{kind}"));
            assert!(
                sql.starts_with("SELECT ") || sql.starts_with("WITH "),
                "{kind}"
            );
            assert!(!sql.ends_with(';'), "{kind}");
            let binds = legal_read_plan_bind_count(kind).unwrap();
            if [LEGAL_RD_CANONICAL_ATTACHMENT_IMAGE].contains(&kind) {
                assert_eq!(binds, 3, "{kind}");
            } else if [LEGAL_RD_CANONICAL_CURRENT_SCOPE_BASE].contains(&kind) {
                assert_eq!(binds, 19, "{kind}");
            } else if [LEGAL_RD_CANONICAL_CURRENT_SCOPE_AUTH].contains(&kind) {
                assert_eq!(binds, 25, "{kind}");
            } else if [LEGAL_RD_CANONICAL_CURRENT_SCOPE_HR].contains(&kind) {
                assert_eq!(binds, 23, "{kind}");
            } else if [LEGAL_RD_CANONICAL_CURRENT_SCOPE_BOTH].contains(&kind) {
                assert_eq!(binds, 29, "{kind}");
            } else if [LEGAL_RD_VISIBLE_ITEM].contains(&kind) {
                assert_eq!(binds, 7, "{kind}");
            } else if [LEGAL_RD_VISIBLE_ITEM_REQUEST].contains(&kind) {
                assert_eq!(binds, 8, "{kind}");
            } else if [
                LEGAL_RD_DESTRUCTION_DRAIN,
                LEGAL_RD_BACKFILL_ATTACHMENT_DOCUMENTS,
                LEGAL_RD_BACKFILL_ATTACHMENT_EXTERNAL,
                LEGAL_RD_RUNTIME_HEALTH,
                LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_DOCUMENTS,
                LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_FILE_PRESERVATIONS,
                LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_HOLD_TARGETS,
                LEGAL_RD_HOSPITALITY_PROJECTION_LEGAL_HOLDS,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 0, "{kind}");
            } else if [
                LEGAL_RD_PORTAL_SNAPSHOT_IMAGE_OPEN,
                LEGAL_RD_PORTAL_SNAPSHOT_IMAGE_ENFORCED,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 6, "{kind}");
            } else if [LEGAL_RD_SERVICE_ITEMS_N_OPEN, LEGAL_RD_SERVICE_ITEMS_N_ENF].contains(&kind)
            {
                assert_eq!(binds, 17, "{kind}");
            } else if [LEGAL_RD_SERVICE_ITEMS_R_OPEN, LEGAL_RD_SERVICE_ITEMS_R_ENF].contains(&kind)
            {
                assert_eq!(binds, 18, "{kind}");
            } else if [LEGAL_RD_SERVICE_TOTAL_N_OPEN, LEGAL_RD_SERVICE_TOTAL_N_ENF].contains(&kind)
            {
                assert_eq!(binds, 16, "{kind}");
            } else if [LEGAL_RD_SERVICE_TOTAL_R_OPEN, LEGAL_RD_SERVICE_TOTAL_R_ENF].contains(&kind)
            {
                assert_eq!(binds, 17, "{kind}");
            } else if [
                LEGAL_RD_SERVICE_COUNTS_N_OPEN,
                LEGAL_RD_SERVICE_COUNTS_N_ENF,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 6, "{kind}");
            } else if [
                LEGAL_RD_SERVICE_COUNTS_R_OPEN,
                LEGAL_RD_SERVICE_COUNTS_R_ENF,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 7, "{kind}");
            } else if [LEGAL_RD_SERVICE_HOLDS_N].contains(&kind) {
                assert_eq!(binds, 9, "{kind}");
            } else if [LEGAL_RD_SERVICE_HOLDS_R].contains(&kind) {
                assert_eq!(binds, 10, "{kind}");
            } else if [LEGAL_RD_SERVICE_LINKS_N].contains(&kind) {
                assert_eq!(binds, 7, "{kind}");
            } else if [LEGAL_RD_SERVICE_LINKS_R].contains(&kind) {
                assert_eq!(binds, 8, "{kind}");
            } else if [
                LEGAL_RD_OPS_HOLD_PREVIEW_N_OPEN,
                LEGAL_RD_OPS_HOLD_PREVIEW_N_ENF,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 7, "{kind}");
            } else if [
                LEGAL_RD_OPS_HOLD_PREVIEW_R_OPEN,
                LEGAL_RD_OPS_HOLD_PREVIEW_R_ENF,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 8, "{kind}");
            } else if [
                LEGAL_RD_INTEGRATIONS_RECORDS_N_OPEN,
                LEGAL_RD_INTEGRATIONS_RECORDS_N_ENF,
                LEGAL_RD_INTEGRATIONS_RECORDS_N_MGR,
                LEGAL_RD_INTEGRATIONS_RECORDS_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_RECORDS_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 10, "{kind}");
            } else if [
                LEGAL_RD_INTEGRATIONS_RECORDS_R_OPEN,
                LEGAL_RD_INTEGRATIONS_RECORDS_R_ENF,
                LEGAL_RD_INTEGRATIONS_RECORDS_R_MGR,
                LEGAL_RD_INTEGRATIONS_RECORDS_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_RECORDS_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_RECORDS_R_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 11, "{kind}");
            } else if [
                LEGAL_RD_INTEGRATIONS_APPROVALS_N_OPEN,
                LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENF,
                LEGAL_RD_INTEGRATIONS_APPROVALS_N_MGR,
                LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_APPROVALS_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_APPROVALS_N_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 7, "{kind}");
            } else if [
                LEGAL_RD_INTEGRATIONS_APPROVALS_R_OPEN,
                LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENF,
                LEGAL_RD_INTEGRATIONS_APPROVALS_R_MGR,
                LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_APPROVALS_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_APPROVALS_R_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 8, "{kind}");
            } else if [
                LEGAL_RD_INTEGRATIONS_CALENDAR_N_OPEN,
                LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENF,
                LEGAL_RD_INTEGRATIONS_CALENDAR_N_MGR,
                LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_CALENDAR_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_CALENDAR_N_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 13, "{kind}");
            } else if [
                LEGAL_RD_INTEGRATIONS_CALENDAR_R_OPEN,
                LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENF,
                LEGAL_RD_INTEGRATIONS_CALENDAR_R_MGR,
                LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_CALENDAR_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 14, "{kind}");
            } else if [
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_N_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_N_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 7, "{kind}");
            } else if [
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_OPEN,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENF,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_MGR,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENF_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_MGR_PROD,
                LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_COMPLIANCE_ACTION_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_PRIVACY_CASE_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_CORPORATE_ACTION_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_IP_ACTION_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_COUNSEL_ENTRY_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_SCHEDULE_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_CUSTODY_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_POLICY_ACK_R_ENG,
                LEGAL_RD_INTEGRATIONS_TASKS_INTAKE_R_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 8, "{kind}");
            } else if [
                LEGAL_RD_PURCHASE_AUTHORITY_AI,
                LEGAL_RD_PURCHASE_AUTHORITY_APPROVE,
                LEGAL_RD_PURCHASE_AUTHORITY_CREATE,
                LEGAL_RD_PURCHASE_AUTHORITY_DESTROY,
                LEGAL_RD_PURCHASE_AUTHORITY_EDIT,
                LEGAL_RD_PURCHASE_AUTHORITY_HOLD,
                LEGAL_RD_PURCHASE_AUTHORITY_HOLD_RELEASE,
                LEGAL_RD_PURCHASE_AUTHORITY_MANAGE,
                LEGAL_RD_PURCHASE_AUTHORITY_READ,
                LEGAL_RD_PURCHASE_AUTHORITY_REVIEW,
                LEGAL_RD_PURCHASE_AUTHORITY_SHARE,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 6, "{kind}");
            } else if [
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_QC,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 10, "{kind}");
            } else if [
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_QC,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_QC,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG_C,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 9, "{kind}");
            } else if [
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_OPEN,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_OPEN,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENF,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_MGR,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_OPEN,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR,
                LEGAL_RD_EVIDENCE_HOLD_POINT_R_OPEN,
                LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENF,
                LEGAL_RD_EVIDENCE_HOLD_POINT_R_MGR,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENF_PROD,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_MGR_PROD,
                LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENF_PROD,
                LEGAL_RD_EVIDENCE_HOLD_POINT_R_MGR_PROD,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENF_PROD,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_MGR_PROD,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENF_PROD,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_MGR_PROD,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_R_ENG,
                LEGAL_RD_EVIDENCE_HOLD_POINT_R_ENG,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_Q,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG_C,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_Q,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG_C,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_R_ENG,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_R_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 8, "{kind}");
            } else if [
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_OPEN,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_OPEN,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENF,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_MGR,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_OPEN,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR,
                LEGAL_RD_EVIDENCE_HOLD_POINT_N_OPEN,
                LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENF,
                LEGAL_RD_EVIDENCE_HOLD_POINT_N_MGR,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENF_PROD,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_MGR_PROD,
                LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENF_PROD,
                LEGAL_RD_EVIDENCE_HOLD_POINT_N_MGR_PROD,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENF_PROD,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_MGR_PROD,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENF_PROD,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_MGR_PROD,
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG,
                LEGAL_RD_EVIDENCE_HOLD_POINT_N_ENG,
                LEGAL_RD_EVIDENCE_OBLIGATION_SEARCH_N_ENG,
                LEGAL_RD_EVIDENCE_HOLD_SEARCH_N_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 7, "{kind}");
            } else if [
                LEGAL_RD_RETENTION_SOURCE_ACCESS_N,
                LEGAL_RD_RETENTION_SOURCE_ACCESS_N_PROD,
                LEGAL_RD_RETENTION_SOURCE_ACCESS_N_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 7, "{kind}");
            } else if [
                LEGAL_RD_RETENTION_SOURCE_ACCESS_R,
                LEGAL_RD_RETENTION_SOURCE_ACCESS_R_PROD,
                LEGAL_RD_RETENTION_SOURCE_ACCESS_R_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 8, "{kind}");
            } else if [
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_PROD,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR_PROD,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF_PROD,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR_PROD,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENG,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR_BUILT,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF_BUILT,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR_BUILT,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 10, "{kind}");
            } else if [
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF_PROD,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR_PROD,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF_PROD,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR_PROD,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENG,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENG,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF_BUILT,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR_BUILT,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF_BUILT,
                LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR_BUILT,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 11, "{kind}");
            } else if [
                LEGAL_RD_WORK_ROWS_N_ENF,
                LEGAL_RD_WORK_ROWS_N_MGR,
                LEGAL_RD_WORK_ROWS_N_ENF_PROD,
                LEGAL_RD_WORK_ROWS_N_MGR_PROD,
                LEGAL_RD_WORK_ROWS_N_ENF_BUILT,
                LEGAL_RD_WORK_ROWS_N_MGR_BUILT,
                LEGAL_RD_WORK_ROWS_N_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 8, "{kind}");
            } else if [
                LEGAL_RD_WORK_ROWS_R_ENF,
                LEGAL_RD_WORK_ROWS_R_MGR,
                LEGAL_RD_WORK_ROWS_R_ENF_PROD,
                LEGAL_RD_WORK_ROWS_R_MGR_PROD,
                LEGAL_RD_WORK_ROWS_R_ENF_BUILT,
                LEGAL_RD_WORK_ROWS_R_MGR_BUILT,
                LEGAL_RD_WORK_ROWS_R_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 9, "{kind}");
            } else if [
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_OPEN,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_FALSE,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_PROD,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR_PROD,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_BUILT,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR_BUILT,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 7, "{kind}");
            } else if [
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_OPEN,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_FALSE,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF_PROD,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR_PROD,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF_BUILT,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR_BUILT,
                LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENG,
            ]
            .contains(&kind)
            {
                assert_eq!(binds, 8, "{kind}");
            } else if [LEGAL_RD_METRIC_OBLIGATIONS, LEGAL_RD_METRIC_HOLDS].contains(&kind) {
                assert_eq!(binds, 0, "{kind}");
            } else {
                assert!((1..=5).contains(&binds), "{kind}:{binds}");
            }
            for write in [
                "INSERT INTO",
                "UPDATE ",
                "DELETE FROM",
                "LOCK TABLE",
                "FOR UPDATE",
                "FOR SHARE",
                "pg_advisory",
            ] {
                assert!(!sql.contains(write), "{kind}:{write}");
            }
        }
        assert_eq!(
            legal_read_plan_sql(LEGAL_RD_PORTAL_COMMENTS),
            Some(
                "SELECT body,created_at,created_by FROM legal_comments WHERE item_id=? AND document_id=? AND visibility='external' ORDER BY created_at LIMIT 100"
            )
        );
        assert_eq!(
            legal_read_plan_sql(LEGAL_RD_SERVICE_EVENTS),
            Some(
                "SELECT * FROM legal_events WHERE item_id=? ORDER BY created_at DESC,id DESC LIMIT 100"
            )
        );
        assert_eq!(
            legal_read_plan_sql(LEGAL_RD_RETENTION_POLICY),
            Some("SELECT * FROM legal_retention_policies WHERE id=? AND company_id=?")
        );
        assert_eq!(
            legal_read_plan_sql(LEGAL_RD_SIGNING_ENVELOPE),
            Some(
                "SELECT e.*,s.ordinal,s.state signer_state,s.viewed_at FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id WHERE e.id=? AND e.item_id=? AND s.user_id=?"
            )
        );
        assert!(legal_read_plan_sql("legal_rd_unknown").is_none());
        assert!(legal_read_plan_sql(LEGAL_GUARD_LAW_SOURCE_CURRENT).is_none());
    }

    #[test]
    fn guard_contract_is_exact_bounded_and_outside_the_read_registry() {
        assert_eq!(
            digest(LEGAL_GUARD_PLAN_SOURCES_JSON),
            "7b2d6d0f8c438baacf00cd5f08d7290bdaa79f40ba3dd569b2b6f064b9e4fe81"
        );
        let guards = legal_guards();
        assert_eq!(guards.len(), LEGAL_GUARD_KINDS.len());
        for kind in LEGAL_GUARD_KINDS {
            let sql = legal_guard_plan_sql(kind).unwrap_or_else(|| panic!("{kind}"));
            assert!(
                sql.starts_with("EXISTS(")
                    || sql.starts_with("NOT EXISTS(")
                    || sql.starts_with("(SELECT count(*) FROM legal_"),
                "{kind}"
            );
            assert!(!sql.ends_with(';'), "{kind}");
            let binds = sql.matches('?').count();
            if [LEGAL_GUARD_ATTACHMENT_PURCHASE_SOURCE].contains(&kind) {
                assert_eq!(binds, 11, "{kind}");
            } else if [
                LEGAL_GUARD_VISIBLE_ITEM_CURRENT,
                LEGAL_GUARD_VISIBLE_ITEM_CURRENT_EDIT,
                LEGAL_GUARD_VISIBLE_ITEM_REQUEST_CURRENT,
                LEGAL_GUARD_VISIBLE_ITEM_REQUEST_CURRENT_EDIT,
            ]
            .contains(&kind)
            {
                assert!((8..=10).contains(&binds), "{kind}:{binds}");
            } else {
                assert!((1..=6).contains(&binds), "{kind}:{binds}");
            }
            for write in [
                "INSERT INTO",
                "UPDATE ",
                "DELETE FROM",
                "LOCK TABLE",
                "FOR UPDATE",
                "FOR SHARE",
                "pg_advisory",
            ] {
                assert!(!sql.contains(write), "{kind}:{write}");
            }
        }
        assert_eq!(
            legal_guard_plan_sql(LEGAL_GUARD_LAW_SOURCE_CURRENT),
            Some(
                "EXISTS(SELECT 1 FROM legal_law_sources WHERE id=? AND company_id=? AND rule_id=? AND state='active')"
            )
        );
        assert_eq!(
            legal_guard_plan_sql(LEGAL_GUARD_RETENTION_NO_HOLD),
            Some(
                "NOT EXISTS(SELECT 1 FROM legal_hold_targets t JOIN legal_holds h ON h.id=t.hold_id WHERE t.item_id=? AND h.state!='released')"
            )
        );
        assert_eq!(
            legal_guard_plan_sql(LEGAL_GUARD_TRUST_LIMIT),
            Some(
                "(SELECT count(*) FROM legal_trust_material WHERE company_id=? AND state!='retired')<100"
            )
        );
        assert_eq!(
            digest(legal_guard_plan_sql(LEGAL_GUARD_REFERENCE_LIMIT).unwrap()),
            "f099d28bb897c5dbbeed1051872f06d36dfc8da2ba71480a476b7e8cc62879fa"
        );
        assert_eq!(
            digest(legal_guard_plan_sql(LEGAL_GUARD_PROCESSING_RATE).unwrap()),
            "c92162eb5bcc1fd24f8a65fbadfcec4e1532bac1de86d79d7dd252b719433f23"
        );
        assert_eq!(
            digest(legal_guard_plan_sql(LEGAL_GUARD_AI_LIMIT).unwrap()),
            "3801dfd1e80cf2281dc9a2c8d538d487df04116671167755f5ac10022a39c495"
        );
        assert_eq!(
            digest(legal_guard_plan_sql(LEGAL_GUARD_EXECUTED_CURRENT).unwrap()),
            "0cb2b88336ed2c0a415911e856db8ab1e80f47ef3e188177b50a83f4d7b6f60f"
        );
        assert_eq!(
            legal_guard_plan_sql(LEGAL_GUARD_EXECUTED_CURRENT)
                .unwrap()
                .matches('?')
                .count(),
            6
        );
        assert!(
            plan_legal_read(
                LEGAL_GUARD_LAW_SOURCE_CURRENT,
                &values(json!(["x", "y", "z"]))
            )
            .is_err()
        );
        assert!(legal_guard_plan_sql("legal_guard_unknown").is_none());
    }

    #[test]
    fn guard_planner_plans_all_kinds_and_fails_closed() {
        // Seed proof: JSON key sets equal the Rust kind arrays and the three
        // registries stay pairwise disjoint.
        let guard_keys: std::collections::BTreeSet<&str> =
            legal_guards().keys().map(String::as_str).collect();
        let guard_array: std::collections::BTreeSet<&str> =
            LEGAL_GUARD_KINDS.iter().copied().collect();
        assert_eq!(guard_keys, guard_array);
        let read_keys: std::collections::BTreeSet<&str> =
            legal_reads().keys().map(String::as_str).collect();
        assert_eq!(
            read_keys,
            LEGAL_RD_KINDS
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
        );
        let write_keys: std::collections::BTreeSet<&str> =
            legal_writes().keys().map(String::as_str).collect();
        assert_eq!(
            write_keys,
            LEGAL_WRITE_KINDS
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
        );
        assert!(guard_keys.is_disjoint(&read_keys));
        assert!(guard_keys.is_disjoint(&write_keys));
        assert!(read_keys.is_disjoint(&write_keys));

        // Every kind plans with synthesized binds at its stored ? count, the
        // returned sql is byte-identical, and the bind-count helper agrees.
        let mut histogram: std::collections::BTreeMap<usize, usize> =
            std::collections::BTreeMap::new();
        for kind in LEGAL_GUARD_KINDS {
            let sql = legal_guard_plan_sql(kind).unwrap_or_else(|| panic!("{kind}"));
            assert!(sql.len() <= 20_000, "{kind}");
            assert!(!is_write_sql(sql), "{kind}");
            let binds = sql.matches('?').count();
            assert_eq!(legal_guard_plan_bind_count(kind), Some(binds), "{kind}");
            *histogram.entry(binds).or_insert(0) += 1;
            let synthesized: Vec<Value> = (0..binds).map(|i| json!(format!("id-{i}"))).collect();
            let planned = plan_legal_guard(kind, &synthesized).unwrap_or_else(|_| panic!("{kind}"));
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.values, synthesized, "{kind}");
        }
        assert_eq!(
            histogram,
            std::collections::BTreeMap::from([
                (1, 7),
                (2, 12),
                (3, 7),
                (4, 3),
                (6, 2),
                (8, 1),
                (9, 2),
                (10, 1),
                (11, 1),
            ])
        );
        assert_eq!(
            legal_guard_plan_bind_count(LEGAL_GUARD_ATTACHMENT_PURCHASE_SOURCE),
            Some(11)
        );
        // Null binds pass, mirroring bindsOk.
        let nulls = vec![Value::Null; 3];
        assert!(plan_legal_guard(LEGAL_GUARD_LAW_SOURCE_CURRENT, &nulls).is_ok());

        // Unknown kind, read kind, and write kind never resolve as guards.
        assert!(plan_legal_guard("legal_guard_unknown", &[]).is_err());
        assert!(plan_legal_guard(LEGAL_RD_PORTAL_ITEM, &values(json!(["x"]))).is_err());
        assert!(plan_legal_guard(LEGAL_WRITE_LAW_REVIEW_UPDATE, &values(json!(["x"]))).is_err());
        assert!(legal_guard_plan_bind_count("legal_guard_unknown").is_none());

        // Bind-count mismatches fail closed (one short, one over).
        assert!(
            plan_legal_guard(LEGAL_GUARD_LAW_SOURCE_CURRENT, &values(json!(["a", "b"]))).is_err()
        );
        assert!(
            plan_legal_guard(
                LEGAL_GUARD_LAW_SOURCE_CURRENT,
                &values(json!(["a", "b", "c", "d"]))
            )
            .is_err()
        );

        // Each invalid bind class fails closed in the first slot.
        for bad in [
            json!(""),
            json!("x".repeat(201)),
            json!(-1),
            json!(1.5),
            json!(true),
            json!(["x"]),
            json!({"x": 1}),
        ] {
            let mut binds = values(json!(["a", "b", "c"]));
            binds[0] = bad;
            assert!(
                plan_legal_guard(LEGAL_GUARD_LAW_SOURCE_CURRENT, &binds).is_err(),
                "{binds:?}"
            );
        }
        // Boundary binds pass: 200-char string and zero.
        let mut binds = values(json!(["a", "b", "c"]));
        binds[0] = json!("x".repeat(200));
        assert!(plan_legal_guard(LEGAL_GUARD_LAW_SOURCE_CURRENT, &binds).is_ok());
        binds[0] = json!(0);
        assert!(plan_legal_guard(LEGAL_GUARD_LAW_SOURCE_CURRENT, &binds).is_ok());

        // The WRITE-pattern mirror fires on each pattern class.
        for write in [
            "INSERT INTO t VALUES (?)",
            "insert into t values (?)",
            "DELETE FROM t WHERE id=?",
            "UPDATE t SET x=?",
            "LOCK TABLE t",
            "SELECT 1 FROM t FOR UPDATE",
            "SELECT 1 FROM t FOR SHARE",
            "SELECT pg_advisory_lock(?)",
        ] {
            assert!(is_write_sql(write), "{write}");
        }
    }

    #[test]
    fn write_contract_is_exact_bounded_and_outside_the_read_and_guard_registries() {
        assert_eq!(
            digest(LEGAL_WRITE_PLAN_SOURCES_JSON),
            "d38f15b0db4d9603c929dcd5dbee1a16ec40726b058a0e4ac9afcbb6e51313ea"
        );
        let writes = legal_writes();
        assert_eq!(writes.len(), LEGAL_WRITE_KINDS.len());
        assert_eq!(
            legal_write_plan_sql(LEGAL_WRITE_LAW_REVIEW_UPDATE),
            Some(
                "UPDATE legal_law_revisions SET state=?,reviewed_by=?,reviewed_at=?,review_reason=?,version=version+1 WHERE id=?"
            )
        );
        assert_eq!(
            legal_write_plan_sql(LEGAL_WRITE_DOC_REVIEW_UPDATE),
            Some(
                "UPDATE legal_text_reviews SET state=?,reviewed_by=?,reviewed_at=?,review_reason=?,version=version+1 WHERE id=?"
            )
        );
        for kind in LEGAL_WRITE_KINDS {
            let sql = legal_write_plan_sql(kind).unwrap_or_else(|| panic!("{kind}"));
            assert!(sql.starts_with("UPDATE legal_"), "{kind}");
            assert!(!sql.ends_with(';'), "{kind}");
            assert_eq!(sql.matches('?').count(), 5, "{kind}");
            assert_eq!(legal_write_plan_bind_count(kind), Some(5), "{kind}");
            // The registries stay disjoint: writes never resolve as reads or
            // guards, and no read/guard kind resolves as a write.
            assert!(legal_read_plan_sql(kind).is_none(), "{kind}");
            assert!(legal_guard_plan_sql(kind).is_none(), "{kind}");
            assert!(
                plan_legal_read(kind, &values(json!(["approved", "u", 1, "ok", "id"]))).is_err(),
                "{kind}"
            );
        }
        assert!(plan_legal_write(LEGAL_RD_PORTAL_ITEM, &values(json!(["x"]))).is_err());
        assert!(plan_legal_write(LEGAL_GUARD_TRUST_LIMIT, &values(json!(["x"]))).is_err());
        assert!(legal_write_plan_sql("legal_write_unknown").is_none());
        let planned = plan_legal_write(
            LEGAL_WRITE_LAW_REVIEW_UPDATE,
            &values(json!([
                "approved",
                "user",
                1700000000000i64,
                "reason",
                "rev"
            ])),
        )
        .unwrap();
        assert_eq!(
            planned.sql,
            legal_write_plan_sql(LEGAL_WRITE_LAW_REVIEW_UPDATE).unwrap()
        );
        assert_eq!(planned.values.len(), 5);
        assert!(
            plan_legal_write(LEGAL_WRITE_LAW_REVIEW_UPDATE, &values(json!(["approved"]))).is_err()
        );
        assert!(
            plan_legal_write(
                LEGAL_WRITE_LAW_REVIEW_UPDATE,
                &values(json!(["approved", "user", 1, "ok", "id", "extra"]))
            )
            .is_err()
        );
        assert!(
            plan_legal_write(
                LEGAL_WRITE_LAW_REVIEW_UPDATE,
                &values(json!(["approved", "user", 1, true, "id"]))
            )
            .is_err()
        );
    }

    #[test]
    fn work_any_plan_collapses_the_id_list_to_one_text_bind() {
        let long_ids = (0..40)
            .map(|i| format!("id-{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let planned = plan_legal_read(
            LEGAL_RD_WORK_ROWS_N_ENF,
            &values(json!([
                "user", long_ids, "c", "b", "b", "d", "d", "user", "TRUE"
            ])),
        )
        .unwrap();
        assert_eq!(
            planned.sql,
            legal_read_plan_sql(LEGAL_RD_WORK_ROWS_N_ENF)
                .unwrap()
                .replace("__SCHED__", "TRUE")
        );
        assert!(
            planned
                .sql
                .contains("source.work_id = ANY(string_to_array(?::text,','))")
        );
        assert_eq!(planned.values.len(), 8);
        // Empty tokens, empty list, oversized tokens and wrong arity fail closed.
        for bad in [
            json!(["user", "", "c", "b", "b", "d", "d", "user", "TRUE"]),
            json!(["user", "a,,b", "c", "b", "b", "d", "d", "user", "TRUE"]),
            json!(["user", "a,", "c", "b", "b", "d", "d", "user", "TRUE"]),
            json!([
                "user",
                "x".repeat(201),
                "c",
                "b",
                "b",
                "d",
                "d",
                "user",
                "TRUE"
            ]),
            json!(["user", 7, "c", "b", "b", "d", "d", "user", "TRUE"]),
            json!(["user", "a,b"]),
            json!(["user", "a,b", "c", "b", "b", "d", "d", "user"]),
        ] {
            assert!(
                plan_legal_read(LEGAL_RD_WORK_ROWS_N_ENF, &values(bad.clone())).is_err(),
                "{bad}"
            );
        }
        assert!(
            plan_legal_read(
                LEGAL_RD_WORK_ROWS_R_ENF_PROD,
                &values(json!([
                    "user", "a,b", "c", "b", "b", "d", "d", "user", "user"
                ]))
            )
            .is_ok()
        );
    }

    #[test]
    fn work_any_slot_is_arity_invariant_across_all_purchase_shapes() {
        // Slot design (retire.legal.work-purchases-inlist): ONE comma-joined
        // text bind at position 1 for every work kind, so bind count and
        // statement are invariant for any n>=1 (sampled 1..500, past the
        // records moduleCount-style 1..128 IN-expansion cap) across all
        // 14 purchase shapes: {n,r}x{enf,mgr}x{TRUE,prod,built} + ENG.
        let ids = |n: usize| {
            (0..n)
                .map(|i| format!("id-{i}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let binds = |kind: &str, ids: &str| {
            let mut v = values(json!(["user", ids, "c", "b", "b", "d", "d", "user"]));
            if kind.contains("_r_") {
                v.push(json!("user"));
            }
            v
        };
        let width = |kind: &str| if kind.contains("_r_") { 9 } else { 8 };
        for n in [1usize, 2, 50, 51, 500] {
            for kind in WORK_KINDS {
                let planned = plan_legal_read(kind, &binds(kind, &ids(n))).unwrap();
                assert_eq!(
                    planned.sql,
                    legal_read_plan_sql(kind).unwrap(),
                    "{kind} n={n}"
                );
                assert_eq!(planned.values.len(), width(kind), "{kind} n={n}");
                assert_eq!(planned.values[1], json!(ids(n)), "{kind} n={n}");
            }
        }
        // Built shapes: scheduled spliced, trailing bind stripped.
        let stamp = format!("release-{}", "f".repeat(64));
        let scheduled_i = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        for n in [1usize, 50, 500] {
            for kind in WORK_BUILT_KINDS {
                let mut v = binds(kind, &ids(n));
                v.push(json!(scheduled_i));
                let planned = plan_built(kind, &v, &stamp).unwrap();
                assert_eq!(planned.values.len(), width(kind), "{kind} n={n}");
                assert_eq!(planned.values[1], json!(ids(n)), "{kind} n={n}");
                assert!(
                    planned
                        .sql
                        .contains("source.work_id = ANY(string_to_array(?::text,','))"),
                    "{kind}"
                );
                assert!(!planned.sql.contains("__BUILT_SCHEDULED__"), "{kind}");
            }
        }
        // ENG shapes: [dim, scheduled] trailing binds stripped.
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let scheduled_eng = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        for n in [1usize, 50, 500] {
            for kind in WORK_ENG_KINDS {
                let mut v = binds(kind, &ids(n));
                v.push(json!("enf"));
                v.push(json!(scheduled_eng));
                let planned = plan_eng(kind, &v, &artifact).unwrap();
                assert_eq!(planned.values.len(), width(kind), "{kind} n={n}");
                assert_eq!(planned.values[1], json!(ids(n)), "{kind} n={n}");
                assert!(
                    planned
                        .sql
                        .contains("source.work_id = ANY(string_to_array(?::text,','))"),
                    "{kind}"
                );
                assert!(!planned.sql.contains("__ENG_SCHEDULED__"), "{kind}");
            }
        }
        // Slot bounds fail closed in every family: empty list, empty
        // tokens, oversized token, oversized total (>1MiB), non-string.
        let oversized_total = vec!["x".repeat(200); 6000].join(",");
        for bad in ["", "a,,b", "a,", ",a"] {
            let mut v = binds(LEGAL_RD_WORK_ROWS_N_ENF, bad);
            v.push(json!("TRUE"));
            assert!(
                plan_legal_read(LEGAL_RD_WORK_ROWS_N_ENF, &v).is_err(),
                "{bad:?}"
            );
            v = binds(LEGAL_RD_WORK_ROWS_R_ENF_PROD, bad);
            assert!(
                plan_legal_read(LEGAL_RD_WORK_ROWS_R_ENF_PROD, &v).is_err(),
                "{bad:?}"
            );
            v = binds(LEGAL_RD_WORK_ROWS_N_ENF_BUILT, bad);
            v.push(json!(scheduled_i));
            assert!(
                plan_built(LEGAL_RD_WORK_ROWS_N_ENF_BUILT, &v, &stamp).is_err(),
                "{bad:?}"
            );
            v = binds(LEGAL_RD_WORK_ROWS_R_ENG, bad);
            v.push(json!("enf"));
            v.push(json!(scheduled_eng));
            assert!(
                plan_eng(LEGAL_RD_WORK_ROWS_R_ENG, &v, &artifact).is_err(),
                "{bad:?}"
            );
        }
        let mut v = binds(LEGAL_RD_WORK_ROWS_N_ENF, &"x".repeat(201));
        v.push(json!("TRUE"));
        assert!(plan_legal_read(LEGAL_RD_WORK_ROWS_N_ENF, &v).is_err());
        v = binds(LEGAL_RD_WORK_ROWS_N_ENF, &"x".repeat(200));
        v.push(json!("TRUE"));
        assert!(plan_legal_read(LEGAL_RD_WORK_ROWS_N_ENF, &v).is_ok());
        v = binds(LEGAL_RD_WORK_ROWS_N_ENF, &oversized_total);
        v.push(json!("TRUE"));
        assert!(plan_legal_read(LEGAL_RD_WORK_ROWS_N_ENF, &v).is_err());
        v[1] = json!(7);
        assert!(plan_legal_read(LEGAL_RD_WORK_ROWS_N_ENF, &v).is_err());
    }

    #[test]
    fn record_workspace_eng_plan_scopes_scheduled_to_legal_native() {
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let scheduled_record = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT legal_native.company_id::text company_id) engineering_subject)"
        );
        let scheduled_i =
            scheduled_record.replace("legal_native.company_id::text", "i.company_id::text");
        let binds = json!([
            "row",
            "c",
            "b",
            "b",
            "d",
            "d",
            "user",
            "asg",
            "user",
            "legal_counsel"
        ]);
        let artifact = format!("release-{fp}");
        let mut enf = binds.as_array().unwrap().clone();
        enf.push(json!("enf"));
        enf.push(json!(scheduled_record));
        let planned =
            plan_eng(LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG, &enf, &artifact).unwrap();
        assert!(
            planned.sql.contains(&scheduled_record),
            "enf slot substituted"
        );
        assert!(!planned.sql.contains("__ENG_SCHEDULED__"));
        let mut mgr = binds.as_array().unwrap().clone();
        mgr.push(json!("mgr"));
        mgr.push(json!(scheduled_record));
        let planned_mgr =
            plan_eng(LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG, &mgr, &artifact).unwrap();
        assert!(
            planned_mgr.sql.contains(&format!(
                "({scheduled_record} OR legal_native.kind IN ('rule','template'))"
            )),
            "mgr slot releases legal_native.kind"
        );
        // The i-scoped scheduled fragment must not validate for record kinds,
        // and the record-scoped fragment must not validate for i-scoped kinds.
        let mut wrong = binds.as_array().unwrap().clone();
        wrong.push(json!("enf"));
        wrong.push(json!(scheduled_i));
        assert!(
            plan_eng(
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG,
                &wrong,
                &artifact
            )
            .is_err()
        );
        let mut rec_on_i = vec![
            json!("share"),
            json!(1700000000000i64),
            json!("enf"),
            json!(scheduled_record),
        ];
        assert!(plan_eng(LEGAL_RD_ENROLLMENT_SHARE_ENG, &rec_on_i, &artifact).is_err());
        rec_on_i[3] = json!(scheduled_i);
        assert!(plan_eng(LEGAL_RD_ENROLLMENT_SHARE_ENG, &rec_on_i, &artifact).is_ok());
    }

    #[test]
    fn record_workspace_prod_static_and_eng_dim_flag_kinds_plan_exactly() {
        // Census (retire.legal.record-prodeng-guards): the guard is fully
        // native — 8 base TRUE + 8 prod static + 4 eng dim-flag + 8 built
        // kinds — with no fill fallback; unmatched shapes fail closed in
        // the TS dispatch. This pins the prod-static and eng dim-flag
        // families across every dimension, not one representative kind.
        let binds = |width: usize| {
            values(json!(
                (0..width).map(|i| format!("b{i}")).collect::<Vec<_>>()
            ))
        };
        // Prod static kinds: complete fixed statements (no trailing binds),
        // FALSE-tail scheduled segment scoped to legal_native.company_id.
        for (kind, width) in [
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_PROD, 10),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_MGR_PROD, 10),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENF_PROD, 10),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_MGR_PROD, 10),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENF_PROD, 11),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_MGR_PROD, 11),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENF_PROD, 11),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_MGR_PROD, 11),
        ] {
            let planned_binds = binds(width);
            let planned = plan_legal_read(kind, &planned_binds).unwrap();
            assert_eq!(planned.sql, legal_read_plan_sql(kind).unwrap(), "{kind}");
            assert_eq!(planned.values, planned_binds, "{kind}");
            assert!(
                planned.sql.contains(
                    "FROM company_feature_rollouts f WHERE f.company_id=legal_native.company_id AND f.module_id='legal'"
                ) && planned.sql.contains("AND FALSE ELSE"),
                "{kind}"
            );
            let mut short = planned_binds.clone();
            short.pop();
            assert!(plan_legal_read(kind, &short).is_err(), "{kind}");
            let mut long = planned_binds;
            long.push(json!("extra"));
            assert!(plan_legal_read(kind, &long).is_err(), "{kind}");
        }
        // Eng dim-flag kinds: [id, ...scope, dim, scheduled] trailing binds;
        // the dim bind selects the manager release clause over
        // legal_native.kind, and both trailing binds are stripped.
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let scheduled_record = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT legal_native.company_id::text company_id) engineering_subject)"
        );
        let scheduled_i =
            scheduled_record.replace("legal_native.company_id::text", "i.company_id::text");
        let artifact = format!("release-{fp}");
        for (kind, width) in [
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG, 10),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_N_FALSE_ENG, 10),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_R_TRUE_ENG, 11),
            (LEGAL_RD_RECORD_WORKSPACE_GUARD_R_FALSE_ENG, 11),
        ] {
            let base = binds(width);
            let mut enf = base.clone();
            enf.push(json!("enf"));
            enf.push(json!(scheduled_record));
            let planned = plan_eng(kind, &enf, &artifact).unwrap();
            assert_eq!(planned.values, base, "{kind}");
            assert!(planned.sql.contains(&scheduled_record), "{kind} enf slot");
            assert!(
                !planned
                    .sql
                    .contains("legal_native.kind IN ('rule','template')"),
                "{kind} enf"
            );
            assert!(!planned.sql.contains("__ENG_SCHEDULED__"), "{kind}");
            let mut mgr = base.clone();
            mgr.push(json!("mgr"));
            mgr.push(json!(scheduled_record));
            let planned_mgr = plan_eng(kind, &mgr, &artifact).unwrap();
            assert_eq!(planned_mgr.values.len(), width, "{kind}");
            assert!(
                planned_mgr.sql.contains(&format!(
                    "({scheduled_record} OR legal_native.kind IN ('rule','template'))"
                )),
                "{kind} mgr slot"
            );
            // Bogus dim flags and i-scoped scheduled fragments fail closed.
            let mut bogus = base.clone();
            bogus.push(json!("open"));
            bogus.push(json!(scheduled_record));
            assert!(plan_eng(kind, &bogus, &artifact).is_err(), "{kind} dim");
            let mut wrong = base;
            wrong.push(json!("enf"));
            wrong.push(json!(scheduled_i));
            assert!(plan_eng(kind, &wrong, &artifact).is_err(), "{kind} scope");
        }
    }

    #[test]
    fn built_plan_assembles_the_analytic_census_and_fails_closed() {
        let stamp = format!("release-{}", "f".repeat(64));
        let scheduled = |subject: &str| {
            format!(
                "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={subject} AND f.module_id='legal' AND {})",
                BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
            )
        };
        // Record built assembly matches the analytic census concrete SQL.
        let mut record_values = values(json!([
            "row",
            "c",
            "b",
            "b",
            "d",
            "d",
            "user",
            "asg",
            "user",
            "legal_counsel"
        ]));
        record_values.push(json!(scheduled("legal_native.company_id")));
        let planned = plan_built(
            LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
            &record_values,
            &stamp,
        )
        .unwrap();
        assert_eq!(
            digest(&planned.sql),
            "6a4306cd3e1c67a79652c4bdb673b6dc6fcb9b69acff3126357059ecd6e2e385"
        );
        assert_eq!(planned.values.len(), 10);
        assert!(!planned.sql.contains("__BUILT_SCHEDULED__"));
        // Work built assembly (idsText bind preserved at position 1).
        let mut work_values = values(json!(["user", "a,b,c", "c", "b", "b", "d", "d", "user"]));
        work_values.push(json!(scheduled("i.company_id")));
        let planned_work =
            plan_built(LEGAL_RD_WORK_ROWS_N_ENF_BUILT, &work_values, &stamp).unwrap();
        assert_eq!(
            digest(&planned_work.sql),
            "60e2af1997f6985501d80688e2f3822660d9ee3ef8f9b04ebed18acdebb764cd"
        );
        assert_eq!(planned_work.values.len(), 8);
        // Wrong stamp: scheduled built for a different artifact stamp fails.
        let other = format!("release-{}", "e".repeat(64));
        let wrong = scheduled("legal_native.company_id").replace(&stamp, &other);
        let mut wrong_values = values(json!([
            "row",
            "c",
            "b",
            "b",
            "d",
            "d",
            "user",
            "asg",
            "user",
            "legal_counsel"
        ]));
        wrong_values.push(json!(wrong));
        assert!(
            plan_built(
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
                &wrong_values,
                &stamp
            )
            .is_err()
        );
        // Injection and malformed stamps fail closed.
        let mut injected = scheduled("legal_native.company_id");
        injected.push_str("; DROP TABLE legal_items");
        let mut injected_values = values(json!([
            "row",
            "c",
            "b",
            "b",
            "d",
            "d",
            "user",
            "asg",
            "user",
            "legal_counsel"
        ]));
        injected_values.push(json!(injected));
        assert!(
            plan_built(
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
                &injected_values,
                &stamp
            )
            .is_err()
        );
        assert!(
            plan_built(
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
                &record_values,
                "release-XYZ"
            )
            .is_err()
        );
        // Unbuilt artifact: built kinds fail closed through the public planner
        // and through an explicit unbuilt artifact parameter.
        assert!(
            plan_legal_read(
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
                &record_values
            )
            .is_err()
        );
        assert!(
            plan_built(
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
                &record_values,
                "unbuilt"
            )
            .is_err()
        );
        // Wrong subject: i-scoped scheduled must not validate for record kinds.
        let mut wrong_subject = values(json!([
            "row",
            "c",
            "b",
            "b",
            "d",
            "d",
            "user",
            "asg",
            "user",
            "legal_counsel"
        ]));
        wrong_subject.push(json!(scheduled("i.company_id")));
        assert!(
            plan_built(
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENF_BUILT,
                &wrong_subject,
                &stamp
            )
            .is_err()
        );
    }

    #[test]
    fn knowledge_and_work_eng_built_assembly_matches_census() {
        let stamp = format!("release-{}", "f".repeat(64));
        let scheduled_built_i = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        // Knowledge built assembly matches the analytic census concrete SQL.
        let mut kb = values(json!(["doc", "c", "b", "b", "d", "d", "user"]));
        kb.push(json!(scheduled_built_i));
        let planned_kb = plan_built(
            LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_BUILT,
            &kb,
            &stamp,
        )
        .unwrap();
        assert_eq!(
            digest(&planned_kb.sql),
            "42199725e7fa3f60c5db63b88cee40c2c53031021ad89da50e12d6ca73a26e32"
        );
        assert_eq!(planned_kb.values.len(), 7);
        // Knowledge ENG: producer-form scheduled (subject i) validates, mgr slot releases i.kind.
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let scheduled_eng = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let mut ke = values(json!(["doc", "c", "b", "b", "d", "d", "user"]));
        ke.push(json!("mgr"));
        ke.push(json!(scheduled_eng));
        let planned_ke =
            plan_eng(LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENG, &ke, &artifact).unwrap();
        assert!(planned_ke.sql.contains(&format!(
            "({scheduled_eng} OR i.kind IN ('rule','template'))"
        )));
        assert_eq!(planned_ke.values.len(), 7);
        // Work ENG: long idsText bind validates token-wise inside the ENG shape.
        let long_ids = (0..30)
            .map(|i| format!("id-{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut we = values(json!(["user", long_ids, "c", "b", "b", "d", "d", "user"]));
        we.push(json!("enf"));
        we.push(json!(scheduled_eng));
        let planned_we = plan_eng(LEGAL_RD_WORK_ROWS_N_ENG, &we, &artifact).unwrap();
        assert_eq!(planned_we.values.len(), 8);
        assert!(
            planned_we
                .sql
                .contains("source.work_id = ANY(string_to_array(?::text,','))")
        );
        we[1] = json!("a,,b");
        assert!(plan_eng(LEGAL_RD_WORK_ROWS_N_ENG, &we, &artifact).is_err());
    }

    #[test]
    fn producer_form_scheduled_validates_for_each_eng_family() {
        // Direct composition of scheduledFeaturePredicate's eng form:
        // `(SELECT (${accepted} OR ${engineering}) FROM (SELECT ${expr}::text company_id) engineering_subject)`
        // with accepted=EXISTS(...) and engineering=(${identity} AND EXISTS(...)).
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let scheduled = |subject: &str| {
            format!(
                "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT {subject}::text company_id) engineering_subject)"
            )
        };
        let binds = |n: usize| (0..n).map(|i| json!(format!("b{i}"))).collect::<Vec<_>>();
        let with_trailing = |n: usize, dim: &str, sched: &str| {
            let mut v = binds(n);
            v.push(json!(dim));
            v.push(json!(sched));
            v
        };
        let sched_i = scheduled("i.company_id");
        // Integrations family: enf and mgr dims.
        let enf = plan_eng(
            LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG,
            &with_trailing(10, "enf", &sched_i),
            &artifact,
        )
        .unwrap();
        assert!(enf.sql.contains(&sched_i));
        let mgr = plan_eng(
            LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG,
            &with_trailing(10, "mgr", &sched_i),
            &artifact,
        )
        .unwrap();
        assert!(
            mgr.sql
                .contains(&format!("({sched_i} OR i.kind IN ('rule','template'))"))
        );
        // Enrollment + continuation families.
        assert!(
            plan_eng(
                LEGAL_RD_ENROLLMENT_SHARE_ENG,
                &with_trailing(2, "enf", &sched_i),
                &artifact
            )
            .is_ok()
        );
        assert!(
            plan_eng(
                LEGAL_RD_ENROLLMENT_CONTINUATION_ENG,
                &with_trailing(3, "enf", &sched_i),
                &artifact
            )
            .is_ok()
        );
        // Evidence + retention families.
        assert!(
            plan_eng(
                LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG,
                &with_trailing(7, "enf", &sched_i),
                &artifact
            )
            .is_ok()
        );
        assert!(
            plan_eng(
                LEGAL_RD_RETENTION_SOURCE_ACCESS_N_ENG,
                &with_trailing(7, "enf", &sched_i),
                &artifact
            )
            .is_ok()
        );
        // Record family scopes the subject to legal_native.
        assert!(
            plan_eng(
                LEGAL_RD_RECORD_WORKSPACE_GUARD_N_TRUE_ENG,
                &with_trailing(10, "enf", &scheduled("legal_native.company_id")),
                &artifact
            )
            .is_ok()
        );
        // The old double-paren fixture form is rejected for every family.
        let double_paren = sched_i.replacen("(SELECT (", "(SELECT ((", 1);
        for (kind, n) in [
            (LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG, 10),
            (LEGAL_RD_ENROLLMENT_SHARE_ENG, 2),
            (LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG, 7),
        ] {
            assert!(
                plan_eng(kind, &with_trailing(n, "enf", &double_paren), &artifact).is_err(),
                "{kind} must reject double-paren scheduled"
            );
        }
    }

    #[test]
    fn metric_fragment_plan_assembles_census_forms_and_rejects_garbage() {
        let stamp = format!("release-{}", "f".repeat(64));
        let built_i = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let eng_artifact = format!("release-{fp}");
        let eng_i = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let vis_n_vals = json!(["c", "b", "b", "d", "d", "user"]);
        let vis_r_vals = json!(["c", "b", "b", "d", "d", "user", "user"]);
        let mut with = |mut binds: Vec<Value>, trailing: Vec<Value>| {
            binds.extend(trailing);
            binds
        };
        // records n open
        let mut nv = vis_n_vals.as_array().unwrap().clone();
        nv.push(json!(1767225600000i64));
        nv.push(json!(1767312000000i64));
        let v = with(nv, vec![json!(METRIC_VIS_N), json!("TRUE")]);
        let planned = plan_fragment(LEGAL_RD_METRIC_RECORDS, &v, &stamp).unwrap();
        assert_eq!(
            digest(&planned.sql),
            "66658ade6550b3c9ab884af27079fe29e39c846c11bb226d7a8a71188c2504ed"
        );
        assert_eq!(planned.values.len(), 8);
        // records r mgr prod
        let mut rv = vis_r_vals.as_array().unwrap().clone();
        rv.push(json!(1767225600000i64));
        rv.push(json!(1767312000000i64));
        rv.push(json!(METRIC_VIS_R));
        rv.push(json!(format!(
            "{METRIC_PROC} AND ({METRIC_PROD_SCHEDULED_I} OR i.kind IN ('rule','template'))"
        )));
        let planned = plan_fragment(LEGAL_RD_METRIC_RECORDS, &rv, &stamp).unwrap();
        assert_eq!(
            digest(&planned.sql),
            "d7acec0664a45834d399ece3a25dd377d3ac877e8aba4198825873a4d7936fde"
        );
        assert_eq!(planned.values.len(), 9);
        // contract n enf built
        let mut cv = vis_n_vals.as_array().unwrap().clone();
        cv.push(json!(1767225600000i64));
        cv.push(json!(1767312000000i64));
        cv.push(json!("THB"));
        cv.push(json!(METRIC_VIS_N));
        cv.push(json!(format!("{METRIC_PROC} AND {built_i}")));
        let planned = plan_fragment(LEGAL_RD_METRIC_CONTRACT_VALUE, &cv, &stamp).unwrap();
        assert_eq!(
            digest(&planned.sql),
            "25521c5ad8584d2f887b5d6395e95c3e5ed2c7ebde2425c1459bea53fbfa8d16"
        );
        // obligations r mgr eng-db + coalesce label
        let mut ov = vis_r_vals.as_array().unwrap().clone();
        ov.push(json!(METRIC_VIS_R));
        ov.push(json!(format!(
            "{METRIC_PROC} AND ({eng_i} OR i.kind IN ('rule','template'))"
        )));
        ov.push(json!(
            "coalesce(to_char(to_date(s.due_date,'YYYY-MM-DD'),'YYYY-MM'),'No due date')"
        ));
        let planned = plan_fragment(LEGAL_RD_METRIC_OBLIGATIONS, &ov, &eng_artifact).unwrap();
        assert_eq!(
            digest(&planned.sql),
            "2283650e52906cf800e7b717bb1e3be3e01a7f1baf2c986e28eaa4ace5194113"
        );
        assert_eq!(planned.values.len(), 7);
        // holds n open i.kind label
        let mut hv = vis_n_vals.as_array().unwrap().clone();
        hv.push(json!(METRIC_VIS_N));
        hv.push(json!("TRUE"));
        hv.push(json!("i.kind"));
        let planned = plan_fragment(LEGAL_RD_METRIC_HOLDS, &hv, &stamp).unwrap();
        assert_eq!(
            digest(&planned.sql),
            "be5e59ccf83958acdf9682012e55b4305d1fff34c733a51af6ceca61950da2e0"
        );
        // Rejections: wrong visibility fragment, garbage segment, bogus
        // segment, wrong label, bare prod scheduled as segment.
        let mut bad = hv.clone();
        bad[6] = json!("i.company_id=?");
        assert!(plan_fragment(LEGAL_RD_METRIC_HOLDS, &bad, &stamp).is_err());
        let mut bad = hv.clone();
        bad[7] = json!("TRUE; DROP TABLE legal_items");
        assert!(plan_fragment(LEGAL_RD_METRIC_HOLDS, &bad, &stamp).is_err());
        let mut bad = hv.clone();
        bad[7] = json!("bogus");
        assert!(plan_fragment(LEGAL_RD_METRIC_HOLDS, &bad, &stamp).is_err());
        let mut bad = hv.clone();
        bad[8] = json!("h.state; DROP");
        assert!(plan_fragment(LEGAL_RD_METRIC_HOLDS, &bad, &stamp).is_err());
        let mut bad = hv.clone();
        bad[7] = json!(METRIC_PROD_SCHEDULED_I);
        assert!(plan_fragment(LEGAL_RD_METRIC_HOLDS, &bad, &stamp).is_err());
    }

    #[test]
    fn ops_fragment_plan_assembles_all_216_census_combos() {
        let stamp = format!("release-{}", "f".repeat(64));
        let built_i = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let eng_artifact = format!("release-{fp}");
        let eng_i = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let direct = |table: &str, vis: &str, purchase: &str| {
            format!(
                "SELECT i.*,t.data FROM legal_items i JOIN {table} t ON t.item_id=i.id WHERE {vis} AND {purchase} AND i.kind=? ORDER BY i.id LIMIT 10001"
            )
        };
        let vis_cases: [(&str, Vec<Value>); 2] = [
            (
                METRIC_VIS_N,
                values(json!(["c", "b", "b", "d", "d", "user"])),
            ),
            (
                METRIC_VIS_R,
                values(json!(["c", "b", "b", "d", "d", "user", "user"])),
            ),
        ];
        let mut checks = 0;
        for table in OPS_TABLES {
            for (vis_sql, vis_vals) in &vis_cases {
                // open form
                {
                    let mut v = vis_vals.clone();
                    v.push(json!("request"));
                    v.push(json!(table));
                    v.push(json!(vis_sql));
                    let planned =
                        plan_ops_fragment(LEGAL_RD_OPS_REGISTER_ROWS_OPEN, &v, &stamp).unwrap();
                    assert_eq!(planned.sql, direct(table, vis_sql, "TRUE"), "{table} open");
                    assert_eq!(planned.values.len(), vis_vals.len() + 1);
                    checks += 1;
                }
                for dim in ["enf", "mgr"] {
                    for (sched, _label) in [
                        ("TRUE", "TRUE"),
                        (METRIC_PROD_SCHEDULED_I, "prod"),
                        (built_i.as_str(), "built"),
                        (eng_i.as_str(), "eng"),
                    ] {
                        let artifact = if sched == eng_i.as_str() {
                            &eng_artifact
                        } else {
                            &stamp
                        };
                        let release = if dim == "mgr" {
                            format!("({sched} OR i.kind IN ('rule','template'))")
                        } else {
                            sched.to_owned()
                        };
                        let purchase = format!("{METRIC_PROC} AND {release}");
                        let mut v = vis_vals.clone();
                        v.push(json!("request"));
                        v.push(json!(table));
                        v.push(json!(vis_sql));
                        v.push(json!(purchase));
                        let planned =
                            plan_ops_fragment(LEGAL_RD_OPS_REGISTER_ROWS_ENF, &v, artifact)
                                .unwrap_or_else(|_| panic!("{table} {dim} {sched:.20}"));
                        assert_eq!(
                            planned.sql,
                            direct(table, vis_sql, &purchase),
                            "{table} {dim}"
                        );
                        assert_eq!(planned.values.len(), vis_vals.len() + 1);
                        checks += 1;
                    }
                }
            }
        }
        assert_eq!(checks, 12 * 2 * 9);
        // Representative census sha pins.
        let open_sha = {
            let mut v2 = values(json!(["c", "b", "b", "d", "d", "user", "request"]));
            v2.push(json!("legal_requests"));
            v2.push(json!(METRIC_VIS_N));
            digest(
                &plan_ops_fragment(LEGAL_RD_OPS_REGISTER_ROWS_OPEN, &v2, &stamp)
                    .unwrap()
                    .sql,
            )
        };
        assert_eq!(
            open_sha,
            "d0e47a2c5702ee7c760975852de9140ca3490c5fde81a382ad65c089c6a73672"
        );
        // Rejections: unknown table, wrong vis, bogus segment, garbage segment.
        let base = || {
            let mut v = values(json!(["c", "b", "b", "d", "d", "user", "request"]));
            v.push(json!("legal_requests"));
            v.push(json!(METRIC_VIS_N));
            v.push(json!(format!("{METRIC_PROC} AND TRUE")));
            v
        };
        let mut bad = base();
        bad[7] = json!("legal_evil");
        assert!(plan_ops_fragment(LEGAL_RD_OPS_REGISTER_ROWS_ENF, &bad, &stamp).is_err());
        let mut bad = base();
        bad[8] = json!("i.id=?");
        assert!(plan_ops_fragment(LEGAL_RD_OPS_REGISTER_ROWS_ENF, &bad, &stamp).is_err());
        let mut bad = base();
        bad[9] = json!("bogus");
        assert!(plan_ops_fragment(LEGAL_RD_OPS_REGISTER_ROWS_ENF, &bad, &stamp).is_err());
        let mut bad = base();
        bad[9] = json!(format!("{METRIC_PROC} AND TRUE; DROP TABLE legal_items"));
        assert!(plan_ops_fragment(LEGAL_RD_OPS_REGISTER_ROWS_ENF, &bad, &stamp).is_err());
        assert!(plan_ops_fragment(LEGAL_RD_OPS_REGISTER_ROWS_OPEN, &base(), &stamp).is_err());
    }

    #[test]
    fn metric_fragment_plan_assembles_all_112_caller_shapes() {
        // Fragment/composition census (retire.legal.remaining-misc-sites):
        // 5 kinds x 2 vis x (open + enf/mgr x prod/built/eng scheduled),
        // with label multiplicity (obligations 3, holds 2) = 112 caller
        // shapes. The planner additionally accepts TRUE-scheduled enf/mgr
        // (32 more shapes, 144 total), counted separately. Expected SQL is
        // the template spliced with the validated fragments.
        let stamp = format!("release-{}", "f".repeat(64));
        let built_i = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let eng_artifact = format!("release-{fp}");
        let eng_i = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let vis_cases: [(&str, Vec<Value>); 2] = [
            (
                METRIC_VIS_N,
                values(json!(["c", "b", "b", "d", "d", "user"])),
            ),
            (
                METRIC_VIS_R,
                values(json!(["c", "b", "b", "d", "d", "user", "user"])),
            ),
        ];
        let dates = vec![json!(1767225600000i64), json!(1767312000000i64)];
        let mut dated = dates.clone();
        dated.push(json!("THB"));
        let kind_cases: Vec<(&str, Vec<Value>, Vec<Option<&str>>)> = vec![
            (LEGAL_RD_METRIC_RECORDS, dates.clone(), vec![None]),
            (LEGAL_RD_METRIC_CONTRACT_VALUE, dated.clone(), vec![None]),
            (LEGAL_RD_METRIC_EXPOSURE, dated, vec![None]),
            (
                LEGAL_RD_METRIC_OBLIGATIONS,
                vec![],
                vec![
                    Some("s.state"),
                    Some(
                        "coalesce(to_char(to_date(s.due_date,'YYYY-MM-DD'),'YYYY-MM'),'No due date')",
                    ),
                    Some("s.category"),
                ],
            ),
            (
                LEGAL_RD_METRIC_HOLDS,
                vec![],
                vec![Some("h.state"), Some("i.kind")],
            ),
        ];
        // (scheduled, artifact, caller-reachable)
        let sched_cases: [(&str, &str, bool); 4] = [
            ("TRUE", stamp.as_str(), false),
            (METRIC_PROD_SCHEDULED_I, stamp.as_str(), true),
            (built_i.as_str(), stamp.as_str(), true),
            (eng_i.as_str(), eng_artifact.as_str(), true),
        ];
        let mut caller_checks = 0usize;
        let mut total_checks = 0usize;
        for (kind, extra, labels) in &kind_cases {
            let template = legal_read_plan_sql(kind).unwrap();
            for (vis_sql, vis_vals) in &vis_cases {
                for label in labels {
                    let mut original = vis_vals.clone();
                    original.extend(extra.iter().cloned());
                    let splice = |purchase: &str| {
                        let mut sql = template
                            .replace("__VISIBILITY__", vis_sql)
                            .replace("__SCHED__", purchase);
                        if let Some(label) = label {
                            sql = sql.replace("__LABEL__", label);
                        }
                        sql
                    };
                    // open: TRUE purchase only.
                    {
                        let mut v = original.clone();
                        v.push(json!(vis_sql));
                        v.push(json!("TRUE"));
                        if let Some(label) = label {
                            v.push(json!(label));
                        }
                        let planned = plan_fragment(kind, &v, &stamp).unwrap();
                        assert_eq!(planned.sql, splice("TRUE"), "{kind} open");
                        assert_eq!(planned.values, original, "{kind} open binds");
                        caller_checks += 1;
                        total_checks += 1;
                    }
                    for dim in ["enf", "mgr"] {
                        for (sched, artifact, caller) in &sched_cases {
                            let purchase = if dim == "mgr" {
                                format!(
                                    "{METRIC_PROC} AND ({sched} OR i.kind IN ('rule','template'))"
                                )
                            } else {
                                format!("{METRIC_PROC} AND {sched}")
                            };
                            let mut v = original.clone();
                            v.push(json!(vis_sql));
                            v.push(json!(purchase));
                            if let Some(label) = label {
                                v.push(json!(label));
                            }
                            let planned = plan_fragment(kind, &v, artifact)
                                .unwrap_or_else(|_| panic!("{kind} {dim} {sched:.20}"));
                            assert_eq!(planned.sql, splice(&purchase), "{kind} {dim}");
                            assert_eq!(planned.values, original, "{kind} {dim} binds");
                            total_checks += 1;
                            if *caller {
                                caller_checks += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(caller_checks, 112);
        assert_eq!(total_checks, 144);
        // Rejections beyond the representative test: bare prod scheduled
        // as segment, garbage segment, bogus label, wrong vis.
        let mut bad = values(json!(["c", "b", "b", "d", "d", "user", 1, 2]));
        bad.push(json!(METRIC_VIS_N));
        bad.push(json!(METRIC_PROD_SCHEDULED_I));
        assert!(plan_fragment(LEGAL_RD_METRIC_RECORDS, &bad, &stamp).is_err());
        let tail = bad.len();
        bad[tail - 1] = json!(format!("{METRIC_PROC} AND TRUE; DROP TABLE legal_items"));
        assert!(plan_fragment(LEGAL_RD_METRIC_RECORDS, &bad, &stamp).is_err());
        let mut bad_label = values(json!(["c", "b", "b", "d", "d", "user"]));
        bad_label.push(json!(METRIC_VIS_N));
        bad_label.push(json!("TRUE"));
        bad_label.push(json!("i.id"));
        assert!(plan_fragment(LEGAL_RD_METRIC_HOLDS, &bad_label, &stamp).is_err());
    }

    #[test]
    fn knowledge_prod_and_eng_shapes_plan_exactly() {
        // Census (retire.legal.remaining-misc-sites): 4 prod static kinds +
        // 2 eng kinds x {enf,mgr} dims = 8 prod/eng purchase shapes, all
        // native with no fill fallback; unmatched shapes fail closed.
        let binds = |width: usize| {
            (0..width)
                .map(|i| json!(format!("b{i}")))
                .collect::<Vec<_>>()
        };
        for kind in [
            LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENF_PROD,
            LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_MGR_PROD,
            LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENF_PROD,
            LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_MGR_PROD,
        ] {
            let width = legal_read_plan_sql(kind).unwrap().matches('?').count();
            let planned_binds = binds(width);
            let planned = plan_legal_read(kind, &planned_binds).unwrap();
            assert_eq!(planned.sql, legal_read_plan_sql(kind).unwrap(), "{kind}");
            assert_eq!(planned.values, planned_binds, "{kind}");
            assert!(
                planned
                    .sql
                    .contains("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'")
                    && planned.sql.contains("AND FALSE ELSE"),
                "{kind} prod FALSE tail"
            );
            let mut short = planned_binds.clone();
            short.pop();
            assert!(plan_legal_read(kind, &short).is_err(), "{kind}");
            let mut long = planned_binds;
            long.push(json!("extra"));
            assert!(plan_legal_read(kind, &long).is_err(), "{kind}");
        }
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let scheduled_i = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let scheduled_wrong = scheduled_i.replace(
            "SELECT i.company_id::text company_id",
            "SELECT legal_native.company_id::text company_id",
        );
        for kind in [
            LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_N_ENG,
            LEGAL_RD_KNOWLEDGE_DOCUMENT_AVAILABLE_R_ENG,
        ] {
            let width = legal_read_plan_sql(kind).unwrap().matches('?').count();
            let base = binds(width);
            for dim in ["enf", "mgr"] {
                let mut v = base.clone();
                v.push(json!(dim));
                v.push(json!(scheduled_i));
                let planned = plan_eng(kind, &v, &artifact).unwrap();
                assert_eq!(planned.values, base, "{kind} {dim} binds");
                assert!(!planned.sql.contains("__ENG_SCHEDULED__"), "{kind} {dim}");
                if dim == "mgr" {
                    assert!(
                        planned
                            .sql
                            .contains(&format!("({scheduled_i} OR i.kind IN ('rule','template'))")),
                        "{kind} mgr slot"
                    );
                } else {
                    assert!(planned.sql.contains(&scheduled_i), "{kind} enf slot");
                }
            }
            let mut bogus = base.clone();
            bogus.push(json!("open"));
            bogus.push(json!(scheduled_i));
            assert!(plan_eng(kind, &bogus, &artifact).is_err(), "{kind} dim");
            let mut wrong = base;
            wrong.push(json!("enf"));
            wrong.push(json!(scheduled_wrong));
            assert!(plan_eng(kind, &wrong, &artifact).is_err(), "{kind} scope");
        }
    }

    #[test]
    fn runtime_capability_fragment_plans_the_scheduled_forms_and_fails_closed() {
        // retire.legal.next-read-family-11: the settings probe restores the
        // scheduled segment the retired TS adapter rendered through
        // `legalRuntimePredicate('?',capability)` (scheduledFeaturePredicate
        // scoped to `runtime_legal_settings.company_id`). TRUE keeps the
        // dev byte shape the fixed kinds carried; every other reachable
        // producer form splices byte-exactly, and all else fails closed.
        let stamp = format!("release-{}", "f".repeat(64));
        let built = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=runtime_legal_settings.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let eng = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT runtime_legal_settings.company_id::text company_id) engineering_subject)"
        );
        let eng_wrong_subject = eng.replace(
            "SELECT runtime_legal_settings.company_id::text company_id",
            "SELECT i.company_id::text company_id",
        );
        for kind in RUNTIME_CAPABILITY_KINDS {
            let template = legal_read_plan_sql(kind).unwrap();
            assert_eq!(template.matches("__SCHED__").count(), 1, "{kind}");
            assert_eq!(template.matches('?').count(), 1, "{kind}");
            // TRUE: byte-identical to the retired fixed template.
            let dev =
                plan_runtime_capability(kind, &values(json!(["company-1", "TRUE"])), "unbuilt")
                    .unwrap();
            assert_eq!(
                dev.values,
                values(json!(["company-1"])),
                "{kind} TRUE binds"
            );
            assert_eq!(
                dev.sql,
                template.replace("__SCHED__", "TRUE"),
                "{kind} TRUE sql"
            );
            assert!(
                dev.sql.ends_with("AND TRUE)"),
                "{kind} TRUE tail: {}",
                dev.sql
            );
            if kind == LEGAL_RD_RUNTIME_CAPABILITY_AI {
                assert!(
                    dev.sql
                        .contains("runtime_legal_settings.ai_enabled AND TRUE"),
                    "{kind} ai segment"
                );
            }
            // Unbuilt prod segment for the runtime subject splices exactly.
            let prod = plan_runtime_capability(
                kind,
                &values(json!(["company-1", RUNTIME_PROD_SCHEDULED])),
                "unbuilt",
            )
            .unwrap();
            assert_eq!(
                prod.sql,
                template.replace("__SCHED__", RUNTIME_PROD_SCHEDULED),
                "{kind} prod sql"
            );
            assert_eq!(
                prod.values,
                values(json!(["company-1"])),
                "{kind} prod binds"
            );
            // Built segment validates only against its own artifact stamp.
            let built_planned =
                plan_runtime_capability(kind, &values(json!(["company-1", &built])), &stamp)
                    .unwrap();
            assert_eq!(
                built_planned.sql,
                template.replace("__SCHED__", &built),
                "{kind} built sql"
            );
            assert!(
                plan_runtime_capability(kind, &values(json!(["company-1", &built])), "unbuilt")
                    .is_err(),
                "{kind} built must fail closed under the unbuilt artifact"
            );
            // Eng segment validates against the engineering artifact.
            let eng_planned =
                plan_runtime_capability(kind, &values(json!(["company-1", &eng])), &artifact)
                    .unwrap();
            assert_eq!(
                eng_planned.sql,
                template.replace("__SCHED__", &eng),
                "{kind} eng sql"
            );
            // Fail-closed rejections: unreachable/false forms, wrong scopes,
            // separator smuggling, missing trailing segment, extra binds.
            for bad in [
                "FALSE".to_owned(),
                "TRUE; DROP TABLE legal_settings".to_owned(),
                METRIC_PROD_SCHEDULED_I.to_owned(),
                eng_wrong_subject.clone(),
                String::new(),
            ] {
                assert!(
                    plan_runtime_capability(kind, &values(json!(["company-1", &bad])), &artifact)
                        .is_err(),
                    "{kind} must reject scheduled {bad}"
                );
            }
            assert!(
                plan_runtime_capability(kind, &values(json!(["company-1"])), "unbuilt").is_err(),
                "{kind} missing scheduled"
            );
            assert!(
                plan_runtime_capability(
                    kind,
                    &values(json!(["company-1", "TRUE", "extra"])),
                    "unbuilt"
                )
                .is_err(),
                "{kind} extra bind"
            );
            assert!(
                plan_runtime_capability(kind, &values(json!(["", "TRUE"])), "unbuilt").is_err(),
                "{kind} empty company bind"
            );
            // The public entry point (compiled artifact = unbuilt) accepts
            // the TRUE and unbuilt-prod forms the TS producer emits in dev.
            assert!(plan_legal_read(kind, &values(json!(["company-1", "TRUE"]))).is_ok());
            assert!(
                plan_legal_read(kind, &values(json!(["company-1", RUNTIME_PROD_SCHEDULED])))
                    .is_ok()
            );
            assert!(
                plan_legal_read(kind, &values(json!(["company-1", &built]))).is_err(),
                "{kind} built must fail closed in the unbuilt artifact"
            );
        }
    }

    #[test]
    fn invitation_share_fragment_plans_the_scheduled_forms_and_fails_closed() {
        // retire.legal.next-read-family-12: the share lookup embeds
        // `legalRuntimePredicate('i.company_id','invitations')`, whose
        // scheduled segment is scoped to `runtime_legal_settings.company_id`
        // like the capability probe. TRUE keeps the dev byte shape the fixed
        // kinds carried (open kind keeps its trailing purchase `AND TRUE`;
        // enforced kind keeps its queued purchase EXISTS); prod/built/eng
        // splice byte-exactly and all else fails closed.
        let stamp = format!("release-{}", "f".repeat(64));
        let built = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=runtime_legal_settings.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let eng = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT runtime_legal_settings.company_id::text company_id) engineering_subject)"
        );
        let eng_wrong_subject = eng.replace(
            "SELECT runtime_legal_settings.company_id::text company_id",
            "SELECT i.company_id::text company_id",
        );
        let payload = |scheduled: &str| values(json!(["share-1", 1700000000000i64, scheduled]));
        for kind in INVITATION_SHARE_KINDS {
            let template = legal_read_plan_sql(kind).unwrap();
            assert_eq!(template.matches("__SCHED__").count(), 1, "{kind}");
            assert_eq!(template.matches('?').count(), 2, "{kind}");
            assert!(
                template.contains("runtime_legal_settings.enabled AND __SCHED__)"),
                "{kind} scheduled slot"
            );
            let dev = plan_runtime_capability(kind, &payload("TRUE"), "unbuilt").unwrap();
            assert_eq!(
                dev.values,
                values(json!(["share-1", 1700000000000i64])),
                "{kind} TRUE binds"
            );
            assert_eq!(
                dev.sql,
                template.replace("__SCHED__", "TRUE"),
                "{kind} TRUE sql"
            );
            assert!(
                dev.sql.contains("runtime_legal_settings.enabled AND TRUE)"),
                "{kind} TRUE settings segment"
            );
            if kind == LEGAL_RD_INVITATION_SHARE {
                assert!(dev.sql.ends_with("AND TRUE"), "{kind} open purchase tail");
            } else {
                assert!(
                    dev.sql.contains("legal_queued_clock"),
                    "{kind} enforced queued purchase"
                );
            }
            let prod =
                plan_runtime_capability(kind, &payload(RUNTIME_PROD_SCHEDULED), "unbuilt").unwrap();
            assert_eq!(
                prod.sql,
                template.replace("__SCHED__", RUNTIME_PROD_SCHEDULED),
                "{kind} prod sql"
            );
            assert_eq!(
                prod.values,
                values(json!(["share-1", 1700000000000i64])),
                "{kind} prod binds"
            );
            let built_planned = plan_runtime_capability(kind, &payload(&built), &stamp).unwrap();
            assert_eq!(
                built_planned.sql,
                template.replace("__SCHED__", &built),
                "{kind} built sql"
            );
            assert!(
                plan_runtime_capability(kind, &payload(&built), "unbuilt").is_err(),
                "{kind} built must fail closed under the unbuilt artifact"
            );
            let eng_planned = plan_runtime_capability(kind, &payload(&eng), &artifact).unwrap();
            assert_eq!(
                eng_planned.sql,
                template.replace("__SCHED__", &eng),
                "{kind} eng sql"
            );
            for bad in [
                "FALSE".to_owned(),
                "TRUE; DROP TABLE legal_settings".to_owned(),
                METRIC_PROD_SCHEDULED_I.to_owned(),
                eng_wrong_subject.clone(),
                String::new(),
            ] {
                assert!(
                    plan_runtime_capability(kind, &payload(&bad), &artifact).is_err(),
                    "{kind} must reject scheduled {bad}"
                );
            }
            assert!(
                plan_runtime_capability(
                    kind,
                    &values(json!(["share-1", 1700000000000i64])),
                    "unbuilt"
                )
                .is_err(),
                "{kind} missing scheduled"
            );
            assert!(
                plan_runtime_capability(
                    kind,
                    &values(json!(["share-1", 1700000000000i64, "TRUE", "extra"])),
                    "unbuilt"
                )
                .is_err(),
                "{kind} extra bind"
            );
            assert!(
                plan_runtime_capability(
                    kind,
                    &values(json!(["", 1700000000000i64, "TRUE"])),
                    "unbuilt"
                )
                .is_err(),
                "{kind} empty share bind"
            );
            assert!(
                plan_runtime_capability(kind, &values(json!(["share-1", -1, "TRUE"])), "unbuilt")
                    .is_err(),
                "{kind} negative expiry bind"
            );
            assert!(plan_legal_read(kind, &payload("TRUE")).is_ok());
            assert!(plan_legal_read(kind, &payload(RUNTIME_PROD_SCHEDULED)).is_ok());
            assert!(
                plan_legal_read(kind, &payload(&built)).is_err(),
                "{kind} built must fail closed in the unbuilt artifact"
            );
        }
    }

    #[test]
    fn portal_enforced_scheduled_plans_the_scheduled_forms_and_fails_closed() {
        // retire.legal.next-read-family-13: the portal enforced kinds embed
        // `legalPortalPurchasePredicate('i')`, whose final segment is
        // `scheduledFeaturePredicate('i.company_id','legal')`. The fixed
        // templates hardcoded TRUE there; the slot now splices one validated
        // scheduled segment scoped to `i.company_id`. TRUE keeps the dev
        // byte shape; prod/built/eng splice byte-exactly and all else, in
        // particular the runtime-settings subject forms, fails closed.
        let stamp = format!("release-{}", "f".repeat(64));
        let built = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let eng = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let eng_wrong_subject = eng.replace(
            "SELECT i.company_id::text company_id",
            "SELECT runtime_legal_settings.company_id::text company_id",
        );
        let cases: [(&str, Vec<Value>); 3] = [
            (
                LEGAL_RD_PORTAL_SHARE_ENFORCED,
                values(json!(["share-1", "a@b.c", "user-1", 1700000000000i64])),
            ),
            (
                LEGAL_RD_PORTAL_SHARES_ENFORCED,
                values(json!(["a@b.c", "user-1", 1700000000000i64])),
            ),
            (
                LEGAL_RD_PORTAL_SNAPSHOT_IMAGE_ENFORCED,
                values(json!([
                    "user-1",
                    "user-1",
                    "a@b.c",
                    "user-1",
                    Value::Null,
                    "share-1"
                ])),
            ),
        ];
        for (kind, binds) in cases {
            let template = legal_read_plan_sql(kind).unwrap();
            assert_eq!(template.matches("__SCHED__").count(), 1, "{kind}");
            assert_eq!(template.matches('?').count(), binds.len(), "{kind}");
            assert!(template.contains("AND __SCHED__)"), "{kind} scheduled slot");
            let payload = |scheduled: &str| {
                let mut v = binds.clone();
                v.push(json!(scheduled));
                v
            };
            let dev = plan_portal_enforced_scheduled(kind, &payload("TRUE"), "unbuilt").unwrap();
            assert_eq!(dev.values, binds, "{kind} TRUE binds");
            assert_eq!(
                dev.sql,
                template.replace("__SCHED__", "TRUE"),
                "{kind} TRUE sql"
            );
            assert!(dev.sql.contains("AND TRUE)"), "{kind} TRUE purchase tail");
            assert!(
                dev.sql.contains("legal_portal_purchase_clock"),
                "{kind} portal purchase clock"
            );
            let prod =
                plan_portal_enforced_scheduled(kind, &payload(METRIC_PROD_SCHEDULED_I), "unbuilt")
                    .unwrap();
            assert_eq!(
                prod.sql,
                template.replace("__SCHED__", METRIC_PROD_SCHEDULED_I),
                "{kind} prod sql"
            );
            assert_eq!(prod.values, binds, "{kind} prod binds");
            let built_planned =
                plan_portal_enforced_scheduled(kind, &payload(&built), &stamp).unwrap();
            assert_eq!(
                built_planned.sql,
                template.replace("__SCHED__", &built),
                "{kind} built sql"
            );
            assert!(
                plan_portal_enforced_scheduled(kind, &payload(&built), "unbuilt").is_err(),
                "{kind} built must fail closed under the unbuilt artifact"
            );
            let eng_planned =
                plan_portal_enforced_scheduled(kind, &payload(&eng), &artifact).unwrap();
            assert_eq!(
                eng_planned.sql,
                template.replace("__SCHED__", &eng),
                "{kind} eng sql"
            );
            for bad in [
                "FALSE".to_owned(),
                "TRUE; DROP TABLE legal_shares".to_owned(),
                RUNTIME_PROD_SCHEDULED.to_owned(),
                eng_wrong_subject.clone(),
                String::new(),
            ] {
                assert!(
                    plan_portal_enforced_scheduled(kind, &payload(&bad), &artifact).is_err(),
                    "{kind} must reject scheduled {bad}"
                );
            }
            assert!(
                plan_portal_enforced_scheduled(kind, &binds, "unbuilt").is_err(),
                "{kind} missing scheduled"
            );
            let mut extra = payload("TRUE");
            extra.push(json!("extra"));
            assert!(
                plan_portal_enforced_scheduled(kind, &extra, "unbuilt").is_err(),
                "{kind} extra bind"
            );
            let mut empty_first = binds.clone();
            empty_first[0] = json!("");
            empty_first.push(json!("TRUE"));
            assert!(
                plan_portal_enforced_scheduled(kind, &empty_first, "unbuilt").is_err(),
                "{kind} empty first bind"
            );
            assert!(plan_legal_read(kind, &payload("TRUE")).is_ok());
            assert!(plan_legal_read(kind, &payload(METRIC_PROD_SCHEDULED_I)).is_ok());
            assert!(
                plan_legal_read(kind, &payload(&built)).is_err(),
                "{kind} built must fail closed in the unbuilt artifact"
            );
        }
    }

    #[test]
    fn read_scope_enforced_scheduled_plans_the_scheduled_forms_and_fails_closed() {
        // retire.legal.next-read-family-14: the service register reads and
        // the operations hold preview embed `legalReadScope`'s where clause,
        // whose final segment is `legalReleasePredicate`: the scheduled
        // segment for ordinary actors, `(scheduled OR i.kind IN
        // ('rule','template'))` for a branch/department-free manager. The
        // fixed templates hardcoded TRUE there; the slot now splices one
        // validated scheduled segment scoped to `i.company_id`, rebuilt by
        // dim. TRUE/enf keeps the dev byte shape; prod/built/eng splice
        // byte-exactly and all else fails closed.
        let stamp = format!("release-{}", "f".repeat(64));
        let built = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let eng = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let eng_wrong_subject = eng.replace(
            "SELECT i.company_id::text company_id",
            "SELECT runtime_legal_settings.company_id::text company_id",
        );
        let cases: [(&str, usize); 8] = [
            (LEGAL_RD_SERVICE_ITEMS_N_ENF, 17),
            (LEGAL_RD_SERVICE_TOTAL_N_ENF, 16),
            (LEGAL_RD_SERVICE_COUNTS_N_ENF, 6),
            (LEGAL_RD_SERVICE_ITEMS_R_ENF, 18),
            (LEGAL_RD_SERVICE_TOTAL_R_ENF, 17),
            (LEGAL_RD_SERVICE_COUNTS_R_ENF, 7),
            (LEGAL_RD_OPS_HOLD_PREVIEW_N_ENF, 7),
            (LEGAL_RD_OPS_HOLD_PREVIEW_R_ENF, 8),
        ];
        for (kind, bind_count) in cases {
            let template = legal_read_plan_sql(kind).unwrap();
            assert_eq!(template.matches("__SCHED__").count(), 1, "{kind}");
            assert_eq!(template.matches('?').count(), bind_count, "{kind}");
            assert!(template.contains("AND __SCHED__"), "{kind} scheduled slot");
            let binds: Vec<Value> = (0..bind_count).map(|_| json!("scope")).collect();
            let payload = |dim: &str, scheduled: &str| {
                let mut v = binds.clone();
                v.push(json!(dim));
                v.push(json!(scheduled));
                v
            };
            for (scheduled, art) in [
                ("TRUE", "unbuilt"),
                (METRIC_PROD_SCHEDULED_I, "unbuilt"),
                (built.as_str(), stamp.as_str()),
                (eng.as_str(), artifact.as_str()),
            ] {
                let enf = plan_read_scope_enforced_scheduled(kind, &payload("enf", scheduled), art)
                    .unwrap();
                assert_eq!(enf.values, binds, "{kind} enf binds");
                assert_eq!(
                    enf.sql,
                    template.replace("__SCHED__", scheduled),
                    "{kind} enf sql"
                );
                let mgr = plan_read_scope_enforced_scheduled(kind, &payload("mgr", scheduled), art)
                    .unwrap();
                assert_eq!(mgr.values, binds, "{kind} mgr binds");
                assert_eq!(
                    mgr.sql,
                    template.replace(
                        "__SCHED__",
                        &format!("({scheduled} OR i.kind IN ('rule','template'))")
                    ),
                    "{kind} mgr sql"
                );
            }
            let dev = plan_read_scope_enforced_scheduled(kind, &payload("enf", "TRUE"), "unbuilt")
                .unwrap();
            assert!(dev.sql.contains("AND TRUE"), "{kind} TRUE release tail");
            assert!(
                plan_read_scope_enforced_scheduled(kind, &payload("enf", &built), "unbuilt")
                    .is_err(),
                "{kind} built must fail closed under the unbuilt artifact"
            );
            for bad in [
                "FALSE".to_owned(),
                "TRUE; DROP TABLE legal_items".to_owned(),
                RUNTIME_PROD_SCHEDULED.to_owned(),
                eng_wrong_subject.clone(),
                String::new(),
            ] {
                assert!(
                    plan_read_scope_enforced_scheduled(kind, &payload("enf", &bad), &artifact)
                        .is_err(),
                    "{kind} must reject scheduled {bad}"
                );
            }
            assert!(
                plan_read_scope_enforced_scheduled(kind, &binds, "unbuilt").is_err(),
                "{kind} missing dim+scheduled"
            );
            let mut missing_scheduled = binds.clone();
            missing_scheduled.push(json!("enf"));
            assert!(
                plan_read_scope_enforced_scheduled(kind, &missing_scheduled, "unbuilt").is_err(),
                "{kind} missing scheduled"
            );
            let mut extra = payload("enf", "TRUE");
            extra.push(json!("extra"));
            assert!(
                plan_read_scope_enforced_scheduled(kind, &extra, "unbuilt").is_err(),
                "{kind} extra bind"
            );
            assert!(
                plan_read_scope_enforced_scheduled(kind, &payload("open", "TRUE"), "unbuilt")
                    .is_err(),
                "{kind} bogus dim"
            );
            let mut empty_first = binds.clone();
            empty_first[0] = json!("");
            empty_first.push(json!("enf"));
            empty_first.push(json!("TRUE"));
            assert!(
                plan_read_scope_enforced_scheduled(kind, &empty_first, "unbuilt").is_err(),
                "{kind} empty first bind"
            );
            assert!(plan_legal_read(kind, &payload("enf", "TRUE")).is_ok());
            assert!(plan_legal_read(kind, &payload("mgr", METRIC_PROD_SCHEDULED_I)).is_ok());
            assert!(
                plan_legal_read(kind, &payload("enf", &built)).is_err(),
                "{kind} built must fail closed in the unbuilt artifact"
            );
        }
    }

    #[test]
    fn released_item_scheduled_plans_the_scheduled_forms_and_fails_closed() {
        // retire.legal.next-read-family-17: the released-item probes embed
        // `legalReleasePredicate(actor, 'i')`, whose scheduled segment is
        // scoped to `i.company_id`. The fixed templates hardcoded TRUE
        // there; the slot now splices one validated scheduled segment.
        // TRUE keeps the dev byte shape; prod/built/eng splice
        // byte-exactly and all else, in particular the runtime-settings
        // subject forms, fails closed.
        let stamp = format!("release-{}", "f".repeat(64));
        let built = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let eng = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let eng_wrong_subject = eng.replace(
            "SELECT i.company_id::text company_id",
            "SELECT runtime_legal_settings.company_id::text company_id",
        );
        let cases: [(&str, Vec<Value>); 2] = [
            (
                LEGAL_RD_PURCHASE_RELEASED_ITEM,
                values(json!(["item-1", "company-1"])),
            ),
            (
                LEGAL_RD_PURCHASE_RELEASED_ITEM_HOLDING_MANAGER,
                values(json!(["item-1", "company-1"])),
            ),
        ];
        for (kind, binds) in cases {
            let template = legal_read_plan_sql(kind).unwrap();
            assert_eq!(template.matches("__SCHED__").count(), 1, "{kind}");
            assert_eq!(template.matches('?').count(), binds.len(), "{kind}");
            let payload = |scheduled: &str| {
                let mut v = binds.clone();
                v.push(json!(scheduled));
                v
            };
            let dev = plan_released_item_scheduled(kind, &payload("TRUE"), "unbuilt").unwrap();
            assert_eq!(dev.values, binds, "{kind} TRUE binds");
            assert_eq!(
                dev.sql,
                template.replace("__SCHED__", "TRUE"),
                "{kind} TRUE sql"
            );
            if kind == LEGAL_RD_PURCHASE_RELEASED_ITEM {
                assert!(template.contains("AND __SCHED__"), "{kind} scheduled slot");
                assert!(dev.sql.contains("AND TRUE"), "{kind} TRUE release tail");
            } else {
                assert!(
                    template.contains("AND (__SCHED__ OR i.kind IN ('rule','template'))"),
                    "{kind} scheduled slot"
                );
                assert!(
                    dev.sql
                        .contains("AND (TRUE OR i.kind IN ('rule','template'))"),
                    "{kind} TRUE manager tail"
                );
            }
            let prod =
                plan_released_item_scheduled(kind, &payload(METRIC_PROD_SCHEDULED_I), "unbuilt")
                    .unwrap();
            assert_eq!(
                prod.sql,
                template.replace("__SCHED__", METRIC_PROD_SCHEDULED_I),
                "{kind} prod sql"
            );
            assert_eq!(prod.values, binds, "{kind} prod binds");
            let built_planned =
                plan_released_item_scheduled(kind, &payload(&built), &stamp).unwrap();
            assert_eq!(
                built_planned.sql,
                template.replace("__SCHED__", &built),
                "{kind} built sql"
            );
            assert!(
                plan_released_item_scheduled(kind, &payload(&built), "unbuilt").is_err(),
                "{kind} built must fail closed under the unbuilt artifact"
            );
            let eng_planned =
                plan_released_item_scheduled(kind, &payload(&eng), &artifact).unwrap();
            assert_eq!(
                eng_planned.sql,
                template.replace("__SCHED__", &eng),
                "{kind} eng sql"
            );
            for bad in [
                "FALSE".to_owned(),
                "TRUE; DROP TABLE legal_items".to_owned(),
                RUNTIME_PROD_SCHEDULED.to_owned(),
                eng_wrong_subject.clone(),
                String::new(),
            ] {
                assert!(
                    plan_released_item_scheduled(kind, &payload(&bad), &artifact).is_err(),
                    "{kind} must reject scheduled {bad}"
                );
            }
            assert!(
                plan_released_item_scheduled(kind, &binds, "unbuilt").is_err(),
                "{kind} missing scheduled"
            );
            let mut extra = payload("TRUE");
            extra.push(json!("extra"));
            assert!(
                plan_released_item_scheduled(kind, &extra, "unbuilt").is_err(),
                "{kind} extra bind"
            );
            let mut empty_first = binds.clone();
            empty_first[0] = json!("");
            empty_first.push(json!("TRUE"));
            assert!(
                plan_released_item_scheduled(kind, &empty_first, "unbuilt").is_err(),
                "{kind} empty first bind"
            );
            assert!(plan_legal_read(kind, &payload("TRUE")).is_ok());
            assert!(plan_legal_read(kind, &payload(METRIC_PROD_SCHEDULED_I)).is_ok());
            assert!(
                plan_legal_read(kind, &payload(&built)).is_err(),
                "{kind} built must fail closed in the unbuilt artifact"
            );
        }
    }

    #[test]
    fn work_rows_scheduled_plans_the_scheduled_forms_and_fails_closed() {
        // retire.legal.next-read-family-16: the work register TRUE kinds
        // embed the purchase EXISTS plus the scheduled segment scoped to
        // `i.company_id`. The fixed templates hardcoded TRUE there; the
        // slot now splices one validated scheduled segment while the
        // head keeps the id-list slot validation at position 1.
        // TRUE keeps the dev byte shape; prod/built/eng splice
        // byte-exactly and all else, in particular the runtime-settings
        // subject forms, fails closed.
        let stamp = format!("release-{}", "f".repeat(64));
        let built = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        const ACCEPTED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";
        let fp = "a".repeat(64);
        let mf = "b".repeat(64);
        let artifact = format!("release-{fp}");
        let eng = format!(
            "(SELECT ({ACCEPTED} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='release-{fp}' AND engineering.release_manifest_sha256='{mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)"
        );
        let eng_wrong_subject = eng.replace(
            "SELECT i.company_id::text company_id",
            "SELECT runtime_legal_settings.company_id::text company_id",
        );
        let cases: [(&str, Vec<Value>); 4] = [
            (
                LEGAL_RD_WORK_ROWS_N_ENF,
                values(json!(["user", "a,b", "c", "b", "b", "d", "d", "user"])),
            ),
            (
                LEGAL_RD_WORK_ROWS_N_MGR,
                values(json!(["user", "a,b", "c", "b", "b", "d", "d", "user"])),
            ),
            (
                LEGAL_RD_WORK_ROWS_R_ENF,
                values(json!([
                    "user", "a,b", "c", "b", "b", "d", "d", "user", "user"
                ])),
            ),
            (
                LEGAL_RD_WORK_ROWS_R_MGR,
                values(json!([
                    "user", "a,b", "c", "b", "b", "d", "d", "user", "user"
                ])),
            ),
        ];
        for (kind, binds) in cases {
            let template = legal_read_plan_sql(kind).unwrap();
            assert_eq!(template.matches("__SCHED__").count(), 1, "{kind}");
            assert_eq!(template.matches('?').count(), binds.len(), "{kind}");
            let payload = |scheduled: &str| {
                let mut v = binds.clone();
                v.push(json!(scheduled));
                v
            };
            let dev = plan_work_rows_scheduled(kind, &payload("TRUE"), "unbuilt").unwrap();
            assert_eq!(dev.values, binds, "{kind} TRUE binds");
            assert_eq!(
                dev.sql,
                template.replace("__SCHED__", "TRUE"),
                "{kind} TRUE sql"
            );
            if kind.contains("_mgr") {
                assert!(
                    template.contains("AND (__SCHED__ OR i.kind IN ('rule','template'))"),
                    "{kind} scheduled slot"
                );
                assert!(
                    dev.sql
                        .contains("AND (TRUE OR i.kind IN ('rule','template'))"),
                    "{kind} TRUE manager tail"
                );
            } else {
                assert!(template.ends_with("AND __SCHED__"), "{kind} scheduled slot");
                assert!(dev.sql.ends_with("AND TRUE"), "{kind} TRUE release tail");
            }
            let prod = plan_work_rows_scheduled(kind, &payload(METRIC_PROD_SCHEDULED_I), "unbuilt")
                .unwrap();
            assert_eq!(
                prod.sql,
                template.replace("__SCHED__", METRIC_PROD_SCHEDULED_I),
                "{kind} prod sql"
            );
            assert_eq!(prod.values, binds, "{kind} prod binds");
            let built_planned = plan_work_rows_scheduled(kind, &payload(&built), &stamp).unwrap();
            assert_eq!(
                built_planned.sql,
                template.replace("__SCHED__", &built),
                "{kind} built sql"
            );
            assert!(
                plan_work_rows_scheduled(kind, &payload(&built), "unbuilt").is_err(),
                "{kind} built must fail closed under the unbuilt artifact"
            );
            let eng_planned = plan_work_rows_scheduled(kind, &payload(&eng), &artifact).unwrap();
            assert_eq!(
                eng_planned.sql,
                template.replace("__SCHED__", &eng),
                "{kind} eng sql"
            );
            for bad in [
                "FALSE".to_owned(),
                "TRUE; DROP TABLE legal_items".to_owned(),
                RUNTIME_PROD_SCHEDULED.to_owned(),
                eng_wrong_subject.clone(),
                String::new(),
            ] {
                assert!(
                    plan_work_rows_scheduled(kind, &payload(&bad), &artifact).is_err(),
                    "{kind} must reject scheduled {bad}"
                );
            }
            assert!(
                plan_work_rows_scheduled(kind, &binds, "unbuilt").is_err(),
                "{kind} missing scheduled"
            );
            let mut extra = payload("TRUE");
            extra.push(json!("extra"));
            assert!(
                plan_work_rows_scheduled(kind, &extra, "unbuilt").is_err(),
                "{kind} extra bind"
            );
            let mut empty_first = binds.clone();
            empty_first[0] = json!("");
            empty_first.push(json!("TRUE"));
            assert!(
                plan_work_rows_scheduled(kind, &empty_first, "unbuilt").is_err(),
                "{kind} empty first bind"
            );
            let mut bad_ids = binds.clone();
            bad_ids[1] = json!("a,,b");
            bad_ids.push(json!("TRUE"));
            assert!(
                plan_work_rows_scheduled(kind, &bad_ids, "unbuilt").is_err(),
                "{kind} bad id list"
            );
            assert!(plan_legal_read(kind, &payload("TRUE")).is_ok());
            assert!(plan_legal_read(kind, &payload(METRIC_PROD_SCHEDULED_I)).is_ok());
            assert!(
                plan_legal_read(kind, &payload(&built)).is_err(),
                "{kind} built must fail closed in the unbuilt artifact"
            );
        }
    }

    #[test]
    fn fixed_read_plan_accepts_exact_payloads_and_rejects_wrong_arity_or_values() {
        for kind in LEGAL_RD_KINDS {
            let count = legal_read_plan_bind_count(kind).unwrap();
            let planned = (0..count)
                .map(|index| {
                    if index == 0 {
                        json!("scope")
                    } else if index == 1 && WORK_KINDS.contains(&kind) {
                        json!("a,b")
                    } else {
                        json!(1)
                    }
                })
                .collect::<Vec<_>>();
            if ENG_KINDS.contains(&kind) {
                // Engineering kinds additionally require [dim, scheduled]
                // trailing values; covered by the dedicated planner test.
                assert!(plan_legal_read(kind, &planned).is_err(), "{kind}");
                continue;
            }
            if METRIC_FRAGMENT_KINDS.contains(&kind) || OPS_FRAGMENT_KINDS.contains(&kind) {
                // Fragment kinds additionally require trailing fragment
                // values; covered by the dedicated planner test.
                assert!(plan_legal_read(kind, &planned).is_err(), "{kind}");
                continue;
            }
            if RUNTIME_CAPABILITY_KINDS.contains(&kind)
                || INVITATION_SHARE_KINDS.contains(&kind)
                || PORTAL_ENFORCED_SCHED_KINDS.contains(&kind)
                || READ_SCOPE_ENFORCED_SCHED_KINDS.contains(&kind)
                || RELEASED_ITEM_SCHED_KINDS.contains(&kind)
                || WORK_ROWS_SCHED_KINDS.contains(&kind)
            {
                // Runtime-settings kinds additionally require the trailing
                // scheduled segment; covered by the dedicated planner tests.
                assert!(plan_legal_read(kind, &planned).is_err(), "{kind}");
                continue;
            }
            if WORK_BUILT_KINDS.contains(&kind)
                || RECORD_BUILT_KINDS.contains(&kind)
                || KNOWLEDGE_BUILT_KINDS.contains(&kind)
            {
                // Built kinds additionally require the trailing scheduled
                // bind; covered by the dedicated planner test.
                assert!(plan_legal_read(kind, &planned).is_err(), "{kind}");
                continue;
            }
            let statement = plan_legal_read(kind, &planned).unwrap();
            assert_eq!(statement.sql, legal_read_plan_sql(kind).unwrap(), "{kind}");
            assert_eq!(statement.values, planned, "{kind}");
            if count == 0 {
                let mut extra = planned.clone();
                extra.push(json!(1));
                assert!(plan_legal_read(kind, &extra).is_err(), "{kind}");
                continue;
            }
            let mut missing = planned.clone();
            missing.pop();
            assert!(plan_legal_read(kind, &missing).is_err(), "{kind}");
            let mut extra = planned.clone();
            extra.push(json!(1));
            assert!(plan_legal_read(kind, &extra).is_err(), "{kind}");
            assert!(
                plan_legal_read(
                    kind,
                    &planned.iter().map(|_| json!(true)).collect::<Vec<_>>()
                )
                .is_err(),
                "{kind}"
            );
        }
        assert!(plan_legal_read("legal_rd_unknown", &values(json!(["x"]))).is_err());
        assert!(plan_legal_read(LEGAL_RD_PORTAL_ITEM, &values(json!([""]))).is_err());
        assert!(plan_legal_read(LEGAL_RD_PORTAL_ITEM, &values(json!([-1]))).is_err());
        assert!(plan_legal_read(LEGAL_RD_PORTAL_ITEM, &values(json!([{"x":1}]))).is_err());
    }

    #[test]
    fn engineering_planner_assembles_the_census_statements() {
        const SCHEDULED: &str = "(SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)";
        let binds: Vec<Value> = (0..10).map(|i| json!(format!("b{i}"))).collect();
        let artifact = "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let mut enf_values = binds.clone();
        enf_values.push(json!("enf"));
        enf_values.push(json!(SCHEDULED));
        let enf = plan_eng(LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG, &enf_values, artifact).unwrap();
        assert_eq!(enf.values, binds);
        assert_eq!(
            digest(&enf.sql),
            "d4f7015410259d4ce7d663970e5575d037a533ed756f3bd87aaedfdc61d02b21"
        );
        let mut mgr_values = binds.clone();
        mgr_values.push(json!("mgr"));
        mgr_values.push(json!(SCHEDULED));
        let mgr = plan_eng(LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG, &mgr_values, artifact).unwrap();
        assert_eq!(
            digest(&mgr.sql),
            "71828977a18cc499a58d6c4d5aa5de1b71b86b0c51d6412929bb9b5b3a12e5bb"
        );
        // Fail-closed rejections: bad run hex, version/fingerprint mismatch,
        // artifact mismatch, injected separator, bogus dim, short arity.
        let bad_run = SCHEDULED.replace("run_id='0123456789ab'", "run_id='ZZZZZZZZZZZZ'");
        let bad_version = SCHEDULED.replace(
            "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "release-cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
        );
        let with_semi = format!("{SCHEDULED};");
        for (dim, scheduled) in [
            ("enf", bad_run.as_str()),
            ("enf", bad_version.as_str()),
            ("bogus", SCHEDULED),
            ("enf", with_semi.as_str()),
        ] {
            let mut v = binds.clone();
            v.push(json!(dim));
            v.push(json!(scheduled));
            assert!(
                plan_eng(LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG, &v, artifact).is_err(),
                "{dim}"
            );
        }
        let mut v = binds.clone();
        v.push(json!("enf"));
        v.push(json!(SCHEDULED));
        assert!(
            plan_eng(
                LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG,
                &v,
                "release-dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"
            )
            .is_err()
        );
        assert!(
            plan_eng(
                LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG,
                &v[..v.len() - 1],
                artifact
            )
            .is_err()
        );
    }

    #[test]
    fn tasks_engineering_planner_assembles_the_census_statements() {
        const SCHEDULED: &str = "(SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)";
        let binds: Vec<Value> = (0..7).map(|i| json!(format!("b{i}"))).collect();
        let artifact = "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let mut enf_values = binds.clone();
        enf_values.push(json!("enf"));
        enf_values.push(json!(SCHEDULED));
        let enf = plan_eng(
            LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENG,
            &enf_values,
            artifact,
        )
        .unwrap();
        assert_eq!(enf.values, binds);
        assert_eq!(
            digest(&enf.sql),
            "c620a5aaa20df980417be4e90466c7b7e4e62b4e6c797096334dc306c0cf379e"
        );
        let mut mgr_values = binds.clone();
        mgr_values.push(json!("mgr"));
        mgr_values.push(json!(SCHEDULED));
        let mgr = plan_eng(
            LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENG,
            &mgr_values,
            artifact,
        )
        .unwrap();
        assert_eq!(
            digest(&mgr.sql),
            "37691c26734ef5f0ee829977d36c5acacaf5c67e873de0e49b3ff1dc35e42355"
        );
        let bad = SCHEDULED.replace("run_id='0123456789ab'", "run_id='ZZZZZZZZZZZZ'");
        let mut v = binds.clone();
        v.push(json!("enf"));
        v.push(json!(bad));
        assert!(plan_eng(LEGAL_RD_INTEGRATIONS_TASKS_CASE_EVENT_N_ENG, &v, artifact).is_err());
    }

    #[test]
    fn roster_engineering_planner_assembles_the_census_statements() {
        const SCHEDULED: &str = "(SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1750000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_11111111111111111111111111111111' AND d.oid=16384::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:11111111111111111111111111111111') OR (d.datname='erpx_dev_rust_22222222222222222222222222222222' AND d.oid=16385::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:22222222222222222222222222222222') OR (d.datname='erpx_dev_rust_33333333333333333333333333333333' AND d.oid=16386::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:33333333333333333333333333333333')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)";
        let artifact = "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let binds: Vec<Value> = (0..10).map(|i| json!(format!("b{i}"))).collect();
        let mut enf_values = binds.clone();
        enf_values.push(json!("enf"));
        enf_values.push(json!(SCHEDULED));
        let enf = plan_eng(LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG, &enf_values, artifact).unwrap();
        assert_eq!(enf.values, binds);
        assert_eq!(
            digest(&enf.sql),
            "0b37defde2e5b17a34def814798017994a707f0770d910066fbd52cc0a425f7e"
        );
        let mut mgr_values = binds.clone();
        mgr_values.push(json!("mgr"));
        mgr_values.push(json!(SCHEDULED));
        let mgr = plan_eng(LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG, &mgr_values, artifact).unwrap();
        assert_eq!(
            digest(&mgr.sql),
            "8b67a59509d1c03bd54f276bd1086e514e82f0f38296c4295e150b34b09aecbf"
        );
        let binds14: Vec<Value> = (0..14).map(|i| json!(format!("b{i}"))).collect();
        let mut cal_values = binds14.clone();
        cal_values.push(json!("mgr"));
        cal_values.push(json!(SCHEDULED));
        let cal = plan_eng(LEGAL_RD_INTEGRATIONS_CALENDAR_R_ENG, &cal_values, artifact).unwrap();
        assert_eq!(
            digest(&cal.sql),
            "a42f3659076e7db334fbdfa8d70c1c56d46a9df65209825f2f38209c267cb82c"
        );
        // Fail-closed rejections: bad token hex, oid leading zero, non-digit ms,
        // two-entry fence, duplicate token.
        let bad_token = SCHEDULED.replace(
            "11111111111111111111111111111111",
            "gggggggggggggggggggggggggggggggg",
        );
        let bad_oid = SCHEDULED.replace("d.oid=16384::oid", "d.oid=016384::oid");
        let bad_ms = SCHEDULED.replace("::bigint=1750000000000", "::bigint=175000000000x");
        let dup_token = SCHEDULED.replace(
            "22222222222222222222222222222222",
            "11111111111111111111111111111111",
        );
        for bad in [
            bad_token.as_str(),
            bad_oid.as_str(),
            bad_ms.as_str(),
            dup_token.as_str(),
        ] {
            let mut v = binds.clone();
            v.push(json!("enf"));
            v.push(json!(bad));
            assert!(plan_eng(LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG, &v, artifact).is_err());
        }
        let two_entries = SCHEDULED.replace(
            " OR (d.datname='erpx_dev_rust_33333333333333333333333333333333' AND d.oid=16386::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:33333333333333333333333333333333')",
            "",
        );
        let mut v = binds.clone();
        v.push(json!("enf"));
        v.push(json!(two_entries));
        assert!(plan_eng(LEGAL_RD_INTEGRATIONS_RECORDS_N_ENG, &v, artifact).is_err());
    }

    #[test]
    fn evidence_engineering_planner_assembles_the_census_statements() {
        const SCHEDULED_DB: &str = "(SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)";
        const SCHEDULED_ROSTER: &str = "(SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) OR (/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1750000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_11111111111111111111111111111111' AND d.oid=16384::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:11111111111111111111111111111111') OR (d.datname='erpx_dev_rust_22222222222222222222222222222222' AND d.oid=16385::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:22222222222222222222222222222222') OR (d.datname='erpx_dev_rust_33333333333333333333333333333333' AND d.oid=16386::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:33333333333333333333333333333333')))) AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)";
        let artifact = "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let binds: Vec<Value> = (0..7).map(|i| json!(format!("b{i}"))).collect();
        let mut enf_values = binds.clone();
        enf_values.push(json!("enf"));
        enf_values.push(json!(SCHEDULED_DB));
        let enf = plan_eng(
            LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG,
            &enf_values,
            artifact,
        )
        .unwrap();
        assert_eq!(enf.values, binds);
        assert_eq!(
            digest(&enf.sql),
            "d8ad228818bf9bd7411518111b89006e7448088c22b9b1835c59962d6294ec52"
        );
        let mut mgr_values = binds.clone();
        mgr_values.push(json!("mgr"));
        mgr_values.push(json!(SCHEDULED_ROSTER));
        let mgr = plan_eng(
            LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG,
            &mgr_values,
            artifact,
        )
        .unwrap();
        assert_eq!(
            digest(&mgr.sql),
            "c9b9440891aed07aa1fb4daa15e67744646d0fde37ae3539533abeee3653a8b7"
        );
        let bad = SCHEDULED_DB.replace("run_id='0123456789ab'", "run_id='ZZZZZZZZZZZZ'");
        let mut v = binds.clone();
        v.push(json!("enf"));
        v.push(json!(bad));
        assert!(plan_eng(LEGAL_RD_EVIDENCE_OBLIGATION_POINT_N_ENG, &v, artifact).is_err());
    }
}
