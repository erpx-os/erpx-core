//! Pure domain planner for the wf3a13 native Workflow command-ledger write slice.
//! SQL and argument order are owned here. No caller SQL, predicate or mirror.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkflowWave3Statement {
    pub sql: String,
    pub values: Vec<Value>,
}

pub const COMMAND_RECEIPT: &str = "wf_command_receipt";
pub const COMMAND_AUTHORITY: &str = "wf_command_authority";
pub const COMMAND_AUDIT: &str = "wf_command_audit";
pub const COMMAND_OUTBOX: &str = "wf_command_outbox";
pub const LEGAL_AI_QUEUE: &str = "legal_ai_queue";
pub const AUDIT_DIRECT: &str = "wf_audit_direct";
pub const OUTBOX_DIRECT: &str = "wf_outbox_direct";
pub const ORG_DRAFT_AUDIT: &str = "wf_org_draft_audit";
pub const ORG_DRAFT_OUTBOX: &str = "wf_org_draft_outbox";
pub const WF_OPENAPPROVAL: &str = "wf_openapproval";
pub const WF_OPENAPPROVAL2: &str = "wf_openapproval2";
pub const WF_OPENAPPROVAL3: &str = "wf_openapproval3";
pub const WF_INITIALIZELEGACYAPPROVAL: &str = "wf_initializelegacyapproval";
pub const WF_INITIALIZELEGACYAPPROVAL2: &str = "wf_initializelegacyapproval2";
pub const WF_INITIALIZELEGACYAPPROVAL4: &str = "wf_initializelegacyapproval4";
pub const WF_INITIALIZELEGACYAPPROVAL5: &str = "wf_initializelegacyapproval5";
pub const WF_INITIALIZELEGACYAPPROVAL6: &str = "wf_initializelegacyapproval6";
pub const WF_PREPAREDECISION: &str = "wf_preparedecision";
pub const WF_PREPAREDECISION2: &str = "wf_preparedecision2";
pub const WF_PREPAREDECISION3: &str = "wf_preparedecision3";
pub const WF_CLOSEAPPROVALS: &str = "wf_closeapprovals";
pub const WF_CLOSEAPPROVALS2: &str = "wf_closeapprovals2";
pub const WF_REROUTEAPPROVAL: &str = "wf_rerouteapproval";
pub const WF_REROUTEAPPROVAL2: &str = "wf_rerouteapproval2";
pub const WF_REROUTEAPPROVAL3: &str = "wf_rerouteapproval3";
pub const WF_REROUTEAPPROVAL4: &str = "wf_rerouteapproval4";
pub const WF_LEGAL_ADVANCEROUTE: &str = "wf_legal_advanceroute";
pub const WF_LEGAL_REPLACEREVIEWER: &str = "wf_legal_replacereviewer";
pub const WF_LEGAL_RECORDREROUTE: &str = "wf_legal_recordreroute";
pub const WF_LEGAL_DECIDESTEP: &str = "wf_legal_decidestep";
pub const WF_LEGAL_RECORDDECISION: &str = "wf_legal_recorddecision";
pub const WF_LEGAL_CANCELROUTE: &str = "wf_legal_cancelroute";
pub const WF_LEGAL_ADVANCESTEP: &str = "wf_legal_advancestep";
pub const WF_LEGAL_APPROVEROUTE: &str = "wf_legal_approveroute";
pub const WF_FLOW_STAGEROUTESTATEMENTSEFFECT: &str = "wf_flow_stageroutestatementseffect";
pub const WF_FLOW_STAGEPREPAREFLOWCOMMANDSTEPS: &str = "wf_flow_stageprepareflowcommandsteps";
pub const WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT: &str = "wf_flow_stageassignflowprimaryeffect";
pub const WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT2: &str = "wf_flow_stageassignflowprimaryeffect2";
pub const WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT3: &str = "wf_flow_stageassignflowprimaryeffect3";
pub const WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT4: &str = "wf_flow_stageassignflowprimaryeffect4";
/// Flow-advance wire kind: the first bind selects the per-kind UPDATE from
/// the Rust-owned `flow_advance_sql` table; all four binds pass through
/// unchanged (kind, command key, company id, record id).
pub const WF_FLOW_FLOWAFTEREFFECTS: &str = "wf_flow_flowaftereffects";
pub const WF_PORTAL_AUDIT: &str = "wf_portal_audit";
pub const WF_PORTAL_OUTBOX: &str = "wf_portal_outbox";
pub const WF_NATIVE_APPROVAL_PLANNING_0: &str = "wf_native_approval_planning_0";
pub const WF_NATIVE_APPROVAL_PLANNING_1: &str = "wf_native_approval_planning_1";
pub const WF_NATIVE_BETA_INVITATION_SOURCES_2: &str = "wf_native_beta_invitation_sources_2";
pub const WF_NATIVE_COMMAND_ASSERTIONS_3: &str = "wf_native_command_assertions_3";
/// Flow-assign assignee notification INSERT (Collaboration
/// `plan_notification_statement` 8-bind shape; `ON CONFLICT DO
/// NOTHING` keeps replayed assigns idempotent on the
/// `ntf-{key}-{user}` id).
pub const WF_NATIVE_FLOW_NOTIFICATION: &str = "wf_native_flow_notification";
/// Owner-authored route-snapshot assertion. The caller supplies only the
/// command id, step, positional binds and the producer's check selector as
/// the last value; the planner renders the assertion only when that selector
/// byte-matches one of [`ROUTE_CHECK_CONDITIONS`] and substitutes the Rust
/// owner's own copy of the condition. Unknown selectors fail closed, so no
/// caller-supplied SQL ever reaches the statement.
pub const WF_NATIVE_ROUTE_CHECK_ASSERTION: &str = "wf_native_route_check_assertion";
/// Closed route-check conditions, byte-identical to the retired TypeScript
/// renderings: department-policy version (Organization
/// `dept_auth_read_policy_check`), staff-engagement version+Company+active
/// (Organization `dept_auth_read_engagement_check`, also rendered by the
/// Operations request-route checks), department-head join (Operations
/// request-route head check), and staff-engagement version+active without
/// Company (People Payroll expense-route engagement guard).
pub const ROUTE_CHECK_CONDITIONS: &[&str] = &[
    "EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND version=?)",
    "EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status='active')",
    "EXISTS(SELECT 1 FROM (SELECT \"department_id\",\"company_id\",\"person_id\",\"version\",\"updated_by\",\"updated_at\" FROM department_heads) h JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status='active')",
    "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status='active')",
];
pub const WORK_CONTEXT_CONDITION: &str = "EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const ASSIGNMENT_VERSION_CONDITION: &str = concat!(
    "EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?\n",
    "         AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n",
    "         AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))\n",
    "         AND EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active')\n",
    "         AND (a.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'\n",
    "           AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active')))))"
);
pub const ASSERTION_CONDITION_IDENTIFIERS: &[&str] = &[
    "route-check.department-policy-version",
    "route-check.staff-engagement-version-company-active",
    "route-check.department-head",
    "route-check.staff-engagement-version-active",
    "override-independent",
    "asset-attachment-owner-version",
    "work-context",
    "assignment-version",
    "sales-price-list-active",
    "collaboration.messaging_room_access_guard",
    "collaboration.messaging_member_access_guard",
    "collaboration.messaging_team_member_access_guard",
    "collaboration.messaging_team_owner_guard",
    "collaboration.messaging_file_guard",
    "collaboration.social_source_published_guard",
    "collaboration.attachment_social_post_version_guard",
    "collaboration.attachment_social_draft_version_guard",
    "collaboration.attachment_messaging_room_version_guard",
    "collaboration.social_agent_failed_reply_guard",
    "collaboration.social_agent_current_lease_guard",
    "collaboration.social_task_ai_draft_guard",
    "collaboration.social_home_team_audience_guard",
    "collaboration.social_home_draft_version_guard",
    "collaboration.social_home_comment_author_guard",
    "collaboration.social_home_comment_removal_guard",
    "collaboration.social_home_edit_upload_guard",
    "collaboration.social_home_comment_upload_guard",
    "collaboration.social_home_parent_comment_guard",
    "collaboration.messaging_attachment_guard.16",
    "collaboration.messaging_attachment_guard.20",
    "collaboration.messaging_attachment_guard.22",
    "collaboration.messaging_attachment_guard.26",
    "crm.crm_guard_attachment_account_version",
    "crm.crm_guard_attachment_opportunity_version",
    "crm.crm_guard_attachment_file_authority",
    "crm.crm_guard_attachment_file_account_source",
    "crm.crm_guard_attachment_file_opportunity_source",
    "crm.crm_guard_iam_current_authority",
    "crm.crm_guard_hr_appointment",
    "learning.learning_guard_sensitive_attachment_course_version",
    "learning.learning_guard_sensitive_attachment_assignment_version",
    "learning.learning_guard_attachment_purchase_course_source",
    "learning.learning_guard_attachment_purchase_assignment_source",
    "ecommerce.ecommerce_guard_listing_version",
    "ecommerce.ecommerce_guard_file_authority",
    "ecommerce.ecommerce_guard_file_review",
    "ecommerce.ecommerce_guard_file_module",
    "ecommerce.listing_witness_guard",
    "quality.quality_rd_attach_spec_cas",
    "quality.quality_rd_attachment_purchase_guard_spec_release",
    "quality.quality_rd_attachment_purchase_guard_hold_inspect",
    "quality.quality_rd_attachment_purchase_guard_hold_release",
    "quality.quality_rd_attachment_purchase_guard_hold_hold",
    "platform.pl_guard_attachment_owner_version",
    "platform.pl_guard_release_version",
    "platform.pl_guard_release_latest",
    "platform.pl_guard_release_configuration",
    "platform.pl_guard_legal_release_configuration",
    "platform.pl_guard_release_setup",
    "platform.pl_guard_release_establishment",
    "platform.pl_guard_release_currency",
    "platform.pl_guard_pms_feature_release",
    "platform.pl_guard_pms_legal_feature_release",
    "platform.release_independent",
    "platform.pms_feature_reviewers",
    "platform.pms_feature_reviewers.unbuilt",
    "platform.pms_legal_feature_reviewers",
    "platform.pms_legal_feature_reviewers.unbuilt",
    "identity.workflow_assignment_guard",
    "identity.staff_company_authority_guard",
    "identity.staff_person_assignment_guard",
    "identity.staff_task_configure_guard",
    "identity.collaboration_home_person_guard",
    "identity.payroll_mapping_review_guard",
    "identity.payroll_run_review_guard",
    "identity.payroll_batch_review_guard",
    "projects.guard_member_scope",
    "organization.acceptance_submit_version_check",
    "organization.acceptance_review_version_check",
    "organization.acceptance_revoke_version_check",
    "organization.attachment_holding_brand_guard",
    "organization.attachment_branch_brand_guard",
    "organization.attachment_company_storefront_brand_guard",
    "organization.attachment_node_version_guard",
    "organization.attachment_change_version_guard",
    "organization.dept_auth_guard_owner_power",
    "organization.dept_auth_guard_appointment_version",
    "organization.dept_auth_guard_flow_version",
    "organization.org_guard_appointed_hr_seat",
    "organization.org_guard_appointed_policy_person",
    "organization.org_guard_appointed_policy_authority",
    "organization.org_guard_change_version_submitted",
    "organization.org_guard_independent_review",
    "organization.org_guard_node_version",
    "organization.org_guard_branch_active",
    "organization.planning_resource_branch_guard",
    "organization.org_guard_node_no_children",
    "organization.org_guard_node_slug_available",
    "organization.org_guard_relocation_head",
    "organization.org_guard_relocation_head_absent",
    "organization.org_guard_relocation_legacy_head",
    "organization.org_guard_relocation_legacy_head_absent",
    "organization.org_guard_relocation_flow",
    "organization.org_guard_relocation_flow_absent",
    "organization.org_guard_change_version_editable",
    "organization.org_guard_conversation_rollout_open",
    "organization.org_guard_conversation_rollout_prod",
    "organization.org_guard_node_active_scope",
    "organization.org_guard_organization_graph",
    "organization.people_directory_guard_department",
    "organization.people_hire_placement_guard",
    "organization.spending_template_guard",
    "organization.staff_settings_guard_level_version",
    "organization.staff_settings_guard_level_active",
    "organization.staff_settings_guard_department",
    "organization.staff_settings_guard_head_version",
    "planning.active_resource_version",
    "planning.calendar_version",
    "planning.released_capacity",
    "agent.ag_guard_private_session",
    "commerce.commerce_rd_guard_attachment_file_scope_inventory_prepare",
    "commerce.commerce_rd_guard_attachment_file_scope_inventory_prepare_purchase",
    "commerce.commerce_rd_guard_attachment_file_scope_purchase",
    "commerce.commerce_rd_guard_attachment_file_scope_sales",
    "commerce.commerce_rd_guard_attachment_order_version",
    "commerce.commerce_rd_guard_attachment_product_version",
    "commerce.commerce_rd_guard_attachment_purchase_order_version",
    "commerce.commerce_rd_guard_attachment_return_version",
    "commerce.commerce_rd_guard_fulfillment_order_version",
    "commerce.commerce_rd_guard_attachment_source_fulfillment",
    "commerce.commerce_rd_guard_attachment_source_order",
    "commerce.commerce_rd_guard_attachment_source_return",
    "commerce.commerce_rd_transit_active_location",
    "commerce.commerce_rd_transit_product_version",
    "inventory.inventory_rd_transit_version_guard",
    "inventory.inventory_rd_transit_approved_source_guard",
    "inventory.inventory_rd_transit_movement_date_guard",
    "inventory.inventory_rd_transit_dispatch_lot_guard",
    "inventory.inventory_rd_transit_target_lot_version_guard",
    "inventory.inventory_rd_transit_target_lot_absent_guard",
    "inventory.inventory_rd_transit_pending_loss_guard",
    "commerce.commerce_rd_guard_fulfillment_invoice_absent",
    "commerce.commerce_rd_guard_invoice_goods_carrying",
    "commerce.commerce_rd_guard_mfg_functional_currency",
    "commerce.commerce_rd_guard_mfg_inventory_mapping",
    "commerce.commerce_rd_guard_order_confirmed_version",
    "commerce.commerce_rd_guard_order_line_fulfillable",
    "commerce.commerce_rd_guard_order_state",
    "commerce.commerce_rd_guard_order_states",
    "commerce.commerce_rd_guard_posting_absent",
    "commerce.commerce_rd_guard_product_active_version",
    "commerce.commerce_rd_guard_product_company_active",
    "commerce.commerce_rd_guard_product_company_version",
    "commerce.commerce_rd_guard_record_source_order",
    "commerce.commerce_rd_guard_refund_cash_account",
    "commerce.commerce_rd_guard_refund_foreign_credit",
    "commerce.commerce_rd_guard_return_credit_capacity",
    "commerce.commerce_rd_guard_return_invoice_unrejected",
    "commerce.commerce_rd_guard_return_line_remaining",
    "commerce.commerce_rd_guard_return_pending_approved",
    "commerce.commerce_rd_guard_return_requested_version",
    "commerce.commerce_rd_guard_return_version",
    "commerce.commerce_rd_guard_sales_source_order",
    "commerce.commerce_rd_guard_service_refund_cash_source",
    "commerce.commerce_rd_guard_stock_absent",
    "commerce.commerce_rd_guard_stock_available",
    "commerce.commerce_rd_guard_stock_issue",
    "commerce.commerce_rd_guard_stock_reserve_availability",
    "commerce.commerce_rd_guard_stock_snapshot",
    "commerce.commerce_rd_guard_stock_version",
    "commerce.commerce_rd_guard_stock_warehouse_empty",
    "commerce.commerce_rd_guard_transfer_stock_snapshot",
    "commerce.commerce_rd_guard_warehouse_branch_version_active",
    "commerce.commerce_rd_guard_warehouse_company_active",
    "commerce.commerce_rd_guard_warehouse_company_branch_version",
    "commerce.commerce_rd_guard_warehouse_product_active",
    "commerce.commerce_rd_guard_warehouse_version_active",
    "marketing.marketing_guard_attachment_asset_version",
    "marketing.marketing_guard_attachment_campaign_version",
    "marketing.marketing_guard_form_content_exists",
    "marketing.marketing_guard_module_member_exists",
    "marketing.marketing_guard_attachment_reviewer",
    "marketing.marketing_guard_file_authority",
    "marketing.attachment_source_asset_witness_guard",
    "marketing.attachment_source_campaign_witness_guard",
    "finance.finance_rd_guard_transit_open_period",
    "finance.finance_rd_guard_transit_loss_account",
    "finance.finance_rd_guard_transit_loss_period",
];
pub fn assertion_condition_by_identifier(identifier: &str) -> Option<&'static str> {
    match identifier {
        "route-check.department-policy-version" => ROUTE_CHECK_CONDITIONS.first().copied(),
        "route-check.staff-engagement-version-company-active" => ROUTE_CHECK_CONDITIONS.get(1).copied(),
        "route-check.department-head" => ROUTE_CHECK_CONDITIONS.get(2).copied(),
        "route-check.staff-engagement-version-active" => ROUTE_CHECK_CONDITIONS.get(3).copied(),
        "override-independent" => Some(OVERRIDE_INDEPENDENT_CONDITION),
        "asset-attachment-owner-version" => Some(ASSET_ATTACHMENT_OWNER_VERSION_CONDITION),
        "work-context" => Some(WORK_CONTEXT_CONDITION),
        "assignment-version" => Some(ASSIGNMENT_VERSION_CONDITION),
        "sales-price-list-active" => Some(SALES_PRICE_LIST_ACTIVE_CONDITION),
        "collaboration.messaging_room_access_guard" => Some(COLLABORATION_MESSAGING_ROOM_ACCESS_GUARD_CONDITION),
        "collaboration.messaging_member_access_guard" => Some(COLLABORATION_MESSAGING_MEMBER_ACCESS_GUARD_CONDITION),
        "collaboration.messaging_team_member_access_guard" => Some(COLLABORATION_MESSAGING_TEAM_MEMBER_ACCESS_GUARD_CONDITION),
        "collaboration.messaging_team_owner_guard" => Some(COLLABORATION_MESSAGING_TEAM_OWNER_GUARD_CONDITION),
        "collaboration.messaging_file_guard" => Some(COLLABORATION_MESSAGING_FILE_GUARD_CONDITION),
        "collaboration.social_source_published_guard" => Some(COLLABORATION_SOCIAL_SOURCE_PUBLISHED_GUARD_CONDITION),
        "collaboration.attachment_social_post_version_guard" => Some(COLLABORATION_ATTACHMENT_SOCIAL_POST_VERSION_GUARD_CONDITION),
        "collaboration.attachment_social_draft_version_guard" => Some(COLLABORATION_ATTACHMENT_SOCIAL_DRAFT_VERSION_GUARD_CONDITION),
        "collaboration.attachment_messaging_room_version_guard" => Some(COLLABORATION_ATTACHMENT_MESSAGING_ROOM_VERSION_GUARD_CONDITION),
        "collaboration.social_agent_failed_reply_guard" => Some(COLLABORATION_SOCIAL_AGENT_FAILED_REPLY_GUARD_CONDITION),
        "collaboration.social_agent_current_lease_guard" => Some(COLLABORATION_SOCIAL_AGENT_CURRENT_LEASE_GUARD_CONDITION),
        "collaboration.social_task_ai_draft_guard" => Some(COLLABORATION_SOCIAL_TASK_AI_DRAFT_GUARD_CONDITION),
        "collaboration.social_home_team_audience_guard" => Some(COLLABORATION_SOCIAL_HOME_TEAM_AUDIENCE_GUARD_CONDITION),
        "collaboration.social_home_draft_version_guard" => Some(COLLABORATION_SOCIAL_HOME_DRAFT_VERSION_GUARD_CONDITION),
        "collaboration.social_home_comment_author_guard" => Some(COLLABORATION_SOCIAL_HOME_COMMENT_AUTHOR_GUARD_CONDITION),
        "collaboration.social_home_comment_removal_guard" => Some(COLLABORATION_SOCIAL_HOME_COMMENT_REMOVAL_GUARD_CONDITION),
        "collaboration.social_home_edit_upload_guard" => Some(COLLABORATION_SOCIAL_HOME_EDIT_UPLOAD_GUARD_CONDITION),
        "collaboration.social_home_comment_upload_guard" => Some(COLLABORATION_SOCIAL_HOME_COMMENT_UPLOAD_GUARD_CONDITION),
        "collaboration.social_home_parent_comment_guard" => Some(COLLABORATION_SOCIAL_HOME_PARENT_COMMENT_GUARD_CONDITION),
        "collaboration.messaging_attachment_guard.16" => Some(COLLABORATION_MESSAGING_ATTACHMENT_GUARD_16_CONDITION),
        "collaboration.messaging_attachment_guard.20" => Some(COLLABORATION_MESSAGING_ATTACHMENT_GUARD_20_CONDITION),
        "collaboration.messaging_attachment_guard.22" => Some(COLLABORATION_MESSAGING_ATTACHMENT_GUARD_22_CONDITION),
        "collaboration.messaging_attachment_guard.26" => Some(COLLABORATION_MESSAGING_ATTACHMENT_GUARD_26_CONDITION),
        "crm.crm_guard_attachment_account_version" => Some(CRM_GUARD_ATTACHMENT_ACCOUNT_VERSION_CONDITION),
        "crm.crm_guard_attachment_opportunity_version" => Some(CRM_GUARD_ATTACHMENT_OPPORTUNITY_VERSION_CONDITION),
        "crm.crm_guard_attachment_file_authority" => Some(CRM_GUARD_ATTACHMENT_FILE_AUTHORITY_CONDITION),
        "crm.crm_guard_attachment_file_account_source" => Some(CRM_GUARD_ATTACHMENT_FILE_ACCOUNT_SOURCE_CONDITION),
        "crm.crm_guard_attachment_file_opportunity_source" => Some(CRM_GUARD_ATTACHMENT_FILE_OPPORTUNITY_SOURCE_CONDITION),
        "crm.crm_guard_iam_current_authority" => Some(CRM_GUARD_IAM_CURRENT_AUTHORITY_CONDITION),
        "crm.crm_guard_hr_appointment" => Some(CRM_GUARD_HR_APPOINTMENT_CONDITION),
        "learning.learning_guard_sensitive_attachment_course_version" => Some(LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION_CONDITION),
        "learning.learning_guard_sensitive_attachment_assignment_version" => Some(LEARNING_GUARD_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION_CONDITION),
        "learning.learning_guard_attachment_purchase_course_source" => Some(LEARNING_GUARD_ATTACHMENT_PURCHASE_COURSE_SOURCE_CONDITION),
        "learning.learning_guard_attachment_purchase_assignment_source" => Some(LEARNING_GUARD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE_CONDITION),
        "ecommerce.ecommerce_guard_listing_version" => Some(ECOMMERCE_GUARD_LISTING_VERSION_CONDITION),
        "ecommerce.ecommerce_guard_file_authority" => Some(ECOMMERCE_GUARD_FILE_AUTHORITY_CONDITION),
        "ecommerce.ecommerce_guard_file_review" => Some(ECOMMERCE_GUARD_FILE_REVIEW_CONDITION),
        "ecommerce.ecommerce_guard_file_module" => Some(ECOMMERCE_GUARD_FILE_MODULE_CONDITION),
        "ecommerce.listing_witness_guard" => Some(ECOMMERCE_LISTING_WITNESS_GUARD_CONDITION),
        "quality.quality_rd_attach_spec_cas" => Some(QUALITY_RD_ATTACH_SPEC_CAS_CONDITION),
        "quality.quality_rd_attachment_purchase_guard_spec_release" => Some(QUALITY_RD_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE_CONDITION),
        "quality.quality_rd_attachment_purchase_guard_hold_inspect" => Some(QUALITY_RD_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT_CONDITION),
        "quality.quality_rd_attachment_purchase_guard_hold_release" => Some(QUALITY_RD_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE_CONDITION),
        "quality.quality_rd_attachment_purchase_guard_hold_hold" => Some(QUALITY_RD_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD_CONDITION),
        "platform.pl_guard_attachment_owner_version" => Some(PLATFORM_PL_GUARD_ATTACHMENT_OWNER_VERSION_CONDITION),
        "platform.pl_guard_release_version" => Some(PLATFORM_PL_GUARD_RELEASE_VERSION_CONDITION),
        "platform.pl_guard_release_latest" => Some(PLATFORM_PL_GUARD_RELEASE_LATEST_CONDITION),
        "platform.pl_guard_release_configuration" => Some(PLATFORM_PL_GUARD_RELEASE_CONFIGURATION_CONDITION),
        "platform.pl_guard_legal_release_configuration" => Some(PLATFORM_PL_GUARD_LEGAL_RELEASE_CONFIGURATION_CONDITION),
        "platform.pl_guard_release_setup" => Some(PLATFORM_PL_GUARD_RELEASE_SETUP_CONDITION),
        "platform.pl_guard_release_establishment" => Some(PLATFORM_PL_GUARD_RELEASE_ESTABLISHMENT_CONDITION),
        "platform.pl_guard_release_currency" => Some(PLATFORM_PL_GUARD_RELEASE_CURRENCY_CONDITION),
        "platform.pl_guard_pms_feature_release" => Some(PLATFORM_PL_GUARD_PMS_FEATURE_RELEASE_CONDITION),
        "platform.pl_guard_pms_legal_feature_release" => Some(PLATFORM_PL_GUARD_PMS_LEGAL_FEATURE_RELEASE_CONDITION),
        "platform.release_independent" => Some(PLATFORM_RELEASE_INDEPENDENT_CONDITION),
        "platform.pms_feature_reviewers" => Some(PLATFORM_PMS_FEATURE_REVIEWERS_CONDITION),
        "platform.pms_feature_reviewers.unbuilt" => Some(PLATFORM_PMS_FEATURE_REVIEWERS_UNBUILT_CONDITION),
        "platform.pms_legal_feature_reviewers" => Some(PLATFORM_PMS_LEGAL_FEATURE_REVIEWERS_CONDITION),
        "platform.pms_legal_feature_reviewers.unbuilt" => Some(PLATFORM_PMS_LEGAL_FEATURE_REVIEWERS_UNBUILT_CONDITION),
        "identity.workflow_assignment_guard" => Some(IDENTITY_WORKFLOW_ASSIGNMENT_GUARD_CONDITION),
        "identity.staff_company_authority_guard" => Some(IDENTITY_STAFF_COMPANY_AUTHORITY_GUARD_CONDITION),
        "identity.staff_person_assignment_guard" => Some(IDENTITY_STAFF_PERSON_ASSIGNMENT_GUARD_CONDITION),
        "identity.staff_task_configure_guard" => Some(IDENTITY_STAFF_TASK_CONFIGURE_GUARD_CONDITION),
        "identity.collaboration_home_person_guard" => Some(IDENTITY_COLLABORATION_HOME_PERSON_GUARD_CONDITION),
        "identity.payroll_mapping_review_guard" => Some(IDENTITY_PAYROLL_MAPPING_REVIEW_GUARD_CONDITION),
        "identity.payroll_run_review_guard" => Some(IDENTITY_PAYROLL_RUN_REVIEW_GUARD_CONDITION),
        "identity.payroll_batch_review_guard" => Some(IDENTITY_PAYROLL_BATCH_REVIEW_GUARD_CONDITION),
        "projects.guard_member_scope" => Some(PROJECTS_GUARD_MEMBER_SCOPE_CONDITION),
        "organization.acceptance_submit_version_check" => Some(ORGANIZATION_ACCEPTANCE_SUBMIT_VERSION_CHECK_CONDITION),
        "organization.acceptance_review_version_check" => Some(ORGANIZATION_ACCEPTANCE_REVIEW_VERSION_CHECK_CONDITION),
        "organization.acceptance_revoke_version_check" => Some(ORGANIZATION_ACCEPTANCE_REVOKE_VERSION_CHECK_CONDITION),
        "organization.attachment_holding_brand_guard" => Some(ORGANIZATION_ATTACHMENT_HOLDING_BRAND_GUARD_CONDITION),
        "organization.attachment_branch_brand_guard" => Some(ORGANIZATION_ATTACHMENT_BRANCH_BRAND_GUARD_CONDITION),
        "organization.attachment_company_storefront_brand_guard" => Some(ORGANIZATION_ATTACHMENT_COMPANY_STOREFRONT_BRAND_GUARD_CONDITION),
        "organization.attachment_node_version_guard" => Some(ORGANIZATION_ATTACHMENT_NODE_VERSION_GUARD_CONDITION),
        "organization.attachment_change_version_guard" => Some(ORGANIZATION_ATTACHMENT_CHANGE_VERSION_GUARD_CONDITION),
        "organization.dept_auth_guard_owner_power" => Some(ORGANIZATION_DEPT_AUTH_GUARD_OWNER_POWER_CONDITION),
        "organization.dept_auth_guard_appointment_version" => Some(ORGANIZATION_DEPT_AUTH_GUARD_APPOINTMENT_VERSION_CONDITION),
        "organization.dept_auth_guard_flow_version" => Some(ORGANIZATION_DEPT_AUTH_GUARD_FLOW_VERSION_CONDITION),
        "organization.org_guard_appointed_hr_seat" => Some(ORGANIZATION_ORG_GUARD_APPOINTED_HR_SEAT_CONDITION),
        "organization.org_guard_appointed_policy_person" => Some(ORGANIZATION_ORG_GUARD_APPOINTED_POLICY_PERSON_CONDITION),
        "organization.org_guard_appointed_policy_authority" => Some(ORGANIZATION_ORG_GUARD_APPOINTED_POLICY_AUTHORITY_CONDITION),
        "organization.org_guard_change_version_submitted" => Some(ORGANIZATION_ORG_GUARD_CHANGE_VERSION_SUBMITTED_CONDITION),
        "organization.org_guard_independent_review" => Some(ORGANIZATION_ORG_GUARD_INDEPENDENT_REVIEW_CONDITION),
        "organization.org_guard_node_version" => Some(ORGANIZATION_ORG_GUARD_NODE_VERSION_CONDITION),
        "organization.org_guard_branch_active" => Some(ORGANIZATION_ORG_GUARD_BRANCH_ACTIVE_CONDITION),
        "organization.planning_resource_branch_guard" => Some(ORGANIZATION_PLANNING_RESOURCE_BRANCH_GUARD_CONDITION),
        "organization.org_guard_node_no_children" => Some(ORGANIZATION_ORG_GUARD_NODE_NO_CHILDREN_CONDITION),
        "organization.org_guard_node_slug_available" => Some(ORGANIZATION_ORG_GUARD_NODE_SLUG_AVAILABLE_CONDITION),
        "organization.org_guard_relocation_head" => Some(ORGANIZATION_ORG_GUARD_RELOCATION_HEAD_CONDITION),
        "organization.org_guard_relocation_head_absent" => Some(ORGANIZATION_ORG_GUARD_RELOCATION_HEAD_ABSENT_CONDITION),
        "organization.org_guard_relocation_legacy_head" => Some(ORGANIZATION_ORG_GUARD_RELOCATION_LEGACY_HEAD_CONDITION),
        "organization.org_guard_relocation_legacy_head_absent" => Some(ORGANIZATION_ORG_GUARD_RELOCATION_LEGACY_HEAD_ABSENT_CONDITION),
        "organization.org_guard_relocation_flow" => Some(ORGANIZATION_ORG_GUARD_RELOCATION_FLOW_CONDITION),
        "organization.org_guard_relocation_flow_absent" => Some(ORGANIZATION_ORG_GUARD_RELOCATION_FLOW_ABSENT_CONDITION),
        "organization.org_guard_change_version_editable" => Some(ORGANIZATION_ORG_GUARD_CHANGE_VERSION_EDITABLE_CONDITION),
        "organization.org_guard_conversation_rollout_open" => Some(ORGANIZATION_ORG_GUARD_CONVERSATION_ROLLOUT_OPEN_CONDITION),
        "organization.org_guard_conversation_rollout_prod" => Some(ORGANIZATION_ORG_GUARD_CONVERSATION_ROLLOUT_PROD_CONDITION),
        "organization.org_guard_node_active_scope" => Some(ORGANIZATION_ORG_GUARD_NODE_ACTIVE_SCOPE_CONDITION),
        "organization.org_guard_organization_graph" => Some(ORGANIZATION_ORG_GUARD_ORGANIZATION_GRAPH_CONDITION),
        "organization.people_directory_guard_department" => Some(ORGANIZATION_PEOPLE_DIRECTORY_GUARD_DEPARTMENT_CONDITION),
        "organization.people_hire_placement_guard" => Some(ORGANIZATION_PEOPLE_HIRE_PLACEMENT_GUARD_CONDITION),
        "organization.spending_template_guard" => Some(ORGANIZATION_SPENDING_TEMPLATE_GUARD_CONDITION),
        "organization.staff_settings_guard_level_version" => Some(ORGANIZATION_STAFF_SETTINGS_GUARD_LEVEL_VERSION_CONDITION),
        "organization.staff_settings_guard_level_active" => Some(ORGANIZATION_STAFF_SETTINGS_GUARD_LEVEL_ACTIVE_CONDITION),
        "organization.staff_settings_guard_department" => Some(ORGANIZATION_STAFF_SETTINGS_GUARD_DEPARTMENT_CONDITION),
        "organization.staff_settings_guard_head_version" => Some(ORGANIZATION_STAFF_SETTINGS_GUARD_HEAD_VERSION_CONDITION),
        "planning.active_resource_version" => Some(PLANNING_ACTIVE_RESOURCE_VERSION_CONDITION),
        "planning.calendar_version" => Some(PLANNING_CALENDAR_VERSION_CONDITION),
        "planning.released_capacity" => Some(PLANNING_RELEASED_CAPACITY_CONDITION),
        "agent.ag_guard_private_session" => Some(AGENT_AG_GUARD_PRIVATE_SESSION_CONDITION),
        "commerce.commerce_rd_guard_attachment_file_scope_inventory_prepare" => Some(COMMERCE_RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_CONDITION),
        "commerce.commerce_rd_guard_attachment_file_scope_inventory_prepare_purchase" => Some(COMMERCE_RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE_CONDITION),
        "commerce.commerce_rd_guard_attachment_file_scope_purchase" => Some(COMMERCE_RD_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE_CONDITION),
        "commerce.commerce_rd_guard_attachment_file_scope_sales" => Some(COMMERCE_RD_GUARD_ATTACHMENT_FILE_SCOPE_SALES_CONDITION),
        "commerce.commerce_rd_guard_attachment_order_version" => Some(COMMERCE_RD_GUARD_ATTACHMENT_ORDER_VERSION_CONDITION),
        "commerce.commerce_rd_guard_attachment_product_version" => Some(COMMERCE_RD_GUARD_ATTACHMENT_PRODUCT_VERSION_CONDITION),
        "commerce.commerce_rd_guard_attachment_purchase_order_version" => Some(COMMERCE_RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION_CONDITION),
        "commerce.commerce_rd_guard_attachment_return_version" => Some(COMMERCE_RD_GUARD_ATTACHMENT_RETURN_VERSION_CONDITION),
        "commerce.commerce_rd_guard_fulfillment_order_version" => Some(COMMERCE_RD_GUARD_FULFILLMENT_ORDER_VERSION_CONDITION),
        "commerce.commerce_rd_guard_attachment_source_fulfillment" => Some(COMMERCE_RD_GUARD_ATTACHMENT_SOURCE_FULFILLMENT_CONDITION),
        "commerce.commerce_rd_guard_attachment_source_order" => Some(COMMERCE_RD_GUARD_ATTACHMENT_SOURCE_ORDER_CONDITION),
        "commerce.commerce_rd_guard_attachment_source_return" => Some(COMMERCE_RD_GUARD_ATTACHMENT_SOURCE_RETURN_CONDITION),
        "commerce.commerce_rd_transit_active_location" => Some(COMMERCE_RD_TRANSIT_ACTIVE_LOCATION_CONDITION),
        "commerce.commerce_rd_transit_product_version" => Some(COMMERCE_RD_TRANSIT_PRODUCT_VERSION_CONDITION),
        "inventory.inventory_rd_transit_version_guard" => Some(INVENTORY_RD_TRANSIT_VERSION_GUARD_CONDITION),
        "inventory.inventory_rd_transit_approved_source_guard" => Some(INVENTORY_RD_TRANSIT_APPROVED_SOURCE_GUARD_CONDITION),
        "inventory.inventory_rd_transit_movement_date_guard" => Some(INVENTORY_RD_TRANSIT_MOVEMENT_DATE_GUARD_CONDITION),
        "inventory.inventory_rd_transit_dispatch_lot_guard" => Some(INVENTORY_RD_TRANSIT_DISPATCH_LOT_GUARD_CONDITION),
        "inventory.inventory_rd_transit_target_lot_version_guard" => Some(INVENTORY_RD_TRANSIT_TARGET_LOT_VERSION_GUARD_CONDITION),
        "inventory.inventory_rd_transit_target_lot_absent_guard" => Some(INVENTORY_RD_TRANSIT_TARGET_LOT_ABSENT_GUARD_CONDITION),
        "inventory.inventory_rd_transit_pending_loss_guard" => Some(INVENTORY_RD_TRANSIT_PENDING_LOSS_GUARD_CONDITION),
        "commerce.commerce_rd_guard_fulfillment_invoice_absent" => Some(COMMERCE_RD_GUARD_FULFILLMENT_INVOICE_ABSENT_CONDITION),
        "commerce.commerce_rd_guard_invoice_goods_carrying" => Some(COMMERCE_RD_GUARD_INVOICE_GOODS_CARRYING_CONDITION),
        "commerce.commerce_rd_guard_mfg_functional_currency" => Some(COMMERCE_RD_GUARD_MFG_FUNCTIONAL_CURRENCY_CONDITION),
        "commerce.commerce_rd_guard_mfg_inventory_mapping" => Some(COMMERCE_RD_GUARD_MFG_INVENTORY_MAPPING_CONDITION),
        "commerce.commerce_rd_guard_order_confirmed_version" => Some(COMMERCE_RD_GUARD_ORDER_CONFIRMED_VERSION_CONDITION),
        "commerce.commerce_rd_guard_order_line_fulfillable" => Some(COMMERCE_RD_GUARD_ORDER_LINE_FULFILLABLE_CONDITION),
        "commerce.commerce_rd_guard_order_state" => Some(COMMERCE_RD_GUARD_ORDER_STATE_CONDITION),
        "commerce.commerce_rd_guard_order_states" => Some(COMMERCE_RD_GUARD_ORDER_STATES_CONDITION),
        "commerce.commerce_rd_guard_posting_absent" => Some(COMMERCE_RD_GUARD_POSTING_ABSENT_CONDITION),
        "commerce.commerce_rd_guard_product_active_version" => Some(COMMERCE_RD_GUARD_PRODUCT_ACTIVE_VERSION_CONDITION),
        "commerce.commerce_rd_guard_product_company_active" => Some(COMMERCE_RD_GUARD_PRODUCT_COMPANY_ACTIVE_CONDITION),
        "commerce.commerce_rd_guard_product_company_version" => Some(COMMERCE_RD_GUARD_PRODUCT_COMPANY_VERSION_CONDITION),
        "commerce.commerce_rd_guard_record_source_order" => Some(COMMERCE_RD_GUARD_RECORD_SOURCE_ORDER_CONDITION),
        "commerce.commerce_rd_guard_refund_cash_account" => Some(COMMERCE_RD_GUARD_REFUND_CASH_ACCOUNT_CONDITION),
        "commerce.commerce_rd_guard_refund_foreign_credit" => Some(COMMERCE_RD_GUARD_REFUND_FOREIGN_CREDIT_CONDITION),
        "commerce.commerce_rd_guard_return_credit_capacity" => Some(COMMERCE_RD_GUARD_RETURN_CREDIT_CAPACITY_CONDITION),
        "commerce.commerce_rd_guard_return_invoice_unrejected" => Some(COMMERCE_RD_GUARD_RETURN_INVOICE_UNREJECTED_CONDITION),
        "commerce.commerce_rd_guard_return_line_remaining" => Some(COMMERCE_RD_GUARD_RETURN_LINE_REMAINING_CONDITION),
        "commerce.commerce_rd_guard_return_pending_approved" => Some(COMMERCE_RD_GUARD_RETURN_PENDING_APPROVED_CONDITION),
        "commerce.commerce_rd_guard_return_requested_version" => Some(COMMERCE_RD_GUARD_RETURN_REQUESTED_VERSION_CONDITION),
        "commerce.commerce_rd_guard_return_version" => Some(COMMERCE_RD_GUARD_RETURN_VERSION_CONDITION),
        "commerce.commerce_rd_guard_sales_source_order" => Some(COMMERCE_RD_GUARD_SALES_SOURCE_ORDER_CONDITION),
        "commerce.commerce_rd_guard_service_refund_cash_source" => Some(COMMERCE_RD_GUARD_SERVICE_REFUND_CASH_SOURCE_CONDITION),
        "commerce.commerce_rd_guard_stock_absent" => Some(COMMERCE_RD_GUARD_STOCK_ABSENT_CONDITION),
        "commerce.commerce_rd_guard_stock_available" => Some(COMMERCE_RD_GUARD_STOCK_AVAILABLE_CONDITION),
        "commerce.commerce_rd_guard_stock_issue" => Some(COMMERCE_RD_GUARD_STOCK_ISSUE_CONDITION),
        "commerce.commerce_rd_guard_stock_reserve_availability" => Some(COMMERCE_RD_GUARD_STOCK_RESERVE_AVAILABILITY_CONDITION),
        "commerce.commerce_rd_guard_stock_snapshot" => Some(COMMERCE_RD_GUARD_STOCK_SNAPSHOT_CONDITION),
        "commerce.commerce_rd_guard_stock_version" => Some(COMMERCE_RD_GUARD_STOCK_VERSION_CONDITION),
        "commerce.commerce_rd_guard_stock_warehouse_empty" => Some(COMMERCE_RD_GUARD_STOCK_WAREHOUSE_EMPTY_CONDITION),
        "commerce.commerce_rd_guard_transfer_stock_snapshot" => Some(COMMERCE_RD_GUARD_TRANSFER_STOCK_SNAPSHOT_CONDITION),
        "commerce.commerce_rd_guard_warehouse_branch_version_active" => Some(COMMERCE_RD_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE_CONDITION),
        "commerce.commerce_rd_guard_warehouse_company_active" => Some(COMMERCE_RD_GUARD_WAREHOUSE_COMPANY_ACTIVE_CONDITION),
        "commerce.commerce_rd_guard_warehouse_company_branch_version" => Some(COMMERCE_RD_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION_CONDITION),
        "commerce.commerce_rd_guard_warehouse_product_active" => Some(COMMERCE_RD_GUARD_WAREHOUSE_PRODUCT_ACTIVE_CONDITION),
        "commerce.commerce_rd_guard_warehouse_version_active" => Some(COMMERCE_RD_GUARD_WAREHOUSE_VERSION_ACTIVE_CONDITION),
        "marketing.marketing_guard_attachment_asset_version" => Some(MARKETING_GUARD_ATTACHMENT_ASSET_VERSION_CONDITION),
        "marketing.marketing_guard_attachment_campaign_version" => Some(MARKETING_GUARD_ATTACHMENT_CAMPAIGN_VERSION_CONDITION),
        "marketing.marketing_guard_form_content_exists" => Some(MARKETING_GUARD_FORM_CONTENT_EXISTS_CONDITION),
        "marketing.marketing_guard_module_member_exists" => Some(MARKETING_GUARD_MODULE_MEMBER_EXISTS_CONDITION),
        "marketing.marketing_guard_attachment_reviewer" => Some(MARKETING_GUARD_ATTACHMENT_REVIEWER_CONDITION),
        "marketing.marketing_guard_file_authority" => Some(MARKETING_GUARD_FILE_AUTHORITY_CONDITION),
        "marketing.attachment_source_asset_witness_guard" => Some(MARKETING_ATTACHMENT_SOURCE_ASSET_WITNESS_GUARD_CONDITION),
        "marketing.attachment_source_campaign_witness_guard" => Some(MARKETING_ATTACHMENT_SOURCE_CAMPAIGN_WITNESS_GUARD_CONDITION),
        "finance.finance_rd_guard_transit_open_period" => Some(FINANCE_RD_GUARD_TRANSIT_OPEN_PERIOD_CONDITION),
        "finance.finance_rd_guard_transit_loss_account" => Some(FINANCE_RD_GUARD_TRANSIT_LOSS_ACCOUNT_CONDITION),
        "finance.finance_rd_guard_transit_loss_period" => Some(FINANCE_RD_GUARD_TRANSIT_LOSS_PERIOD_CONDITION),
        _ => None,
    }
}
pub fn company_bind_indices(sql: &str) -> Vec<usize> {
    let lower = sql.to_ascii_lowercase();
    let mut indices = Vec::new();
    let mut bind = 0usize;
    let mut quote: Option<u8> = None;
    let bytes = lower.as_bytes();
    let mut position = 0usize;
    while position < bytes.len() {
        let byte = bytes[position];
        match quote {
            Some(active) => {
                if byte == active {
                    if bytes.get(position + 1) == Some(&active) {
                        position += 1;
                    } else {
                        quote = None;
                    }
                }
            }
            None if byte == b'\'' || byte == b'"' => {
                quote = Some(byte);
            }
            None if byte == b'?' => {
                bind += 1;
                let prefix = lower[..position].trim_end();
                let lhs = prefix
                    .strip_suffix('=')
                    .map(str::trim_end)
                    .unwrap_or(prefix);
                if lhs.ends_with("company_id")
                    || lhs.ends_with("companyid'")
                    || lhs.ends_with("\"company_id\"")
                {
                    indices.push(bind);
                }
            }
            None => {}
        }
        position += 1;
    }
    indices
}

pub fn assertion_statement(
    key: &str,
    step: &str,
    condition: &str,
    args: Vec<Value>,
) -> Result<WorkflowWave3Statement, BusinessError> {
    if condition.trim().is_empty()
        || condition.chars().count() > 32768
        || condition.contains(';')
        || condition.contains("--")
        || condition.contains("/*")
        || condition.contains("*/")
    {
        return Err(invalid());
    }
    let sql = ASSERTION_GUARD_TEMPLATE.replace("%ASSERTION_CONDITION%", condition);
    let mut values = Vec::with_capacity(args.len() + 2);
    values.push(Value::String(key.to_owned()));
    values.push(Value::String(step.to_owned()));
    values.extend(args);
    if sql.matches('?').count() != values.len() {
        return Err(invalid());
    }
    Ok(WorkflowWave3Statement { sql, values })
}
pub const WF_NATIVE_FINANCE_BOOK_ADJUSTMENT_EFFECTS_4: &str =
    "wf_native_finance_book_adjustment_effects_4";
pub const WF_NATIVE_FINANCE_BUSINESS_CONTRACT_EFFECTS_5: &str =
    "wf_native_finance_business_contract_effects_5";
pub const WF_NATIVE_FINANCE_OWNER_DECISION_EFFECTS_6: &str =
    "wf_native_finance_owner_decision_effects_6";
pub const WF_NATIVE_FINANCE_OWNER_DECISION_EFFECTS_7: &str =
    "wf_native_finance_owner_decision_effects_7";
pub const WF_NATIVE_INVENTORY_COUNTS_SOURCES_8: &str = "wf_native_inventory_counts_sources_8";
pub const WF_NATIVE_INVENTORY_TRANSFERS_SOURCES_9: &str = "wf_native_inventory_transfers_sources_9";
pub const WF_NATIVE_LEAVE_REVIEW_FACTS_10: &str = "wf_native_leave_review_facts_10";
pub const WF_NATIVE_PAYROLL_OWNER_FACTS_11: &str = "wf_native_payroll_owner_facts_11";
pub const WF_NATIVE_PAYROLL_OWNER_FACTS_12: &str = "wf_native_payroll_owner_facts_12";
pub const WF_NATIVE_PAYROLL_OWNER_FACTS_13: &str = "wf_native_payroll_owner_facts_13";
pub const WF_NATIVE_PAYROLL_OWNER_FACTS_14: &str = "wf_native_payroll_owner_facts_14";
pub const WF_NATIVE_PAYROLL_OWNER_FACTS_15: &str = "wf_native_payroll_owner_facts_15";
pub const WF_NATIVE_PAYROLL_OWNER_FACTS_16: &str = "wf_native_payroll_owner_facts_16";
pub const WF_NATIVE_PAYROLL_STATUTORY_DECISION_EFFECTS_17: &str =
    "wf_native_payroll_statutory_decision_effects_17";
pub const WF_NATIVE_PEOPLE_EVALUATION_FACTS_18: &str = "wf_native_people_evaluation_facts_18";
pub const WF_NATIVE_PEOPLE_LIFECYCLE_AUDIT_EFFECTS_19: &str =
    "wf_native_people_lifecycle_audit_effects_19";
pub const WF_NATIVE_RUNTIME_JOB_EFFECTS_20: &str = "wf_native_runtime_job_effects_20";
pub const WF_NATIVE_RUNTIME_JOB_EFFECTS_21: &str = "wf_native_runtime_job_effects_21";
pub const WF_NATIVE_RUNTIME_JOB_EFFECTS_22: &str = "wf_native_runtime_job_effects_22";
pub const WF_NATIVE_RUNTIME_JOB_EFFECTS_23: &str = "wf_native_runtime_job_effects_23";
pub const WF_NATIVE_SYSTEM_PAYROLL_PREVIEW_EVENTS_24: &str =
    "wf_native_system_payroll_preview_events_24";
pub const WF_NATIVE_SYSTEM_PAYROLL_PREVIEW_EVENTS_25: &str =
    "wf_native_system_payroll_preview_events_25";
pub const WF_NATIVE_FINANCE_BUSINESS_CONTRACT_RESIDUAL: &str =
    "wf_native_finance_business_contract_residual";
pub const WF_NATIVE_TECH_PROVISION_OUTBOX: &str = "wf_native_tech_provision_outbox";
pub const WF_NATIVE_LIFECYCLE_OUTBOX: &str = "wf_native_lifecycle_outbox";
pub const WF_NATIVE_LIFECYCLE_WORKER_OUTBOX: &str = "wf_native_lifecycle_worker_outbox";
/// Owner-authored caller-unit reads for the Work UI staff facts family. The
/// mounted wave3-command planner resolves these to fixed SELECT statements;
/// the TypeScript bridge executes them on the caller's open unit. No SQL is
/// accepted from the wire and no command receipt/assertion kind is changed.
pub const WF_NATIVE_WORK_UI_APPROVAL_QUEUE: &str = "wf_native_work_ui_approval_queue";
pub const WF_NATIVE_WORK_UI_BETA_APPROVAL: &str = "wf_native_work_ui_beta_approval";
/// Owner-authored caller-unit read for the leave evidence decision family. The
/// mounted wave3-command planner resolves it to one fixed SELECT on the
/// Workflow-owned approval tables; the TypeScript bridge executes it on the
/// caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_LEAVE_EVIDENCE_DECISION: &str = "wf_native_leave_evidence_decision";
/// Owner-authored caller-unit read for the spending settings history family.
/// The mounted wave3-command planner resolves it to one fixed SELECT on the
/// Workflow-owned audit ledger; the TypeScript bridge executes it on the
/// caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_SPENDING_SETTINGS_HISTORY: &str = "wf_native_spending_settings_history";
/// Owner-authored caller-unit read for the operations staff task alert
/// approver family. The mounted wave3-command planner resolves it to one fixed
/// SELECT on the Workflow-owned approval tables; the TypeScript bridge executes
/// it on the caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_STAFF_TASK_ALERT_APPROVERS: &str = "wf_native_staff_task_alert_approvers";
/// Owner-authored caller-unit read for the department approval queue family.
/// The mounted wave3-command planner resolves it to one fixed SELECT on the
/// Workflow-owned approval tables; the TypeScript bridge executes it on the
/// caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE: &str = "wf_native_department_approval_queue";
/// Owner-authored caller-unit reads for the work report facts family. The
/// mounted wave3-command planner resolves each to one fixed SELECT on the
/// Workflow-owned approval tables; the TypeScript bridge executes it on the
/// caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_WORK_REPORT_DECISIONS: &str = "wf_native_work_report_decisions";
pub const WF_NATIVE_WORK_REPORT_SAVED_ROUTES: &str = "wf_native_work_report_saved_routes";
/// Owner-authored caller-unit read for the approval administration queue family.
/// The mounted wave3-command planner resolves it to one fixed SELECT on the
/// Workflow-owned approval tables; the TypeScript bridge executes it on the
/// caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_APPROVAL_ADMINISTRATION_QUEUE: &str = "wf_native_approval_administration_queue";
/// Owner-authored caller-unit read for the legal decision history family. The
/// mounted wave3-command planner resolves it to one fixed SELECT on the
/// Workflow-owned approval tables; the TypeScript bridge executes it on the
/// caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_LEGAL_DECISION_HISTORY: &str = "wf_native_legal_decision_history";
/// Owner-authored caller-unit read for the flow planning definitions instance
/// family. The mounted wave3-command planner resolves it to one fixed SELECT
/// on the Workflow-owned approval tables; the TypeScript bridge executes it on
/// the caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_FLOW_DEFINITIONS_INSTANCE: &str = "wf_native_flow_definitions_instance";
/// Owner-authored caller-unit point reads for the current approval instance and
/// its by-id reroute lookup. Each is byte-identical to the retired TypeScript
/// literal and company-scoped; the planner resolves it to one fixed SELECT
/// executed on the caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_APPROVAL_INSTANCE_CURRENT: &str = "wf_native_approval_instance_current";
pub const WF_NATIVE_APPROVAL_INSTANCE_BY_ID: &str = "wf_native_approval_instance_by_id";
/// Owner-authored caller-unit read for the approval-step list shared by the flow
/// definitions and legal route projections. Byte-identical to the retired
/// TypeScript literal; the planner executes it on the caller's open unit with no
/// receipt/assertion semantics.
pub const WF_NATIVE_APPROVAL_STEPS_BY_INSTANCE: &str = "wf_native_approval_steps_by_instance";
/// Owner-authored caller-unit reads for the company-scoped flow-routes family.
/// Each is byte-identical to the retired TypeScript literal it replaces; the
/// planner resolves it to one fixed SELECT executed on the caller's open unit
/// and carries no receipt/assertion semantics.
pub const WF_NATIVE_FLOW_ROUTES_BY_COMPANY: &str = "wf_native_flow_routes_by_company";
pub const WF_NATIVE_FLOW_ROUTES_BY_COMPANY_KIND_RECORD: &str =
    "wf_native_flow_routes_by_company_kind_record";
/// Owner-authored caller-unit reads for the company-scoped flow-defaults and
/// flow-route steps family. Each is byte-identical to the retired TypeScript
/// literal it replaces; the planner resolves it to one fixed SELECT executed on
/// the caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_FLOW_DEFAULTS_BY_COMPANY: &str = "wf_native_flow_defaults_by_company";
pub const WF_NATIVE_FLOW_DEFAULTS_REVISION: &str = "wf_native_flow_defaults_revision";
pub const WF_NATIVE_FLOW_DEFAULTS_BY_KIND_REVISION: &str =
    "wf_native_flow_defaults_by_kind_revision";
pub const WF_NATIVE_FLOW_ROUTES_STEPS_JSON: &str = "wf_native_flow_routes_steps_json";
/// Owner-authored caller-unit read for the finance sales-invoice completion
/// receipt family. The mounted wave3-command planner resolves it to one fixed
/// SELECT on the Workflow-owned command ledger; the TypeScript bridge executes
/// it on the caller's open company unit and carries no receipt/assertion
/// semantics.
pub const WF_NATIVE_FINANCE_SALES_COMPLETION: &str = "wf_native_finance_sales_completion";
/// Owner-authored caller-unit read for the finance AI source revision family.
/// The mounted wave3-command planner resolves it to one fixed SELECT on the
/// Workflow-owned command ledger; the TypeScript bridge executes it on the
/// caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_FINANCE_SOURCE_REVISION: &str = "wf_native_finance_source_revision";
/// Owner-authored caller-unit read for the project worker startup command
/// evidence image family. The mounted wave3-command planner resolves it to one
/// fixed SELECT on the Workflow-owned command ledger; the TypeScript bridge
/// executes it on the caller's open company unit and carries no receipt or
/// assertion semantics. Cross-owner assertion fragments remain in the caller.
pub const WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE: &str = "wf_native_project_worker_command_evidence";
/// Owner-authored caller-unit read for the canonical replay receipt read. The
/// mounted wave3-command planner resolves it to one fixed SELECT with the exact
/// six-column receipt shape; the TypeScript bridge executes it on the caller's
/// open unit and carries no receipt/audit/outbox write ledger. The read is
/// keyed by command id only (no company predicate), preserving the original
/// caller-unit semantics; authority is revalidated by the command application.
pub const WF_NATIVE_COMMAND_RECEIPT_REPLAY: &str = "wf_native_command_receipt_replay";
/// Owner-authored caller-unit point read for the previous cycle of an open
/// approval request. Byte-identical to the retired TypeScript literal; the
/// mounted wave3-command planner resolves it to one fixed SELECT executed on
/// the caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_OPEN_APPROVAL_PREVIOUS: &str = "wf_native_open_approval_previous";
/// Owner-authored caller-unit point read for one record's approval view
/// history. Byte-identical to the retired TypeScript literal, SELECT-only and
/// company-scoped; the planner resolves it to one fixed SELECT executed on the
/// caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_APPROVAL_VIEW_HISTORY: &str = "wf_native_approval_view_history";
/// Owner-authored caller-unit read for the batched expense approval view
/// history. Byte-identical to the retired TypeScript literal, SELECT-only and
/// company-scoped; the planner resolves it to one fixed SELECT executed on the
/// caller's open unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_APPROVAL_VIEW_HISTORY_BATCH: &str = "wf_native_approval_view_history_batch";
/// Owner-authored caller-unit reads for the approval-step approver family. The
/// mounted wave3-command planner resolves each to one fixed SELECT byte-identical
/// to the retired TypeScript literal; the TypeScript bridge executes it on the
/// caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_APPROVAL_STEPS_APPROVER: &str = "wf_native_approval_steps_approver";
pub const WF_NATIVE_APPROVAL_STEPS_BATCH: &str = "wf_native_approval_steps_batch";
/// Owner-authored caller-unit read for the expense batch instances family. The
/// mounted wave3-command planner resolves it to one fixed SELECT byte-identical
/// to the retired TypeScript literal; the TypeScript bridge executes it on the
/// caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_EXPENSE_BATCH_INSTANCES: &str = "wf_native_expense_batch_instances";
/// Owner-authored caller-unit read for the calendar index audit-history family.
/// Byte-identical to the retired TypeScript literal, SELECT-only and
/// company-scoped; the planner resolves it to one fixed SELECT executed on the
/// caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_CALENDAR_INDEX_FACTS: &str = "wf_native_calendar_index_facts";
/// Owner-authored caller-unit read for record-details audit history. The
/// mounted wave3-command planner resolves it to one fixed SELECT byte-identical
/// to the retired TypeScript literal; the TypeScript bridge executes it on the
/// caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_RECORD_DETAILS_HISTORY: &str = "wf_native_record_details_history";
/// Owner-authored caller-unit read for the Inventory closed audit-history family.
/// Byte-identical to the retired TypeScript literal shared by the count and
/// transfer owner sources; the planner resolves it to one fixed SELECT executed
/// on the caller's open company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_INVENTORY_AUDIT_HISTORY: &str = "wf_native_inventory_audit_history";
/// Owner-authored caller-unit reads for the company-scoped flow-event history
/// family. Each is byte-identical to the retired TypeScript generator output;
/// the planner resolves it to one fixed SELECT executed on the caller's open
/// company unit and carries no receipt/assertion semantics.
pub const WF_NATIVE_FLOW_EVENTS_HISTORY: &str = "wf_native_flow_events_history";
pub const WF_NATIVE_FLOW_EVENTS_RECORD_HISTORY: &str = "wf_native_flow_events_record_history";
/// Owner-authored caller-unit point reads and held source statements for the
/// whole-statement JSON contract family. Each arm is byte-identical to the
/// retired JSON value it replaces; the planner resolves it to one fixed
/// statement executed on the caller's open unit with no receipt/assertion
/// ledger (held arms) or as a plain caller-unit statement (clear).
pub const WF_NATIVE_READ_APPROVAL_STEP_BY_ORDINAL: &str =
    "wf_native_read_approval_step_by_ordinal";
pub const WF_NATIVE_READ_APPROVAL_STEP_APPROVER_BY_ORDINAL: &str =
    "wf_native_read_approval_step_approver_by_ordinal";
pub const WF_NATIVE_READ_COMMAND_RECEIPT_RECORD_ID: &str =
    "wf_native_read_command_receipt_record_id";
pub const WF_NATIVE_READ_COMMAND_RECEIPT_RESULT_BY_OPERATION: &str =
    "wf_native_read_command_receipt_result_by_operation";
pub const WF_NATIVE_READ_COMMAND_RECEIPT_OPERATION: &str =
    "wf_native_read_command_receipt_operation";
pub const WF_NATIVE_LOCK_WORK_SETTLEMENT_SOURCES: &str =
    "wf_native_lock_work_settlement_sources";
pub const WF_NATIVE_LOCK_WORK_TASK_SOURCES: &str = "wf_native_lock_work_task_sources";
pub const WF_NATIVE_COMMAND_ASSERTION_CLEAR: &str = "wf_native_command_assertion_clear";
/// Owner-authored closed override-independent assertion. The caller supplies
/// the command id, step, positional binds and the step selector as the last
/// value; the planner renders the assertion only when that selector
/// byte-matches `override-independent` and substitutes the Rust owner's own
/// copy of the condition. Unknown selectors fail closed.
pub const WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION: &str =
    "wf_native_override_independent_assertion";
/// Closed override-independent condition, byte-identical to the retired
/// contract value; consumed by the planner admission and the decision guards.
pub const OVERRIDE_INDEPENDENT_CONDITION: &str = "NOT iam_same_person(?, ?, ?) AND (?::text IS NULL OR NOT iam_same_person(?, ?, ?)) AND NOT EXISTS(SELECT 1 FROM approval_steps s WHERE s.instance_id=? AND s.ordinal<? AND s.state='approved' AND iam_same_person(s.approver_user_id,?,?))";
/// Byte-exact caller-unit statements for the retired read-source contract,
/// named by the registry twins so the arms below never duplicate literals.
pub const APPROVAL_STEPS_BY_INSTANCE_SQL: &str =
    "SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal";
pub const APPROVAL_STEP_BY_ORDINAL_SQL: &str =
    "SELECT * FROM approval_steps WHERE instance_id=? AND ordinal=?";
pub const APPROVAL_STEP_APPROVER_BY_ORDINAL_SQL: &str =
    "SELECT approver_user_id FROM approval_steps WHERE instance_id=? AND ordinal=?";
pub const COMMAND_RECEIPT_RECORD_ID_SQL: &str =
    "SELECT record_id FROM command_receipts WHERE command_id=?";
pub const COMMAND_RECEIPT_RESULT_BY_OPERATION_SQL: &str =
    "SELECT result_json FROM command_receipts WHERE command_id=? AND operation=?";
pub const COMMAND_RECEIPT_OPERATION_SQL: &str =
    "SELECT operation FROM command_receipts WHERE command_id=?";
pub const WORK_SETTLEMENT_READ_LOCK_SQL: &str = "LOCK TABLE approval_instances,approval_steps,approval_decisions,outbox_events IN SHARE MODE";
pub const WORK_TASK_SOURCE_LOCK_SQL: &str = "LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE";
pub const COMMAND_ASSERTION_CLEAR_SQL: &str =
    "DELETE FROM command_assertions WHERE command_id=?";
/// Owner-authored closed asset attachment kinds. The guard caller supplies
/// the command id, step, positional binds and the owner-version selector
/// as the last value; the planner renders the assertion only when that
/// selector byte-matches `asset-attachment-owner-version` and substitutes
/// the Rust owner's own copy of the condition. The version step plans with
/// exactly three binds, and the zero-bind Finance physical lock rides the
/// wire with its single `asset-financial-physical` selector value. Unknown
/// selectors, types or arities fail closed.
pub const WF_NATIVE_ASSET_ATTACHMENT_ASSERTION: &str =
    "wf_native_asset_attachment_assertion";
pub const WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP: &str =
    "wf_native_asset_attachment_version_step";
pub const WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK: &str =
    "wf_native_asset_financial_physical_lock";
/// Closed asset attachment owner-version condition, byte-identical to the
/// retired JSON contract value.
pub const ASSET_ATTACHMENT_OWNER_VERSION_CONDITION: &str =
    "EXISTS(SELECT 1 FROM operational_assets WHERE id=? AND company_id=? AND version=?)";
pub const SALES_PRICE_LIST_ACTIVE_CONDITION: &str =
    "EXISTS(SELECT 1 FROM sales_price_lists WHERE id=? AND company_id=? AND version=? AND status='active' AND valid_from<=? AND valid_until>=?)";
pub const COLLABORATION_MESSAGING_ROOM_ACCESS_GUARD_CONDITION: &str = concat!(
        "EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=? AND r.company_id=? AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS ",
        "NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ",
        "((r.organization_node_id IS NULL AND ((r.kind IN ('direct','group') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind='channel' ",
        "AND EXISTS(SELECT 1 FROM messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE ",
        "m.room_id=r.id AND m.user_id=?))))) OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND ",
        "n.company_id=r.company_id AND n.status='active' AND EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE ",
        "op.company_id=n.company_id AND op.user_id=? AND op.status='active' AND op.merged_into_id IS NULL\n    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ",
        "ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))\n    AND (SELECT count(*) FROM hr_engagements other ",
        "WHERE other.person_id=op.id AND other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND ",
        "(other.end_date IS NULL OR other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1\n    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR ",
        "(n.kind='department' AND oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL ",
        "AND oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))))))"
    );
pub const COLLABORATION_MESSAGING_MEMBER_ACCESS_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const COLLABORATION_MESSAGING_TEAM_MEMBER_ACCESS_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM messaging_team_members WHERE team_id=? AND user_id=?)";
pub const COLLABORATION_MESSAGING_TEAM_OWNER_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM messaging_teams WHERE id=? AND company_id=? AND owner_id=?)";
pub const COLLABORATION_MESSAGING_FILE_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM messaging_files WHERE id=? AND room_id=? AND created_by=? AND message_id IS NULL)";
pub const COLLABORATION_SOCIAL_SOURCE_PUBLISHED_GUARD_CONDITION: &str = concat!(
        "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=? AND p.company_id=? AND p.version=? AND p.state='published' AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND ",
        "a.company_id=p.company_id AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (\n    (p.branch_id IS NULL AND p.department_id IS NULL)\n    OR (p.department_id IS ",
        "NOT NULL AND a.scope_kind='department' AND a.scope_node_id=p.department_id)\n    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\n      a.scope_kind='holding'\n      OR ",
        "(a.scope_kind='branch' AND a.scope_node_id=p.branch_id)\n      OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND ",
        "n.company_id=a.company_id AND n.branch_id=p.branch_id))\n    ))\n  ) AND (\n    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')\n    OR ",
        "(p.audience_kind='participants' AND EXISTS(\n      SELECT 1 FROM social_post_participants sp WHERE sp.post_id=p.id AND sp.user_id=a.user_id))\n    OR (p.audience_kind='team' AND ",
        "EXISTS(\n      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id=mt.id\n      WHERE mt.id=p.audience_id AND mt.company_id=p.company_id\n      AND NOT ",
        "mt.organization_managed AND mm.user_id=a.user_id))\n    OR (p.audience_kind='project' AND EXISTS(\n      SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND ",
        "pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))))\n  ",
        ") \n  AND (p.purpose<>'handover' OR NOT EXISTS(\n    SELECT 1 FROM (SELECT \"post_id\",\"ordinal\",\"source_kind\",\"source_id\" FROM social_post_sources) hs WHERE hs.post_id=p.id AND (\n    ",
        "  (hs.source_kind='staff_task' AND NOT EXISTS(\n        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id\n          AND NOT EXISTS(SELECT 1 FROM ",
        "(SELECT \"post_id\",\"task_id\",\"source_version\",\"source_hash\",\"ai_draft_id\",\"created_by\",\"created_at\" FROM social_task_origins) ho WHERE ho.task_id=ht.id)\n          AND ",
        "(iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)\n    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)\n    OR EXISTS(SELECT 1 FROM staff_task_delegations ",
        "hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND ",
        "hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM ",
        "staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))\n    OR EXISTS(SELECT 1 FROM ",
        "staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)\n    OR ",
        "EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)\n    OR EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE ",
        "value=a.user_id)\n    OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=ht.id AND ",
        "ai.company_id=ht.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) ",
        "participant WHERE iam_same_person(participant.user_id,a.user_id,ai.company_id))))))\n      OR (hs.source_kind='staff_project' AND NOT EXISTS(SELECT 1 FROM staff_projects hp WHERE ",
        "hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM ",
        "staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))))\n    ))) AND NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ",
        "ps.source_kind='pms_record'\n    AND NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name ",
        "property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT ",
        "t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    ",
        "'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON ",
        "p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    ",
        "'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON ",
        "p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.id=ps.source_id\n      AND pr.company_id=p.company_id AND EXISTS(SELECT 1 FROM assignments pa WHERE ",
        "pa.user_id=a.user_id AND pa.company_id=pr.company_id\n    AND pa.id=a.id\n    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM ",
        "clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND ",
        "pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n    AND ",
        "(pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))\n    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND ",
        "pn.company_id=pr.company_id AND pn.status='active')\n    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND ",
        "pr.kind IN ('guest_account','transfer'))) AND (\n      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR ",
        "iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))\n      OR (pr.kind IN ('stay','reservation') AND ",
        "(iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))\n     ",
        " OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n      OR (pr.kind IN ",
        "('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND ",
        "pr.data->>'requestedBy'=pa.user_id)))\n      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR ",
        "(iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))\n      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') ",
        "OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))\n      OR (pr.kind='night' AND ",
        "(iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))\n    ))))))"
    );
pub const COLLABORATION_ATTACHMENT_SOCIAL_POST_VERSION_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND version=? AND state='published')";
pub const COLLABORATION_ATTACHMENT_SOCIAL_DRAFT_VERSION_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND company_id=? AND version=?)";
pub const COLLABORATION_ATTACHMENT_MESSAGING_ROOM_VERSION_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM messaging_rooms WHERE id=? AND company_id=? AND version=?)";
pub const COLLABORATION_SOCIAL_AGENT_FAILED_REPLY_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_agent_replies WHERE id=? AND state='failed')";
pub const COLLABORATION_SOCIAL_AGENT_CURRENT_LEASE_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_agent_replies WHERE id=? AND state='running' AND lease_token=? AND lease_until>?)";
pub const COLLABORATION_SOCIAL_TASK_AI_DRAFT_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_ai_drafts WHERE id=? AND actor_id=? AND post_id=? AND source_hash=? AND source_version=? AND state='ready' AND kind='task' AND expires_at>?)";
pub const COLLABORATION_SOCIAL_HOME_TEAM_AUDIENCE_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM messaging_teams t JOIN messaging_team_members m ON m.team_id=t.id WHERE t.id=? AND t.company_id=? AND NOT t.organization_managed AND m.user_id=?)";
pub const COLLABORATION_SOCIAL_HOME_DRAFT_VERSION_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND version=? AND published_post_id IS NULL)";
pub const COLLABORATION_SOCIAL_HOME_COMMENT_AUTHOR_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND author_id=? AND author_kind='person' AND state='published' AND version=?)";
pub const COLLABORATION_SOCIAL_HOME_COMMENT_REMOVAL_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_comments c WHERE c.id=? AND c.post_id=? AND c.state='published' AND c.version=? AND (c.author_id=? OR EXISTS(SELECT 1 FROM social_agent_replies r WHERE r.post_id=c.post_id AND r.actor_id=? AND ('reply-' || r.id)=c.id AND r.state='completed')))";
pub const COLLABORATION_SOCIAL_HOME_EDIT_UPLOAD_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND company_id=? AND edit_post_id=? AND edit_post_version=? AND edit_saved_version IS NULL AND cancelled_at IS NULL)";
pub const COLLABORATION_SOCIAL_HOME_COMMENT_UPLOAD_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND author_id=? AND comment_parent_post_id=? AND published_comment_id IS NULL AND cancelled_at IS NULL)";
pub const COLLABORATION_SOCIAL_HOME_PARENT_COMMENT_GUARD_CONDITION: &str =
    "EXISTS(SELECT 1 FROM social_comments WHERE id=? AND post_id=? AND state='published')";
pub const COLLABORATION_MESSAGING_ATTACHMENT_GUARD_16_CONDITION: &str = concat!(
        "EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,jsonb_build_object('room',to_jsonb(r)-ARRAY['version','last_seq'],'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ",
        "messaging_room_members m WHERE m.room_id=r.id),'team',(SELECT to_jsonb(t)-'version' FROM messaging_teams t WHERE t.id=r.team_id AND ",
        "t.company_id=r.company_id),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM ",
        "messaging_rooms r WHERE r.id=? AND r.company_id=?) message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND ",
        "r.company_id=message_file_source.company_id AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND ",
        "a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id ",
        "IS NULL AND ((r.kind IN ('direct','group') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind='channel' AND EXISTS(SELECT 1 FROM ",
        "messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) ",
        "OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status='active' AND ",
        "EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND ",
        "op.status='active' AND op.merged_into_id IS NULL\n    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL ",
        "OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND ",
        "other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR ",
        "other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1\n    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR (n.kind='department' AND ",
        "oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND ",
        "oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))) AND EXISTS(SELECT 1 ",
        "FROM company_feature_rollouts f WHERE f.company_id=message_file_source.company_id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ",
        "('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text ",
        "branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ",
        "g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ",
        "iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND ",
        "g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE ",
        "role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM ",
        "iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND ",
        "user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))"
    );
pub const COLLABORATION_MESSAGING_ATTACHMENT_GUARD_20_CONDITION: &str = concat!(
        "EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,jsonb_build_object('room',to_jsonb(r)-ARRAY['version','last_seq'],'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ",
        "messaging_room_members m WHERE m.room_id=r.id),'team',(SELECT to_jsonb(t)-'version' FROM messaging_teams t WHERE t.id=r.team_id AND ",
        "t.company_id=r.company_id),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM ",
        "messaging_rooms r WHERE r.id=? AND r.company_id=?) message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND ",
        "r.company_id=message_file_source.company_id AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND ",
        "a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id ",
        "IS NULL AND ((r.kind IN ('direct','group') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind='channel' AND EXISTS(SELECT 1 FROM ",
        "messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) ",
        "OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status='active' AND ",
        "EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND ",
        "op.status='active' AND op.merged_into_id IS NULL\n    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL ",
        "OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND ",
        "other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR ",
        "other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1\n    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR (n.kind='department' AND ",
        "oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND ",
        "oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))) AND EXISTS(SELECT 1 ",
        "FROM company_feature_rollouts f WHERE f.company_id=message_file_source.company_id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ",
        "('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text ",
        "branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ",
        "g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ",
        "iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND ",
        "g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE ",
        "role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM ",
        "iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND ",
        "user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT ",
        "\"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", ",
        "\"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ",
        "ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", ",
        "\"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", ",
        "\"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE ",
        "s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND ",
        "iam_same_person(p.user_id,?,s.company_id))))"
    );
pub const COLLABORATION_MESSAGING_ATTACHMENT_GUARD_22_CONDITION: &str = concat!(
        "EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,jsonb_build_object('room',to_jsonb(r)-ARRAY['version','last_seq'],'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ",
        "messaging_room_members m WHERE m.room_id=r.id),'team',(SELECT to_jsonb(t)-'version' FROM messaging_teams t WHERE t.id=r.team_id AND ",
        "t.company_id=r.company_id),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM ",
        "messaging_rooms r WHERE r.id=? AND r.company_id=?) message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND ",
        "r.company_id=message_file_source.company_id AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND ",
        "a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id ",
        "IS NULL AND ((r.kind IN ('direct','group') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind='channel' AND EXISTS(SELECT 1 FROM ",
        "messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) ",
        "OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status='active' AND ",
        "EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND ",
        "op.status='active' AND op.merged_into_id IS NULL\n    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL ",
        "OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND ",
        "other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR ",
        "other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1\n    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR (n.kind='department' AND ",
        "oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND ",
        "oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))) AND EXISTS(SELECT 1 ",
        "FROM company_feature_rollouts f WHERE f.company_id=message_file_source.company_id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ",
        "('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text ",
        "branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ",
        "g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ",
        "iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND ",
        "g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE ",
        "role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM ",
        "iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND ",
        "user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE ",
        "c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM ",
        "clock_timestamp())*1000)::bigint)))"
    );
pub const COLLABORATION_MESSAGING_ATTACHMENT_GUARD_26_CONDITION: &str = concat!(
        "EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,jsonb_build_object('room',to_jsonb(r)-ARRAY['version','last_seq'],'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ",
        "messaging_room_members m WHERE m.room_id=r.id),'team',(SELECT to_jsonb(t)-'version' FROM messaging_teams t WHERE t.id=r.team_id AND ",
        "t.company_id=r.company_id),'teamMembers',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members m WHERE m.team_id=r.team_id))::text witness FROM ",
        "messaging_rooms r WHERE r.id=? AND r.company_id=?) message_file_source WHERE witness=? AND EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=message_file_source.id AND ",
        "r.company_id=message_file_source.company_id AND EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=r.company_id AND a.user_id=? AND a.revoked_at IS NULL AND ",
        "a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ((r.organization_node_id ",
        "IS NULL AND ((r.kind IN ('direct','group') AND EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?)) OR (r.kind='channel' AND EXISTS(SELECT 1 FROM ",
        "messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=?) AND (NOT r.private OR EXISTS(SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=?))))) ",
        "OR (r.organization_node_id IS NOT NULL AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=r.organization_node_id AND n.company_id=r.company_id AND n.status='active' AND ",
        "EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id\n    WHERE op.company_id=n.company_id AND op.user_id=? AND ",
        "op.status='active' AND op.merged_into_id IS NULL\n    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL ",
        "OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))\n    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND ",
        "other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR ",
        "other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1\n    AND (n.kind='company' OR (n.kind='branch' AND oe.branch_id=n.id) OR (n.kind='department' AND ",
        "oe.department_id=n.id))\n    AND EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND ",
        "oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))))) AND EXISTS(SELECT 1 ",
        "FROM company_feature_rollouts f WHERE f.company_id=message_file_source.company_id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ",
        "('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text ",
        "branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ",
        "g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ",
        "iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND ",
        "g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE ",
        "role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM ",
        "iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND ",
        "user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE ",
        "c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM ",
        "clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s JOIN ",
        "(SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", ",
        "\"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT ",
        "\"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", ",
        "\"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND ",
        "e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM ",
        "clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))))"
    );
pub const CRM_GUARD_ATTACHMENT_ACCOUNT_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM crm_accounts account
    WHERE account.id=? AND account.company_id=? AND account.version=? AND (?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?))))"#;
pub const CRM_GUARD_ATTACHMENT_OPPORTUNITY_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id
      WHERE o.id=? AND l.company_id=? AND o.version=? AND l.owner_id=?
        AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?)
        AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=l.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))))"#;
pub const CRM_GUARD_ATTACHMENT_FILE_AUTHORITY_CONDITION: &str = r#"(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_file_scope.department_id)) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_file_scope)"#;
pub const CRM_GUARD_ATTACHMENT_FILE_ACCOUNT_SOURCE_CONDITION: &str = r#"(SELECT jsonb_build_object('account',to_jsonb(account)-'version'-'updated_at','native',native.witness)::text
 FROM crm_accounts account JOIN (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) native ON native.id=account.id AND native.company_id=account.company_id
 WHERE account.id=? AND account.company_id=? AND (?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?))))::jsonb=?::jsonb"#;
pub const CRM_GUARD_ATTACHMENT_FILE_OPPORTUNITY_SOURCE_CONDITION: &str = r#"(SELECT jsonb_build_object('opportunity',to_jsonb(opportunity)-'version'-'updated_at','lead',to_jsonb(lead)-'version'-'updated_at','native',native.witness)::text
 FROM crm_opportunities opportunity JOIN crm_leads lead ON lead.id=opportunity.lead_id JOIN (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id
 JOIN crm_opportunities opportunity ON opportunity.lead_id=lead.id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=opportunity.customer_id AND customer.company_id=lead.company_id AND customer.kind='customer' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) quote ON quote.id=opportunity.quote_id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.party_id=customer.id AND quote.currency=opportunity.currency AND quote.kind='quote'
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branch_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind='sales' AND sale.source_id=quote.id
 LEFT JOIN (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_id=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) native ON native.id=lead.id AND native.company_id=lead.company_id
 WHERE opportunity.id=? AND lead.company_id=? AND (?::text IS NULL OR lead.branch_id=?) AND (?::text IS NULL OR lead.department_id=?))::jsonb=?::jsonb"#;
pub const CRM_GUARD_IAM_CURRENT_AUTHORITY_CONDITION: &str = r#"
 NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text AND company_id=?::text AND user_id=?::text)
 AND (?::integer IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE id=?::text AND version=?::bigint))
 AND iam_assignment_active(?::text,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND NOT EXISTS(SELECT 1 FROM iam_members m LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id WHERE m.company_id=?::text AND m.user_id=?::text AND (m.status!='active' OR (?::integer IS NOT NULL AND m.version!=?::bigint) OR (m.login_policy='directory' AND (i.enabled IS DISTINCT FROM true OR c.status IS DISTINCT FROM 'active' OR i.observed_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint-300000))))
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text),0)=?::bigint)
 AND EXISTS(SELECT 1 FROM iam_roles WHERE id=?::text AND company_id IN ('*',?::text) AND status='active' AND (?::integer IS NULL OR published_revision=?::bigint))
"#;
pub const CRM_GUARD_HR_APPOINTMENT_CONDITION: &str = r#" EXISTS(
      SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL
      JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'
      WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
      AND iam_same_person(p.user_id,?,s.company_id))"#;
pub const LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM learning_courses WHERE id=? AND company_id=? AND version=?)"#;
pub const LEARNING_GUARD_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM learning_assignments WHERE id=? AND company_id=? AND version=?)"#;
pub const LEARNING_GUARD_ATTACHMENT_PURCHASE_COURSE_SOURCE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT c.*,NULL::text branch_id,NULL::text department_id,(to_jsonb(c)-'version'-'updated_at')::text image FROM learning_courses c WHERE c.id=? AND c.company_id=?) learning_file_source WHERE image=? AND TRUE AND iam_role_allows(?,?,'learning.documents.manage'))"#;
pub const LEARNING_GUARD_ATTACHMENT_PURCHASE_ASSIGNMENT_SOURCE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT a.*,jsonb_build_object('assignment',to_jsonb(a)-'version'-'updated_at','course',to_jsonb(c)-'version'-'updated_at')::text image
 FROM learning_assignments a JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id WHERE a.id=? AND a.company_id=?) learning_file_source WHERE image=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND (iam_role_allows(?,?,'learning.documents.manage') OR (iam_same_person(learning_file_source.learner_id,?,learning_file_source.company_id) AND learning_file_source.status IN ('in_progress','completed'))))"#;
pub const ECOMMERCE_GUARD_LISTING_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)"#;
pub const ECOMMERCE_GUARD_FILE_AUTHORITY_CONDITION: &str = r#"(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=ecommerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=ecommerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=ecommerce_file_scope.department_id)) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_scope)"#;
pub const ECOMMERCE_GUARD_FILE_REVIEW_CONDITION: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=ecommerce_file_review.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=ecommerce_file_review.branch_id OR g.scope_kind='department' AND g.scope_node_id=ecommerce_file_review.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=ecommerce_file_review.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=ecommerce_file_review.branch_id OR g.scope_kind='department' AND g.scope_node_id=ecommerce_file_review.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review)"#;
pub const ECOMMERCE_GUARD_FILE_MODULE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '["ecommerce"]'::jsonb)) AND (SELECT FALSE FROM (SELECT ?::text company_id) ecommerce_file_release)"#;
pub const ECOMMERCE_LISTING_WITNESS_GUARD_CONDITION: &str = r#"(SELECT jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?)::jsonb=?::jsonb"#;
pub const QUALITY_RD_ATTACH_SPEC_CAS_CONDITION: &str = r#"EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=? AND version=?)"#;
pub const QUALITY_RD_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,NULL::text branch_id,NULL::text department_id,'advanced' kind,(to_jsonb(s)-'version'-'updated_at')::text image FROM inventory_quality_specs s WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.release')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)))"#;
pub const QUALITY_RD_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
 FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id
 JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>'service'
 JOIN commerce_fulfillments f ON f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind='purchase'
 WHERE a.quality_hold_id IS NOT NULL AND a.disposition='quarantine' UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text||'-'||allocation.lot_ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id
 JOIN inventory_fulfillment_lot_allocations original ON original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.inspect')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)))"#;
pub const QUALITY_RD_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
 FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id
 JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>'service'
 JOIN commerce_fulfillments f ON f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind='purchase'
 WHERE a.quality_hold_id IS NOT NULL AND a.disposition='quarantine' UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text||'-'||allocation.lot_ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id
 JOIN inventory_fulfillment_lot_allocations original ON original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.release')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)))"#;
pub const QUALITY_RD_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
 FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id
 JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>'service'
 JOIN commerce_fulfillments f ON f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind='purchase'
 WHERE a.quality_hold_id IS NOT NULL AND a.disposition='quarantine' UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text||'-'||allocation.lot_ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id
 JOIN inventory_fulfillment_lot_allocations original ON original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.hold')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)))"#;
pub const PLATFORM_PL_GUARD_ATTACHMENT_OWNER_VERSION_CONDITION: &str = "EXISTS(SELECT 1 FROM company_release_acceptances WHERE id=? AND company_id=? AND version=?)";
pub const PLATFORM_PL_GUARD_RELEASE_VERSION_CONDITION: &str = "EXISTS(SELECT 1 FROM company_release_acceptances WHERE company_id=? AND id=? AND version=? AND revoked_at IS NULL)";
pub const PLATFORM_PL_GUARD_RELEASE_LATEST_CONDITION: &str = "EXISTS(SELECT 1 FROM company_release_acceptances WHERE company_id=? AND id=? AND id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=? AND latest.scope_version=? ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1))";
pub const PLATFORM_PL_GUARD_RELEASE_CONFIGURATION_CONDITION: &str = "EXISTS(SELECT 1 FROM company_release_revisions WHERE company_id=? AND revision=?)";
pub const PLATFORM_PL_GUARD_LEGAL_RELEASE_CONFIGURATION_CONDITION: &str = "EXISTS(SELECT 1 FROM company_legal_release_revisions WHERE company_id=? AND revision=?)";
pub const PLATFORM_PL_GUARD_RELEASE_SETUP_CONDITION: &str = "EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"status\",\"version\" FROM company_business_acceptance) company_business_acceptance WHERE company_id=? AND status='accepted' AND version=?)";
pub const PLATFORM_PL_GUARD_RELEASE_ESTABLISHMENT_CONDITION: &str = "(SELECT count(*) FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE company_id=? AND kind='branch' AND status='active')=1";
pub const PLATFORM_PL_GUARD_RELEASE_CURRENCY_CONDITION: &str = "(SELECT NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"currency\" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"name\",\"country_code\",\"currency\",\"frequency\",\"timezone\",\"calendar_json\",\"status\",\"created_by\",\"created_at\",\"updated_at\",\"overtime_multiplier_bps\",\"proration_method\",\"schedule_enabled\",\"pay_delay_days\",\"schedule_anchor_date\",\"schedule_version\" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))\n    FROM (SELECT ?::text AS id) scope_company)";
pub const PLATFORM_PL_GUARD_PMS_FEATURE_RELEASE_CONDITION: &str = "EXISTS(SELECT 1 FROM company_release_acceptances r JOIN company_release_revisions c ON c.company_id=r.company_id\n          WHERE r.id=? AND r.company_id=? AND r.version=? AND r.revoked_at IS NULL AND r.configuration_revision=c.revision\n          AND r.scope_version=? AND r.software_version=?)";
pub const PLATFORM_PL_GUARD_PMS_LEGAL_FEATURE_RELEASE_CONDITION: &str = "EXISTS(SELECT 1 FROM company_release_acceptances r JOIN company_legal_release_revisions c ON c.company_id=r.company_id\n          WHERE r.id=? AND r.company_id=? AND r.version=? AND r.revoked_at IS NULL AND r.configuration_revision=c.revision\n          AND r.scope_version=? AND r.software_version=?)";
pub const PLATFORM_RELEASE_INDEPENDENT_CONDITION: &str = "NOT iam_same_person(?,?,?)";
pub const PLATFORM_PMS_FEATURE_REVIEWERS_CONDITION: &str = "EXISTS(SELECT 1 FROM company_release_acceptances release\n    JOIN company_release_revisions revision ON revision.company_id=release.company_id\n    JOIN (SELECT \"company_id\",\"status\",\"version\" FROM company_business_acceptance) setup ON setup.company_id=release.company_id\n    WHERE release.company_id=? AND release.revoked_at IS NULL\n    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version=?\n    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version\n    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)\n    AND (SELECT count(*) FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"currency\" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"name\",\"country_code\",\"currency\",\"frequency\",\"timezone\",\"calendar_json\",\"status\",\"created_by\",\"created_at\",\"updated_at\",\"overtime_multiplier_bps\",\"proration_method\",\"schedule_enabled\",\"pay_delay_days\",\"schedule_anchor_date\",\"schedule_version\" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))\n    FROM (SELECT release.company_id::text AS id) scope_company)\n    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(\n      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) reviewer ON reviewer.id=gate.assignment_id\n      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id\n      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id\n      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'\n      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)\n      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))))";
pub const PLATFORM_PMS_FEATURE_REVIEWERS_UNBUILT_CONDITION: &str = "FALSE";
pub const PLATFORM_PMS_LEGAL_FEATURE_REVIEWERS_CONDITION: &str = "EXISTS(SELECT 1 FROM company_release_acceptances release\n    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id\n    JOIN (SELECT \"company_id\",\"status\",\"version\" FROM company_business_acceptance) setup ON setup.company_id=release.company_id\n    WHERE release.company_id=? AND release.revoked_at IS NULL\n    AND release.scope_version='legal-th-operations-v1' AND release.software_version=?\n    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version\n    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)\n    \n    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(\n      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) reviewer ON reviewer.id=gate.assignment_id\n      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id\n      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id\n      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'\n      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)\n      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))))";
pub const PLATFORM_PMS_LEGAL_FEATURE_REVIEWERS_UNBUILT_CONDITION: &str = "FALSE";
pub const IDENTITY_WORKFLOW_ASSIGNMENT_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?::text) OR (scope_kind='department' AND scope_node_id=?::text)) AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint))";
pub const IDENTITY_STAFF_COMPANY_AUTHORITY_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND iam_role_allows(role,company_id,?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)";
pub const IDENTITY_STAFF_PERSON_ASSIGNMENT_GUARD_CONDITION: &str = r#"(SELECT COUNT(*) FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
    WHERE iam_same_person(p.user_id,?,p.company_id) AND p.company_id=? AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active'
    AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1
    AND EXISTS(SELECT 1 FROM assignments WHERE iam_same_person(user_id,?,company_id) AND company_id=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)"#;
pub const IDENTITY_STAFF_TASK_CONFIGURE_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"branch_id\", \"department_id\", \"title\", \"description\", \"creator_user_id\", \"assignee_user_id\", \"due_at\", \"project_id\", \"completion_note\", \"start_approvers_json\", \"completion_approvers_json\", \"state\", \"blocked_reason\", \"revision\", \"version\", \"template_id\", \"template_version\", \"schedule_id\", \"occurrence_at\", \"created_at\", \"updated_at\" FROM staff_tasks) t LEFT JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id WHERE t.id=? AND t.company_id=? AND (iam_same_person(t.creator_user_id,?,t.company_id) OR iam_same_person(p.owner_user_id,?,t.company_id)))";
pub const IDENTITY_COLLABORATION_HOME_PERSON_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (CASE WHEN ?::text IS NOT NULL THEN a.scope_kind='department' AND a.scope_node_id=? WHEN ?::text IS NOT NULL THEN a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=?)) ELSE TRUE END))";
pub const IDENTITY_PAYROLL_MAPPING_REVIEW_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"pay_group_id\", \"chart_id\", \"accounts_json\", \"status\", \"version\", \"created_by\", \"approved_by\", \"created_at\", \"updated_at\" FROM hr_payroll_account_mappings) hr_payroll_account_mappings WHERE id=? AND company_id=? AND status='draft' AND version=? AND NOT iam_same_person(created_by,?,company_id))";
pub const IDENTITY_PAYROLL_RUN_REVIEW_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"pay_group_id\", \"country_pack_id\", \"period_start\", \"period_end\", \"pay_date\", \"currency\", \"mode\", \"status\", \"revision\", \"totals_json\", \"input_digest\", \"error_message\", \"version\", \"created_by\", \"approved_by\", \"posted_by\", \"created_at\", \"updated_at\", \"scope_engagement_id\", \"submitted_by\", \"submitted_digest\", \"submitted_at\", \"adjustment_of_run_id\" FROM hr_payroll_runs) hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status='in_review' AND submitted_by IS NOT NULL AND NOT iam_same_person(submitted_by,?,company_id) AND submitted_digest=input_digest AND input_digest IS NOT NULL)";
pub const IDENTITY_PAYROLL_BATCH_REVIEW_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"source_type\", \"source_id\", \"currency\", \"status\", \"format_code\", \"file_key\", \"file_checksum\", \"total_minor\", \"version\", \"created_by\", \"approved_by\", \"exported_at\", \"created_at\", \"updated_at\", \"bank_account_id\", \"retry_requested_by\" FROM hr_payment_batches) hr_payment_batches WHERE id=? AND company_id=? AND version=? AND status='draft' AND NOT iam_same_person(COALESCE(retry_requested_by,created_by),?,company_id))";
pub const PROJECTS_GUARD_MEMBER_SCOPE_CONDITION: &str = "EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=? AND p.company_id=? AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)))";
pub const ORGANIZATION_ACCEPTANCE_SUBMIT_VERSION_CHECK_CONDITION: &str = "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status IN ('draft','rejected','revoked'))";
pub const ORGANIZATION_ACCEPTANCE_REVIEW_VERSION_CHECK_CONDITION: &str = "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status='submitted')";
pub const ORGANIZATION_ACCEPTANCE_REVOKE_VERSION_CHECK_CONDITION: &str = "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=? AND version=? AND status='accepted')";
pub const ORGANIZATION_ATTACHMENT_HOLDING_BRAND_GUARD_CONDITION: &str = "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND kind='company' AND status='active')";
pub const ORGANIZATION_ATTACHMENT_BRANCH_BRAND_GUARD_CONDITION: &str = "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active')";
pub const ORGANIZATION_ATTACHMENT_COMPANY_STOREFRONT_BRAND_GUARD_CONDITION: &str = "?=1 AND EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND id=? AND kind='company' AND status='active')";
pub const ORGANIZATION_ATTACHMENT_NODE_VERSION_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND hierarchy_revision=?)";
pub const ORGANIZATION_ATTACHMENT_CHANGE_VERSION_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=?)";
pub const ORGANIZATION_DEPT_AUTH_GUARD_OWNER_POWER_CONDITION: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE id=? AND user_id=? AND company_id=? AND role='holding_owner' AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))";
pub const ORGANIZATION_DEPT_AUTH_GUARD_APPOINTMENT_VERSION_CONDITION: &str = "(?=0 AND NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=?)) OR EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind=? AND scope_id=? AND version=?)";
pub const ORGANIZATION_DEPT_AUTH_GUARD_FLOW_VERSION_CONDITION: &str = "(SELECT COALESCE(MAX(version),0) FROM department_flow_versions WHERE company_id=? AND department_id=?)=?";
pub const ORGANIZATION_ORG_GUARD_APPOINTED_HR_SEAT_CONDITION: &str = "EXISTS(SELECT 1 FROM authority_seats seat JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) person ON person.id=seat.person_id AND person.company_id=seat.company_id WHERE seat.company_id=? AND seat.kind='hr' AND seat.scope_id=seat.company_id AND seat.person_id=? AND iam_same_person(person.user_id,?,person.company_id) AND person.status='active' AND seat.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const ORGANIZATION_ORG_GUARD_APPOINTED_POLICY_PERSON_CONDITION: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.id=? AND p.company_id=? AND iam_same_person(p.user_id,?,p.company_id) AND p.status='active' AND e.status='active' AND (?::text IS NULL OR e.position_id=?))";
pub const ORGANIZATION_ORG_GUARD_APPOINTED_POLICY_AUTHORITY_CONDITION: &str = "EXISTS(SELECT 1 FROM authority_seats s JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=s.company_id AND s.person_id=? AND iam_same_person(p.user_id,?,p.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const ORGANIZATION_ORG_GUARD_CHANGE_VERSION_SUBMITTED_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state='submitted')";
pub const ORGANIZATION_ORG_GUARD_INDEPENDENT_REVIEW_CONDITION: &str = "NOT iam_same_person(?,?,?)";
pub const ORGANIZATION_ORG_GUARD_NODE_VERSION_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND hierarchy_revision=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?)";
pub const ORGANIZATION_ORG_GUARD_BRANCH_ACTIVE_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active')";
pub const ORGANIZATION_PLANNING_RESOURCE_BRANCH_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind IN ('branch','headquarters') AND status='active')";
pub const ORGANIZATION_ORG_GUARD_NODE_NO_CHILDREN_CONDITION: &str = "NOT EXISTS(SELECT 1 FROM organization_nodes WHERE company_id=? AND parent_id=? AND status<>'archived')";
pub const ORGANIZATION_ORG_GUARD_NODE_SLUG_AVAILABLE_CONDITION: &str = "NOT EXISTS(SELECT 1 FROM organization_nodes destination JOIN organization_nodes source ON source.id=? AND source.company_id=destination.company_id WHERE destination.company_id=? AND destination.parent_id=? AND destination.slug=source.slug)";
pub const ORGANIZATION_ORG_GUARD_RELOCATION_HEAD_CONDITION: &str = "EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=? AND version=? AND position_id IS NOT DISTINCT FROM ? AND person_id IS NOT DISTINCT FROM ? AND effective_at IS NOT DISTINCT FROM ?)";
pub const ORGANIZATION_ORG_GUARD_RELOCATION_HEAD_ABSENT_CONDITION: &str = "NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=? AND kind='head' AND scope_id=?)";
pub const ORGANIZATION_ORG_GUARD_RELOCATION_LEGACY_HEAD_CONDITION: &str = "EXISTS(SELECT 1 FROM department_heads WHERE company_id=? AND department_id=? AND version=? AND person_id=?)";
pub const ORGANIZATION_ORG_GUARD_RELOCATION_LEGACY_HEAD_ABSENT_CONDITION: &str = "NOT EXISTS(SELECT 1 FROM department_heads WHERE company_id=? AND department_id=?)";
pub const ORGANIZATION_ORG_GUARD_RELOCATION_FLOW_CONDITION: &str = "(SELECT id FROM department_flow_versions WHERE company_id=? AND department_id=? ORDER BY version DESC LIMIT 1)=? AND EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND department_id=? AND version=? AND steps_json=?::jsonb)";
pub const ORGANIZATION_ORG_GUARD_RELOCATION_FLOW_ABSENT_CONDITION: &str = "NOT EXISTS(SELECT 1 FROM department_flow_versions WHERE company_id=? AND department_id=?)";
pub const ORGANIZATION_ORG_GUARD_CHANGE_VERSION_EDITABLE_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND state IN ('draft','rejected'))";
pub const ORGANIZATION_ORG_GUARD_CONVERSATION_ROLLOUT_OPEN_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (TRUE AND TRUE))";
pub const ORGANIZATION_ORG_GUARD_CONVERSATION_ROLLOUT_PROD_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes worker_company WHERE worker_company.id=? AND (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=worker_company.id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND FALSE))";
pub const ORGANIZATION_ORG_GUARD_NODE_ACTIVE_SCOPE_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind=? AND status='active')";
pub const ORGANIZATION_ORG_GUARD_ORGANIZATION_GRAPH_CONDITION: &str = r#"((SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=?),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=?),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=?),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=?),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=?)
)::text snapshot)::jsonb = ?::jsonb)"#;
pub const ORGANIZATION_PEOPLE_DIRECTORY_GUARD_DEPARTMENT_CONDITION: &str = "?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND kind='department' AND status='active')";
pub const ORGANIZATION_PEOPLE_HIRE_PLACEMENT_GUARD_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND status='active') AND (?::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND branch_id=? AND status='active'))";
pub const ORGANIZATION_SPENDING_TEMPLATE_GUARD_CONDITION: &str = "COALESCE((SELECT version FROM spending_approval_templates WHERE company_id=?),1)=?";
pub const ORGANIZATION_STAFF_SETTINGS_GUARD_LEVEL_VERSION_CONDITION: &str = "EXISTS(SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND version=?)";
pub const ORGANIZATION_STAFF_SETTINGS_GUARD_LEVEL_ACTIVE_CONDITION: &str = "EXISTS(SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND active=1)";
pub const ORGANIZATION_STAFF_SETTINGS_GUARD_DEPARTMENT_CONDITION: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='department' AND status='active')";
pub const ORGANIZATION_STAFF_SETTINGS_GUARD_HEAD_VERSION_CONDITION: &str = "(?=0 AND NOT EXISTS(SELECT 1 FROM department_heads WHERE department_id=?)) OR EXISTS(SELECT 1 FROM department_heads WHERE department_id=? AND version=?)";
pub const PLANNING_ACTIVE_RESOURCE_VERSION_CONDITION: &str = "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND status='active' AND version=? AND (?::text IS NULL OR branch_id=?))";
pub const PLANNING_CALENDAR_VERSION_CONDITION: &str = "COALESCE((SELECT version FROM production_resource_calendar WHERE resource_id=? AND work_date=?),0)=?";
pub const PLANNING_RELEASED_CAPACITY_CONDITION: &str = "COALESCE((SELECT sum(minutes) FROM planning_resource_allocations WHERE resource_id=? AND work_date=? AND released_at IS NULL),0)<=?";
pub const AGENT_AG_GUARD_PRIVATE_SESSION_CONDITION: &str = "EXISTS(SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status='active' AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const COMMERCE_RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_CONDITION: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_FILE_SCOPE_INVENTORY_PREPARE_PURCHASE_CONDITION: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.purchase')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_FILE_SCOPE_PURCHASE_CONDITION: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.purchase')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_FILE_SCOPE_SALES_CONDITION: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=commerce_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=commerce_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=commerce_file_scope.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) commerce_file_scope)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_ORDER_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=?)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_PRODUCT_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND version=?)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND kind='purchase')"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_RETURN_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND version=?)"#;
pub const COMMERCE_RD_GUARD_FULFILLMENT_ORDER_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=? AND f.version=?)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_SOURCE_FULFILLMENT_CONDITION: &str = r#"(SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_fulfillments commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_SOURCE_ORDER_CONDITION: &str = r#"(SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_orders commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)"#;
pub const COMMERCE_RD_GUARD_ATTACHMENT_SOURCE_RETURN_CONDITION: &str = r#"(SELECT to_jsonb(commerce_file_target)-'version'-'updated_at' FROM commerce_returns commerce_file_target WHERE commerce_file_target.id=?)=?::jsonb AND EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?::text AND department_id IS NOT DISTINCT FROM ?::text)"#;
pub const COMMERCE_RD_TRANSIT_ACTIVE_LOCATION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status='active')"#;
pub const COMMERCE_RD_TRANSIT_PRODUCT_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND version=?)"#;
pub const INVENTORY_RD_TRANSIT_VERSION_GUARD_CONDITION: &str = r#"EXISTS(SELECT 1 FROM inventory_transit WHERE id=? AND company_id=? AND version=? AND status=?)"#;
pub const INVENTORY_RD_TRANSIT_APPROVED_SOURCE_GUARD_CONDITION: &str = r#"EXISTS(SELECT 1 FROM inventory_transfers WHERE id=? AND company_id=? AND status='posted' AND delivery_mode='transit' AND approved_by=?)"#;
pub const INVENTORY_RD_TRANSIT_MOVEMENT_DATE_GUARD_CONDITION: &str = r#"NOT EXISTS(SELECT 1 FROM inventory_ledger WHERE warehouse_id=? AND product_id=? AND movement_date>?)"#;
pub const INVENTORY_RD_TRANSIT_DISPATCH_LOT_GUARD_CONDITION: &str = r#"EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=? AND quantity_milli>=?)"#;
pub const INVENTORY_RD_TRANSIT_TARGET_LOT_VERSION_GUARD_CONDITION: &str = r#"EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=? AND version=?)"#;
pub const INVENTORY_RD_TRANSIT_TARGET_LOT_ABSENT_GUARD_CONDITION: &str =
    r#"NOT EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?)"#;
pub const INVENTORY_RD_TRANSIT_PENDING_LOSS_GUARD_CONDITION: &str =
    r#"NOT EXISTS(SELECT 1 FROM inventory_transit_events WHERE proposal_id=?)"#;
pub const COMMERCE_RD_GUARD_FULFILLMENT_INVOICE_ABSENT_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_fulfillments WHERE id=? AND version=? AND invoice_id IS NULL)"#;
pub const COMMERCE_RD_GUARD_INVOICE_GOODS_CARRYING_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_fulfillments f
      JOIN commerce_fulfillment_lines l ON l.fulfillment_id=f.id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=f.journal_id
      WHERE f.id=? AND f.invoice_id=? AND f.version=? AND j.id=? AND j.version=? AND j.status='posted'
      AND l.id=? AND l.quantity_milli=? AND l.value_minor=? AND l.subtotal_minor=? AND l.tax_minor=?
      AND l.stock_currency IS NOT DISTINCT FROM ?::text)"#;
pub const COMMERCE_RD_GUARD_MFG_FUNCTIONAL_CURRENCY_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_settings s JOIN finance_charts c ON c.id=s.chart_id WHERE s.company_id=? AND s.chart_id=? AND c.base_currency='THB' AND s.inventory_account_id=?)"#;
pub const COMMERCE_RD_GUARD_MFG_INVENTORY_MAPPING_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=? AND chart_id=? AND inventory_account_id=?)"#;
pub const COMMERCE_RD_GUARD_ORDER_CONFIRMED_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND state IN ('confirmed','partially_fulfilled'))"#;
pub const COMMERCE_RD_GUARD_ORDER_LINE_FULFILLABLE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_order_lines WHERE id=? AND fulfilled_milli=? AND quantity_milli-fulfilled_milli>=?)"#;
pub const COMMERCE_RD_GUARD_ORDER_STATE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND version=? AND state IN (?))"#;
pub const COMMERCE_RD_GUARD_ORDER_STATES_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND version=? AND state IN (?,?))"#;
pub const COMMERCE_RD_GUARD_POSTING_ABSENT_CONDITION: &str = r#"NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?)"#;
pub const COMMERCE_RD_GUARD_PRODUCT_ACTIVE_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND version=? AND status='active')"#;
pub const COMMERCE_RD_GUARD_PRODUCT_COMPANY_ACTIVE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status='active')"#;
pub const COMMERCE_RD_GUARD_PRODUCT_COMPANY_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND version=?)"#;
pub const COMMERCE_RD_GUARD_RECORD_SOURCE_ORDER_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_orders s WHERE s.id=? AND s.company_id=? AND s.version=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)))"#;
pub const COMMERCE_RD_GUARD_REFUND_CASH_ACCOUNT_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND category='asset' AND status='active' AND id<>? AND (id=(SELECT cash_account_id FROM commerce_settings WHERE company_id=finance_accounts.company_id) OR (?::text IS NOT NULL AND control_kind='bank')))"#;
pub const COMMERCE_RD_GUARD_REFUND_FOREIGN_CREDIT_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","return_id","invoice_id","party_id","direction","currency","chart_id","balance_account_id","amount_minor","outstanding_minor","status","beneficiary_name","beneficiary_account","approval_reason","created_by","approved_by","approved_at","version","created_at","updated_at","base_amount_minor","base_outstanding_minor","source_credit_journal_id","billing_correction_id" FROM finance_refund_obligations) o JOIN commerce_returns r ON r.id=o.return_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=o.source_credit_journal_id AND j.id=r.credit_journal_id AND j.company_id=o.company_id AND j.chart_id=o.chart_id WHERE o.id=? AND o.base_outstanding_minor=? AND j.status IN ('posted','reversed'))"#;
pub const COMMERCE_RD_GUARD_RETURN_CREDIT_CAPACITY_CONDITION: &str = r#"COALESCE((SELECT SUM(r.total_minor) FROM commerce_returns r WHERE r.invoice_id=? AND r.id<>? AND r.status IN ('approved','posted')),0)=?"#;
pub const COMMERCE_RD_GUARD_RETURN_INVOICE_UNREJECTED_CONDITION: &str = r#"NOT EXISTS(SELECT 1 FROM commerce_returns WHERE invoice_id=? AND status!='rejected')"#;
pub const COMMERCE_RD_GUARD_RETURN_LINE_REMAINING_CONDITION: &str = r#"(SELECT quantity_milli-COALESCE((SELECT SUM(rl.quantity_milli) FROM commerce_return_lines rl JOIN commerce_returns r ON r.id=rl.return_id WHERE rl.fulfillment_line_id=? AND r.status!='rejected'),0)>=? FROM commerce_fulfillment_lines WHERE id=? AND fulfillment_id=?)"#;
pub const COMMERCE_RD_GUARD_RETURN_PENDING_APPROVED_CONDITION: &str = r#"NOT EXISTS(SELECT 1 FROM commerce_returns WHERE company_id=? AND status='approved' AND return_date<=?)"#;
pub const COMMERCE_RD_GUARD_RETURN_REQUESTED_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND status='requested' AND version=?)"#;
pub const COMMERCE_RD_GUARD_RETURN_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND version=?)"#;
pub const COMMERCE_RD_GUARD_SALES_SOURCE_ORDER_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND source_id=? AND kind='sales')"#;
pub const COMMERCE_RD_GUARD_SERVICE_REFUND_CASH_SOURCE_CONDITION: &str = r#"(SELECT image FROM (SELECT refund.id obligation_id,refund.company_id,account.id account_id,account.code,account.name,
 jsonb_agg(jsonb_build_array(receipt.image,to_jsonb(account),to_jsonb(chart),to_jsonb(returned),to_jsonb(sale),to_jsonb(fulfilled),to_jsonb(primary_completion),to_jsonb(invoiced),
 jsonb_build_array(refund.id,refund.company_id,refund.return_id,refund.invoice_id,refund.party_id,refund.direction,refund.currency,refund.chart_id,refund.balance_account_id,refund.amount_minor,refund.base_amount_minor,refund.source_credit_journal_id),
 (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) line WHERE line.journal_id=receipt.journal_id)) ORDER BY receipt.id)::text image
 FROM (SELECT "id","company_id","branch_id","department_id","return_id","invoice_id","party_id","direction","currency","chart_id","balance_account_id","amount_minor","outstanding_minor","status","beneficiary_name","beneficiary_account","approval_reason","created_by","approved_by","approved_at","version","created_at","updated_at","base_amount_minor","base_outstanding_minor","source_credit_journal_id","billing_correction_id" FROM finance_refund_obligations) refund
 JOIN commerce_returns returned ON returned.id=refund.return_id AND returned.company_id=refund.company_id AND returned.invoice_id=refund.invoice_id AND returned.credit_journal_id=refund.source_credit_journal_id
 JOIN commerce_orders sale ON sale.id=returned.order_id AND sale.company_id=refund.company_id AND sale.kind='sales' AND sale.party_id=refund.party_id AND sale.currency=refund.currency
 JOIN commerce_fulfillments fulfilled ON fulfilled.id=returned.fulfillment_id AND fulfilled.order_id=sale.id AND fulfilled.invoice_id=refund.invoice_id
 JOIN (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) invoice ON invoice.id=refund.invoice_id AND invoice.company_id=refund.company_id AND invoice.party_id=refund.party_id AND invoice.kind='receivable' AND invoice.currency=refund.currency AND invoice.debit_account_id=refund.balance_account_id AND invoice.source_type='commerce_fulfillment'
 JOIN commerce_fulfillments primary_completion ON primary_completion.id=invoice.source_id AND primary_completion.order_id=sale.id AND primary_completion.invoice_id=invoice.id AND primary_completion.completion_kind='service' AND primary_completion.journal_id IS NULL
 JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) invoiced ON invoiced.id=invoice.journal_id AND invoiced.company_id=refund.company_id AND invoiced.chart_id=refund.chart_id AND invoiced.currency=refund.currency AND invoiced.status='posted' AND invoiced.source_type='invoice' AND invoiced.source_id=invoice.id
 JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) customer ON customer.id=refund.party_id AND customer.company_id=refund.company_id AND customer.kind='customer' AND customer.person_id IS NULL
 JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) credit ON credit.id=refund.source_credit_journal_id AND credit.company_id=refund.company_id AND credit.chart_id=refund.chart_id AND credit.currency=refund.currency AND credit.status='posted' AND credit.source_type='credit_note' AND credit.source_id=returned.id
 JOIN (SELECT p.id,p.company_id,p.party_id,p.currency,p.amount_minor,p.bank_account,p.journal_id,p.created_by,p.status,invoice.id invoice_id,
 jsonb_build_array(to_jsonb(receipt),to_jsonb(created),to_jsonb(allocation),
 jsonb_build_array(p.id,p.company_id,p.party_id,p.kind,p.currency,p.amount_minor,p.bank_account,p.journal_id,p.created_by,p.created_at),
 jsonb_build_array(invoice.id,invoice.company_id,invoice.party_id,invoice.kind,invoice.currency,invoice.total_minor,invoice.source_type,invoice.source_id))::text image
 FROM finance_payments p JOIN finance_customer_receipts receipt ON receipt.payment_id=p.id AND receipt.company_id=p.company_id AND receipt.currency=p.currency AND receipt.amount_minor=p.amount_minor AND receipt.issued_by=p.created_by
 JOIN finance_allocations allocation ON allocation.payment_id=p.id AND allocation.company_id=p.company_id AND allocation.amount_minor=p.amount_minor
 JOIN finance_invoices invoice ON invoice.id=allocation.invoice_id AND invoice.company_id=p.company_id AND invoice.party_id=p.party_id AND invoice.currency=p.currency AND invoice.kind='receivable'
 JOIN command_receipts created ON created.record_id=invoice.id AND created.operation='commerce.invoice.settle' AND created.actor_id=p.created_by AND created.authority_json::jsonb->>'companyId'=p.company_id AND created.result_json::jsonb->>'paymentId'=p.id
 JOIN finance_journals journal ON journal.id=p.journal_id AND journal.company_id=p.company_id AND journal.source_type='commerce_payment' AND journal.source_id=p.id AND journal.currency=p.currency AND journal.status IN ('posted','reversed')
 JOIN finance_financial_events captured ON captured.journal_id=journal.id AND captured.company_id=p.company_id AND captured.source_type='commerce_payment' AND captured.source_id=p.id AND captured.legacy_snapshot=0
 JOIN money_transaction_snapshots money ON money.company_id=p.company_id AND money.source_type='finance_payment' AND money.source_id=p.id AND money.amount_kind='settled' AND money.currency=p.currency AND money.currency_scale=2 AND money.amount_units=p.amount_minor
 WHERE p.kind='receipt' AND p.amount_minor>0 AND ((p.status='settled' AND journal.status='posted') OR (p.status='voided' AND journal.status='reversed'))
 AND receipt.snapshot_json::jsonb->>'paymentId'=p.id AND receipt.snapshot_json::jsonb->>'journalId'=p.journal_id
 AND jsonb_array_length(receipt.snapshot_json::jsonb->'allocations')=1
 AND receipt.snapshot_json::jsonb->'allocations' @> jsonb_build_array(jsonb_build_object('invoiceId',invoice.id,'amountMinor',allocation.amount_minor::text))
 AND captured.evidence_json::jsonb->'lines'=(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM finance_journal_lines line WHERE line.journal_id=journal.id)
 AND NOT EXISTS(SELECT 1 FROM finance_allocations other WHERE other.payment_id=p.id AND other.id<>allocation.id)) receipt ON receipt.company_id=refund.company_id AND receipt.invoice_id=invoice.id AND receipt.party_id=refund.party_id AND receipt.currency=refund.currency AND receipt.status='settled'
 JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) received ON received.id=receipt.journal_id AND received.company_id=refund.company_id AND received.chart_id=refund.chart_id AND received.currency=refund.currency AND received.status='posted'
 JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) account ON account.id=receipt.bank_account AND account.company_id=refund.company_id AND account.chart_id=refund.chart_id AND account.currency=refund.currency AND account.category='asset' AND account.control_kind='bank' AND account.status='active' AND account.id<>refund.balance_account_id
 JOIN (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) chart ON chart.id=refund.chart_id AND chart.company_id=refund.company_id AND chart.status='active'
 WHERE refund.billing_correction_id IS NULL AND refund.direction='outgoing' AND refund.branch_id IS NULL AND refund.department_id IS NULL
 AND returned.kind='customer_return' AND returned.status='posted' AND returned.branch_id IS NULL AND returned.stock_journal_id IS NULL AND returned.goods_fx_journal_id IS NULL AND returned.refund_minor=refund.amount_minor AND returned.base_refund_minor=refund.base_amount_minor
 AND sale.branch_id IS NULL AND sale.department_id IS NULL AND sale.warehouse_id IS NULL AND fulfilled.completion_kind='service' AND fulfilled.journal_id IS NULL
 AND NOT EXISTS(SELECT 1 FROM commerce_settings configured WHERE configured.company_id=refund.company_id)
 AND EXISTS(SELECT 1 FROM commerce_fulfillment_lines actual JOIN commerce_order_lines line ON line.id=actual.order_line_id AND line.order_id=sale.id WHERE actual.fulfillment_id=fulfilled.id AND line.item_type='service')
 AND NOT EXISTS(SELECT 1 FROM commerce_fulfillment_lines actual LEFT JOIN commerce_order_lines line ON line.id=actual.order_line_id AND line.order_id=sale.id WHERE actual.fulfillment_id=fulfilled.id AND line.item_type IS DISTINCT FROM 'service')
 AND (SELECT count(*) FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) line WHERE line.journal_id=received.id)=2
 AND EXISTS(SELECT 1 FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) line WHERE line.journal_id=received.id AND line.account_id=account.id AND line.debit_minor=receipt.amount_minor AND line.credit_minor=0)
 AND EXISTS(SELECT 1 FROM (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) line WHERE line.journal_id=received.id AND line.account_id=refund.balance_account_id AND line.credit_minor=receipt.amount_minor AND line.debit_minor=0)
 GROUP BY refund.id,refund.company_id,account.id,account.code,account.name) original WHERE original.company_id=? AND original.obligation_id=? AND original.account_id=?)=?"#;
pub const COMMERCE_RD_GUARD_STOCK_ABSENT_CONDITION: &str = r#"NOT EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?)"#;
pub const COMMERCE_RD_GUARD_STOCK_AVAILABLE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s WHERE s.warehouse_id=? AND s.product_id=? AND s.quantity_milli-
    COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0)
    -inventory_quarantined_quantity(s.warehouse_id,s.product_id)+?>=?)"#;
pub const COMMERCE_RD_GUARD_STOCK_ISSUE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=? AND quantity_milli>=? AND value_minor>=?)"#;
pub const COMMERCE_RD_GUARD_STOCK_RESERVE_AVAILABILITY_CONDITION: &str = r#"COALESCE((SELECT quantity_milli FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?),0)-COALESCE((SELECT sum(quantity_milli) FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?),0)>=?"#;
pub const COMMERCE_RD_GUARD_STOCK_SNAPSHOT_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=? AND quantity_milli=? AND value_minor=?)"#;
pub const COMMERCE_RD_GUARD_STOCK_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=?)"#;
pub const COMMERCE_RD_GUARD_STOCK_WAREHOUSE_EMPTY_CONDITION: &str = r#"NOT EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND quantity_milli>0)"#;
pub const COMMERCE_RD_GUARD_TRANSFER_STOCK_SNAPSHOT_CONDITION: &str = r#"EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND quantity_milli=? AND value_minor=? AND version=?)"#;
pub const COMMERCE_RD_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND version=? AND status='active')"#;
pub const COMMERCE_RD_GUARD_WAREHOUSE_COMPANY_ACTIVE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND status='active')"#;
pub const COMMERCE_RD_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND version=?)"#;
pub const COMMERCE_RD_GUARD_WAREHOUSE_PRODUCT_ACTIVE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_warehouses w JOIN commerce_products p ON p.company_id=w.company_id WHERE w.id=? AND p.id=? AND w.company_id=? AND w.status='active' AND p.status='active')"#;
pub const COMMERCE_RD_GUARD_WAREHOUSE_VERSION_ACTIVE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND version=? AND status='active')"#;
pub const MARKETING_GUARD_ATTACHMENT_ASSET_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND version=?)"#;
pub const MARKETING_GUARD_ATTACHMENT_CAMPAIGN_VERSION_CONDITION: &str = r#"EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=? AND version=?)"#;
pub const MARKETING_GUARD_FORM_CONTENT_EXISTS_CONDITION: &str = r#"EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)"#;
pub const MARKETING_GUARD_MODULE_MEMBER_EXISTS_CONDITION: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)))"#;
pub const MARKETING_GUARD_ATTACHMENT_REVIEWER_CONDITION: &str = r#"(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_file_review.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_file_review.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review)"#;
pub const MARKETING_GUARD_FILE_AUTHORITY_CONDITION: &str = r#"(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_file_scope.department_id)) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_scope)"#;
pub const MARKETING_ATTACHMENT_SOURCE_ASSET_WITNESS_GUARD_CONDITION: &str = r#"(SELECT (to_jsonb(source)-'version'-'updated_at')::text witness FROM marketing_assets source WHERE source.id=? AND source.company_id=?)::jsonb=?::jsonb"#;
pub const MARKETING_ATTACHMENT_SOURCE_CAMPAIGN_WITNESS_GUARD_CONDITION: &str = r#"(SELECT (to_jsonb(source)-'version'-'updated_at')::text witness FROM marketing_campaigns source WHERE source.id=? AND source.company_id=?)::jsonb=?::jsonb"#;
pub const FINANCE_RD_GUARD_TRANSIT_OPEN_PERIOD_CONDITION: &str = r#"1=(SELECT count(*) FROM finance_periods WHERE company_id=? AND state='open' AND start_date<=? AND end_date>=?)"#;
pub const FINANCE_RD_GUARD_TRANSIT_LOSS_ACCOUNT_CONDITION: &str = r#"EXISTS(SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND category='expense' AND status='active')"#;
pub const FINANCE_RD_GUARD_TRANSIT_LOSS_PERIOD_CONDITION: &str = r#"EXISTS(SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?)"#;
/// Byte-exact caller-unit statements for the retired asset caller-unit
/// JSON contract values, named so the arms below never duplicate literals.
pub const ASSET_ATTACHMENT_VERSION_STEP_SQL: &str =
    "UPDATE operational_assets SET version=version+1,updated_at=? WHERE id=? AND version=?";
pub const ASSET_FINANCIAL_PHYSICAL_LOCK_SQL: &str =
    "LOCK TABLE operational_assets,operational_asset_events,operational_asset_finance_links,maintenance_work_orders IN SHARE MODE";
/// Owner-authored read-fragment kinds (fam6 widened stamp). Each kind renders
/// one complete fragment from the Rust-owned `read_fragments` consts and
/// builders and returns zero binds; caller placeholders stay literal in the
/// fragment and bind in the caller's own statement. Zero-input kinds ride
/// the wire with their single self-selector value (the kind string), the
/// same convention as the zero-bind physical lock. Unknown selectors,
/// malformed identifiers and unbounded spans fail closed.
pub const WF_NATIVE_FRAG_SELECT_HEAD: &str = "wf_native_frag_select_head";
pub const WF_NATIVE_FRAG_PROJECTION: &str = "wf_native_frag_projection";
pub const WF_NATIVE_FRAG_FINANCE_SOURCE_REVISION: &str =
    "wf_native_frag_finance_source_revision";
pub const WF_NATIVE_FRAG_TABLE_EXISTS_GUARD: &str = "wf_native_frag_table_exists_guard";
pub const WF_NATIVE_FRAG_APPROVER_UNION: &str = "wf_native_frag_approver_union";
pub const WF_NATIVE_FRAG_APPROVAL_INDEX: &str = "wf_native_frag_approval_index";
pub const WF_NATIVE_FRAG_EXPENSE_POLICY_EXISTS: &str =
    "wf_native_frag_expense_policy_exists";
pub const WF_NATIVE_FRAG_ORDER_FULFILLED_HEAD: &str = "wf_native_frag_order_fulfilled_head";
pub const WF_NATIVE_FRAG_PAYROLL_PAYMENT_BATCH_HEAD: &str =
    "wf_native_frag_payroll_payment_batch_head";
pub const WF_NATIVE_FRAG_PARTICIPANT: &str = "wf_native_frag_participant";
pub const WF_NATIVE_FRAG_PARTICIPANT_ROLE_CHECK: &str =
    "wf_native_frag_participant_role_check";
pub const WF_NATIVE_FRAG_PAYROLL_CANCELLATION_FROM: &str =
    "wf_native_frag_payroll_cancellation_from";
pub const WF_NATIVE_FRAG_PEOPLE_LIFECYCLE_FROM: &str =
    "wf_native_frag_people_lifecycle_from";
pub const FRAG_KINDS: &[&str] = &[
    WF_NATIVE_FRAG_SELECT_HEAD,
    WF_NATIVE_FRAG_PROJECTION,
    WF_NATIVE_FRAG_FINANCE_SOURCE_REVISION,
    WF_NATIVE_FRAG_TABLE_EXISTS_GUARD,
    WF_NATIVE_FRAG_APPROVER_UNION,
    WF_NATIVE_FRAG_APPROVAL_INDEX,
    WF_NATIVE_FRAG_EXPENSE_POLICY_EXISTS,
    WF_NATIVE_FRAG_ORDER_FULFILLED_HEAD,
    WF_NATIVE_FRAG_PAYROLL_PAYMENT_BATCH_HEAD,
    WF_NATIVE_FRAG_PARTICIPANT,
    WF_NATIVE_FRAG_PARTICIPANT_ROLE_CHECK,
    WF_NATIVE_FRAG_PAYROLL_CANCELLATION_FROM,
    WF_NATIVE_FRAG_PEOPLE_LIFECYCLE_FROM,
];
/// Owner-authored whole-guard assertion kinds (fam6 widened stamp). The
/// caller supplies the command id, step, closed selector values and the
/// positional binds; the planner renders the complete guard condition from
/// the Rust-owned fragment consts, so no guard SQL is composed in
/// TypeScript. Unknown selectors, states or arities fail closed.
pub const WF_NATIVE_GUARD_LEGACY_ROUTE: &str = "wf_native_guard_legacy_route";
pub const WF_NATIVE_GUARD_LEGACY_RECORD: &str = "wf_native_guard_legacy_record";
pub const WF_NATIVE_GUARD_APPROVAL_VERSION: &str = "wf_native_guard_approval_version";
pub const WF_NATIVE_GUARD_ROUTE_VERSION: &str = "wf_native_guard_route_version";
pub const WF_NATIVE_GUARD_FLOW_ROUTE: &str = "wf_native_guard_flow_route";
pub const WF_NATIVE_GUARD_FLOW_DEFAULTS: &str = "wf_native_guard_flow_defaults";
pub const WF_NATIVE_GUARD_FLOW_DOCUMENT: &str = "wf_native_guard_flow_document";
pub const GUARD_KINDS: &[&str] = &[
    WF_NATIVE_GUARD_LEGACY_ROUTE,
    WF_NATIVE_GUARD_LEGACY_RECORD,
    WF_NATIVE_GUARD_APPROVAL_VERSION,
    WF_NATIVE_GUARD_ROUTE_VERSION,
    WF_NATIVE_GUARD_FLOW_ROUTE,
    WF_NATIVE_GUARD_FLOW_DEFAULTS,
    WF_NATIVE_GUARD_FLOW_DOCUMENT,
];
const ASSERTION_GUARD_TEMPLATE: &str =
    "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (%ASSERTION_CONDITION%) THEN 1 ELSE 0 END)";
pub const KINDS: &[&str] = &[
    WF_OPENAPPROVAL,
    WF_OPENAPPROVAL2,
    WF_OPENAPPROVAL3,
    WF_INITIALIZELEGACYAPPROVAL,
    WF_INITIALIZELEGACYAPPROVAL2,
    WF_INITIALIZELEGACYAPPROVAL4,
    WF_INITIALIZELEGACYAPPROVAL5,
    WF_INITIALIZELEGACYAPPROVAL6,
    WF_PREPAREDECISION,
    WF_PREPAREDECISION2,
    WF_PREPAREDECISION3,
    WF_CLOSEAPPROVALS,
    WF_CLOSEAPPROVALS2,
    WF_REROUTEAPPROVAL,
    WF_REROUTEAPPROVAL2,
    WF_REROUTEAPPROVAL3,
    WF_REROUTEAPPROVAL4,
    COMMAND_RECEIPT,
    COMMAND_AUTHORITY,
    COMMAND_AUDIT,
    COMMAND_OUTBOX,
    LEGAL_AI_QUEUE,
    AUDIT_DIRECT,
    OUTBOX_DIRECT,
    ORG_DRAFT_AUDIT,
    ORG_DRAFT_OUTBOX,
    WF_NATIVE_WORK_UI_APPROVAL_QUEUE,
    WF_NATIVE_WORK_UI_BETA_APPROVAL,
    WF_NATIVE_LEAVE_EVIDENCE_DECISION,
    WF_NATIVE_SPENDING_SETTINGS_HISTORY,
    WF_NATIVE_STAFF_TASK_ALERT_APPROVERS,
    WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE,
    WF_NATIVE_WORK_REPORT_DECISIONS,
    WF_NATIVE_WORK_REPORT_SAVED_ROUTES,
    WF_NATIVE_APPROVAL_ADMINISTRATION_QUEUE,
    WF_NATIVE_LEGAL_DECISION_HISTORY,
    WF_NATIVE_FLOW_DEFINITIONS_INSTANCE,
    WF_NATIVE_APPROVAL_INSTANCE_CURRENT,
    WF_NATIVE_APPROVAL_INSTANCE_BY_ID,
    WF_NATIVE_APPROVAL_STEPS_BY_INSTANCE,
    WF_NATIVE_FLOW_ROUTES_BY_COMPANY,
    WF_NATIVE_FLOW_ROUTES_BY_COMPANY_KIND_RECORD,
    WF_NATIVE_FLOW_DEFAULTS_BY_COMPANY,
    WF_NATIVE_FLOW_DEFAULTS_REVISION,
    WF_NATIVE_FLOW_DEFAULTS_BY_KIND_REVISION,
    WF_NATIVE_FLOW_ROUTES_STEPS_JSON,
    WF_NATIVE_FINANCE_SALES_COMPLETION,
    WF_NATIVE_FINANCE_SOURCE_REVISION,
    WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE,
    WF_NATIVE_COMMAND_RECEIPT_REPLAY,
    WF_NATIVE_OPEN_APPROVAL_PREVIOUS,
    WF_NATIVE_APPROVAL_VIEW_HISTORY,
    WF_NATIVE_APPROVAL_VIEW_HISTORY_BATCH,
    WF_NATIVE_APPROVAL_STEPS_APPROVER,
    WF_NATIVE_APPROVAL_STEPS_BATCH,
    WF_NATIVE_EXPENSE_BATCH_INSTANCES,
    WF_NATIVE_CALENDAR_INDEX_FACTS,
    WF_NATIVE_RECORD_DETAILS_HISTORY,
    WF_NATIVE_INVENTORY_AUDIT_HISTORY,
    WF_NATIVE_FLOW_EVENTS_HISTORY,
    WF_NATIVE_FLOW_EVENTS_RECORD_HISTORY,
    WF_NATIVE_ROUTE_CHECK_ASSERTION,
    WF_NATIVE_READ_APPROVAL_STEP_BY_ORDINAL,
    WF_NATIVE_READ_APPROVAL_STEP_APPROVER_BY_ORDINAL,
    WF_NATIVE_READ_COMMAND_RECEIPT_RECORD_ID,
    WF_NATIVE_READ_COMMAND_RECEIPT_RESULT_BY_OPERATION,
    WF_NATIVE_READ_COMMAND_RECEIPT_OPERATION,
    WF_NATIVE_LOCK_WORK_SETTLEMENT_SOURCES,
    WF_NATIVE_LOCK_WORK_TASK_SOURCES,
    WF_NATIVE_COMMAND_ASSERTION_CLEAR,
    WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION,
    WF_NATIVE_ASSET_ATTACHMENT_ASSERTION,
    WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP,
    WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK,
    WF_NATIVE_FLOW_NOTIFICATION,
];

fn statement(kind: &str) -> Option<(&'static str, usize)> {
    Some(match kind {
        COMMAND_RECEIPT => (
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
             VALUES(?,?,?,?,?,?,?,?)",
            8,
        ),
        COMMAND_AUTHORITY => (
            "UPDATE command_receipts SET authority_json=(authority_json::jsonb || \
             (SELECT jsonb_build_object('scopeKind',scope_kind,'scopeNodeId',scope_node_id) FROM assignments WHERE id=?))::text \
             WHERE command_id=?",
            2,
        ),
        COMMAND_AUDIT => (
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
             VALUES(?,?,?,?,?,?,?,?,?,?,(SELECT authority_json FROM command_receipts WHERE command_id=?))",
            11,
        ),
        COMMAND_OUTBOX => (
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
             VALUES(?,?,?,?,?,?,?,?)",
            8,
        ),
        LEGAL_AI_QUEUE => ("INSERT INTO legal_ai_proposals(id,item_id,source_version,source_hash,question,state,created_by,created_at,actor_json) VALUES(?,?,?,?,?,'queued',?,?,?)", 8),
        AUDIT_DIRECT => (
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
             VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            11,
        ),
        OUTBOX_DIRECT => (
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
             VALUES(?,?,?,?,?,?,?,?)",
            8,
        ),
        ORG_DRAFT_AUDIT => (
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at) \
             VALUES(?,?,?,?,'organization.draft.applied','organization_draft_request',?,1,?,?)",
            7,
        ),
        ORG_DRAFT_OUTBOX => (
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
             VALUES(?,?,'organization.draft.applied','organization_draft_request',?,1,?,?)",
            5,
        ),
        WF_OPENAPPROVAL => (
            "UPDATE approval_instances SET state='superseded',version=version+1,updated_at=? WHERE record_type=? AND record_id=? AND state IN ('pending','blocked')",
            3,
        ),
        WF_OPENAPPROVAL2 => (
            "INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?, ?,?)",
            13,
        ),
        WF_OPENAPPROVAL3 => (
            "INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,approver_pool_json,required_role,stage,route_snapshot_json) VALUES(?,?,?,?,?,?,?,?,?)",
            9,
        ),
        WF_INITIALIZELEGACYAPPROVAL => (
            "INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority) VALUES(?,?,?,?,?)",
            5,
        ),
        WF_INITIALIZELEGACYAPPROVAL2 => (
            "UPDATE approval_instances SET state='pending',branch_id=?,department_id=?,blocked_reason=NULL,version=version+1,updated_at=? WHERE id=?",
            4,
        ),
        WF_INITIALIZELEGACYAPPROVAL4 => (
            "INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) VALUES(?,?,'initialize','system','Initialize pending request under department routing',?,?,?)",
            5,
        ),
        WF_INITIALIZELEGACYAPPROVAL5 => {
            ("INSERT INTO audit_events VALUES(?,?,?,?,?,?,?,?,?,?)", 10)
        }
        WF_INITIALIZELEGACYAPPROVAL6 => (
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES(?,?,?,?,?,?,?,?)",
            8,
        ),
        WF_PREPAREDECISION => (
            "UPDATE approval_steps SET state=?,approver_user_id=? WHERE id=?",
            3,
        ),
        WF_PREPAREDECISION2 => (
            "UPDATE approval_instances SET state=?,current_step=?,version=version+1,updated_at=? WHERE id=?",
            4,
        ),
        WF_PREPAREDECISION3 => (
            "INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,previous_approver_user_id,approver_user_id,reason,reviewed_version,command_id,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            12,
        ),
        WF_CLOSEAPPROVALS => (
            "INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) SELECT ?||'-'||id,id,?,?,?,?,?,? FROM approval_instances WHERE record_type=? AND record_id=? AND state IN ('pending','blocked','approved')",
            9,
        ),
        WF_CLOSEAPPROVALS2 => (
            "UPDATE approval_instances SET state=?,version=version+1,updated_at=? WHERE record_type=? AND record_id=? AND state IN ('pending','blocked','approved')",
            4,
        ),
        WF_REROUTEAPPROVAL => (
            "UPDATE flow_routes SET steps_json=jsonb_set(steps_json::jsonb,ARRAY[?::text,'primaryUserId'],to_jsonb(?::text),true)::text,version=version+1 WHERE company_id=? AND kind=? AND record_id=?",
            5,
        ),
        WF_REROUTEAPPROVAL2 => (
            "UPDATE approval_steps SET approver_user_id=?,approver_pool_json=?,authority=?,route_snapshot_json=? WHERE id=? AND state='pending'",
            5,
        ),
        WF_REROUTEAPPROVAL3 => (
            "UPDATE approval_instances SET blocked_reason=NULL,version=version+1,updated_at=? WHERE id=?",
            2,
        ),
        WF_REROUTEAPPROVAL4 => (
            "INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,previous_approver_user_id,approver_user_id,reason,reviewed_version,command_id,created_at) VALUES(?,?,?,'reroute',?,?,?,?,?,?,?)",
            10,
        ),
        WF_LEGAL_ADVANCEROUTE => (
            "UPDATE approval_instances SET version=version+1,updated_at=? WHERE id=?",
            2,
        ),
        WF_LEGAL_REPLACEREVIEWER => ("UPDATE approval_steps SET approver_user_id=? WHERE id=?", 2),
        WF_LEGAL_RECORDREROUTE => (
            "INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,reason,reviewed_version,command_id,created_at,previous_approver_user_id,approver_user_id) VALUES(?,?,?,'reroute',?,?,?,?,?,?,?)",
            10,
        ),
        WF_LEGAL_DECIDESTEP => ("UPDATE approval_steps SET state=? WHERE id=?", 2),
        WF_LEGAL_RECORDDECISION => (
            "INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,reason,reviewed_version,command_id,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?,?,?)",
            10,
        ),
        WF_LEGAL_CANCELROUTE => (
            "UPDATE approval_instances SET state=?,version=version+1,updated_at=? WHERE id=?",
            3,
        ),
        WF_LEGAL_ADVANCESTEP => (
            "UPDATE approval_instances SET current_step=current_step+1,version=version+1,updated_at=? WHERE id=?",
            2,
        ),
        WF_LEGAL_APPROVEROUTE => (
            "UPDATE approval_instances SET state='approved',version=version+1,updated_at=? WHERE id=?",
            2,
        ),
        WF_FLOW_STAGEROUTESTATEMENTSEFFECT => (
            "INSERT INTO flow_routes(company_id,kind,record_id,defaults_revision,steps_json,created_at) VALUES(?,?,?,?,?,?)",
            6,
        ),
        WF_FLOW_STAGEPREPAREFLOWCOMMANDSTEPS => (
            "INSERT INTO flow_events(id,command_id,company_id,kind,record_id,step_key,action,actor_user_id,actor_name,reason,record_version,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            12,
        ),
        WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT => (
            "UPDATE flow_routes SET steps_json=jsonb_set(steps_json::jsonb,'{stock_gl,primaryUserId}',to_jsonb(?::text))::text,version=version+1 WHERE company_id=? AND kind='order' AND record_id=?",
            3,
        ),
        WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT2 => (
            "UPDATE flow_routes SET steps_json=?,version=version+1 WHERE company_id=? AND kind=? AND record_id=?",
            4,
        ),
        WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT3 => (
            "INSERT INTO flow_defaults(company_id,kind,step_key,branch_id,department_id,primary_user_id,created_by,reason,created_at) VALUES(?,?,?,?,?,?,?,?,?)",
            9,
        ),
        WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT4 => (
            "INSERT INTO flow_events(id,command_id,company_id,kind,record_id,step_key,action,actor_user_id,actor_name,reason,record_version,created_at) VALUES(?,?,?,?,?,?,'assign',?,?,?,?,?)",
            11,
        ),
        WF_PORTAL_AUDIT => (
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            11,
        ),
        WF_PORTAL_OUTBOX => (
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES(?,?,?,?,?,?,?,?)",
            8,
        ),
                WF_NATIVE_APPROVAL_PLANNING_0 => ("INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) SELECT ?||'-'||id,id,?,?,?,?,?,? FROM approval_instances WHERE record_type=? AND record_id=? AND state IN ('pending','blocked','approved')", 9),
        WF_NATIVE_APPROVAL_PLANNING_1 => ("UPDATE approval_instances SET state=?,version=version+1,updated_at=? WHERE record_type=? AND record_id=? AND state IN ('pending','blocked','approved')", 4),
        WF_NATIVE_BETA_INVITATION_SOURCES_2 => ("\"INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at) VALUES(?,?,?,?,'beta.member.join','beta_member',?,1,'Verified invitation acceptance',?)\",", 6),
        WF_NATIVE_COMMAND_ASSERTIONS_3 => ("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (%ASSERTION_CONDITION%) THEN 1 ELSE 0 END)", 2),
        WF_NATIVE_FLOW_NOTIFICATION => ("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING", 8),
        WF_NATIVE_ROUTE_CHECK_ASSERTION => ("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (%ASSERTION_CONDITION%) THEN 1 ELSE 0 END)", 2),
        WF_NATIVE_FINANCE_BOOK_ADJUSTMENT_EFFECTS_4 => ("INSERT INTO decision_evidence VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_FINANCE_BUSINESS_CONTRACT_EFFECTS_5 => ("INSERT INTO decision_evidence VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_FINANCE_OWNER_DECISION_EFFECTS_6 => ("INSERT INTO decision_evidence VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_FINANCE_OWNER_DECISION_EFFECTS_7 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_INVENTORY_COUNTS_SOURCES_8 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_INVENTORY_TRANSFERS_SOURCES_9 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_LEAVE_REVIEW_FACTS_10 => ("INSERT INTO decision_evidence VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_PAYROLL_OWNER_FACTS_11 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_PAYROLL_OWNER_FACTS_12 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_PAYROLL_OWNER_FACTS_13 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_PAYROLL_OWNER_FACTS_14 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_PAYROLL_OWNER_FACTS_15 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) SELECT ?,?,?,?,?,?,?,input_digest,? FROM (SELECT \"id\",\"company_id\",\"pay_group_id\",\"country_pack_id\",\"period_start\",\"period_end\",\"pay_date\",\"currency\",\"mode\",\"status\",\"revision\",\"totals_json\",\"input_digest\",\"error_message\",\"version\",\"created_by\",\"approved_by\",\"posted_by\",\"created_at\",\"updated_at\",\"scope_engagement_id\",\"submitted_by\",\"submitted_digest\",\"submitted_at\",\"adjustment_of_run_id\" FROM hr_payroll_runs) hr_payroll_runs WHERE id=?", 9),
        WF_NATIVE_PAYROLL_OWNER_FACTS_16 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_PAYROLL_STATUTORY_DECISION_EFFECTS_17 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_PEOPLE_EVALUATION_FACTS_18 => ("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_PEOPLE_LIFECYCLE_AUDIT_EFFECTS_19 => ("INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(?,?,?,?,?,'people_lifecycle',?,?,?,?,(SELECT authority_json FROM command_receipts WHERE command_id=?))", 10),
        WF_NATIVE_RUNTIME_JOB_EFFECTS_20 => ("WITH candidates AS MATERIALIZED (
    SELECT e.id,e.created_at FROM outbox_events e WHERE e.processed_at IS NULL AND e.dead_letter_at IS NULL
      AND e.next_attempt_at<=? AND (e.claim_until IS NULL OR e.claim_until<?)
      AND NOT erpx_native_outbox_owned(e)
      AND NOT (e.event_type LIKE 'task.%' OR e.event_type = 'routine.run' OR (e.event_type LIKE 'leave.%' AND e.event_type NOT LIKE 'leave.policy.%') OR (e.event_type LIKE 'overtime.%' AND e.event_type <> 'overtime.eligibility') OR e.event_type LIKE 'people.payroll.%' OR e.event_type IN ('pms.reservation.create','pms.reservation.cancel','pms.stay.check_in','pms.stay.check_out','pms.task.complete','pms.task.inspect','pms.payment.request_transfer','pms.payment.verify_transfer','pms.payment.cancel_transfer','pms.charge.correction.request','pms.charge.correction.review','pms.refund.request','pms.refund.approve','pms.refund.reject','pms.refund.pay','pms.shift.close','pms.shift.review','pms.night.step') OR e.event_type IN ('commerce.customer-notification.queue','commerce.customer-notification.retry','commerce.customer-notification.reconcile','request.ai.prepare'))
      ORDER BY e.created_at,e.id FOR UPDATE OF e SKIP LOCKED LIMIT 50)
    UPDATE outbox_events SET lease_token=?,claim_until=?,attempts=attempts+1
    WHERE id=(SELECT c.id FROM candidates c JOIN outbox_events e ON e.id=c.id
      WHERE NOT erpx_native_outbox_owned(e)
      AND NOT (e.event_type LIKE 'task.%' OR e.event_type = 'routine.run' OR (e.event_type LIKE 'leave.%' AND e.event_type NOT LIKE 'leave.policy.%') OR (e.event_type LIKE 'overtime.%' AND e.event_type <> 'overtime.eligibility') OR e.event_type LIKE 'people.payroll.%' OR e.event_type IN ('pms.reservation.create','pms.reservation.cancel','pms.stay.check_in','pms.stay.check_out','pms.task.complete','pms.task.inspect','pms.payment.request_transfer','pms.payment.verify_transfer','pms.payment.cancel_transfer','pms.charge.correction.request','pms.charge.correction.review','pms.refund.request','pms.refund.approve','pms.refund.reject','pms.refund.pay','pms.shift.close','pms.shift.review','pms.night.step') OR e.event_type IN ('commerce.customer-notification.queue','commerce.customer-notification.retry','commerce.customer-notification.reconcile','request.ai.prepare'))
      ORDER BY c.created_at,c.id LIMIT 1)
    RETURNING id,event_type,aggregate_id,aggregate_version,payload_json,attempts,lease_token", 4),
        WF_NATIVE_RUNTIME_JOB_EFFECTS_21 => ("UPDATE outbox_events SET claim_until=? WHERE id=? AND lease_token=? AND processed_at IS NULL", 3),
        WF_NATIVE_RUNTIME_JOB_EFFECTS_22 => ("UPDATE outbox_events SET processed_at=?,published_at=?,claim_until=NULL,lease_token=NULL,last_error=NULL WHERE id=? AND lease_token=?", 4),
        WF_NATIVE_RUNTIME_JOB_EFFECTS_23 => ("UPDATE outbox_events SET claim_until=NULL,lease_token=NULL,next_attempt_at=?,last_error=?,dead_letter_at=? WHERE id=? AND lease_token=?", 5),
        WF_NATIVE_SYSTEM_PAYROLL_PREVIEW_EVENTS_24 => ("INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at)
          VALUES(?,?,'system:payroll-schedule','system:payroll-schedule','people.payroll.calculate','people_payroll',?,?,'Scheduled gross-pay preview',?)", 5),
        WF_NATIVE_SYSTEM_PAYROLL_PREVIEW_EVENTS_25 => ("INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at)
          VALUES(?,?,'people.payroll.calculate','people_payroll',?,?,?,?)", 6),
        WF_NATIVE_FINANCE_BUSINESS_CONTRACT_RESIDUAL => ("INSERT INTO decision_evidence VALUES(?,?,?,?,?,?,?,?,?)", 9),
        WF_NATIVE_TECH_PROVISION_OUTBOX => ("INSERT INTO outbox_events(command_id,aggregate_id,payload_json,created_at,id,event_type,aggregate_type,aggregate_version) VALUES(?,?,?,?,?,'people.provision.applied','people_provision',1) ON CONFLICT DO NOTHING", 5),
        WF_NATIVE_LIFECYCLE_OUTBOX => ("INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES(?,?,?,'people_lifecycle',?,?,?,?)", 7),
        WF_NATIVE_LIFECYCLE_WORKER_OUTBOX => ("INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES(?,?,'people.lifecycle.applied','people_lifecycle',?,?,?,?)", 6),
        // Owner-local reads: fixed SELECTs executed by the caller on its own
        // serializable unit. These carry no receipt/audit/outbox write ledger.
        WF_NATIVE_WORK_UI_APPROVAL_QUEUE => (
            "SELECT a.*,s.approver_user_id FROM approval_instances a LEFT JOIN approval_steps s ON s.instance_id=a.id AND s.ordinal=a.current_step WHERE a.company_id=? AND (?=0 OR a.record_type='expense') AND a.state IN ('pending','blocked') ORDER BY a.created_at LIMIT 250",
            2,
        ),
        WF_NATIVE_WORK_UI_BETA_APPROVAL => (
            "SELECT 1 FROM approval_instances WHERE id=? AND company_id=? AND record_type='expense'",
            2,
        ),
        WF_NATIVE_LEAVE_EVIDENCE_DECISION => (
            "SELECT 1 FROM approval_instances instance JOIN approval_decisions decision ON decision.instance_id=instance.id WHERE instance.company_id=? AND instance.record_type='leave' AND instance.record_id=? AND decision.action IN ('approve','reject','override') AND iam_same_person(decision.actor_user_id,?,instance.company_id) LIMIT 1",
            3,
        ),
        WF_NATIVE_SPENDING_SETTINGS_HISTORY => (
            "SELECT 'Company spending rules' title,record_version version,actor_id actor,created_at at,'Spending rules revision' kind FROM audit_events WHERE action='spending.template.save' AND record_id=? AND authority_json::jsonb->>'companyId'=? ORDER BY created_at DESC",
            2,
        ),
        WF_NATIVE_STAFF_TASK_ALERT_APPROVERS => (
            "SELECT s.approver_user_id FROM approval_instances i JOIN approval_steps s ON s.instance_id=i.id AND s.state='pending' WHERE i.company_id=? AND i.record_type='task' AND i.record_id=? AND i.state='pending'",
            2,
        ),
        WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE => (
            "SELECT i.record_type kind,i.record_id id,i.updated_at FROM approval_instances i JOIN approval_steps s ON s.instance_id=i.id AND s.ordinal=i.current_step WHERE i.company_id=? AND i.state='pending' AND s.state='pending' AND s.stage='department_approval' AND i.record_type IN ('expense','leave','overtime') ORDER BY i.updated_at DESC LIMIT 150",
            1,
        ),
        WF_NATIVE_WORK_REPORT_DECISIONS => (
            "SELECT i.record_id,d.id,d.action,d.actor_user_id actor,d.created_at at,d.reason,COALESCE(s.stage,s.authority,'') step,i.cycle,s.route_snapshot_json policy FROM approval_instances i JOIN approval_decisions d ON d.instance_id=i.id LEFT JOIN approval_steps s ON s.id=d.step_id WHERE i.company_id=? AND i.record_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY d.created_at,d.id",
            2,
        ),
        WF_NATIVE_WORK_REPORT_SAVED_ROUTES => (
            "SELECT i.record_id,i.cycle,s.ordinal,s.approver_user_id,s.stage,s.authority,s.route_snapshot_json FROM approval_instances i JOIN approval_steps s ON s.instance_id=i.id WHERE i.company_id=? AND i.record_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY i.cycle,s.ordinal",
            2,
        ),
        WF_NATIVE_APPROVAL_ADMINISTRATION_QUEUE => (
            "SELECT record_type,record_id FROM approval_instances WHERE company_id=? AND state IN ('pending','blocked') AND (?::text IS NULL OR (record_type=? AND record_id=?)) ORDER BY created_at LIMIT 50",
            4,
        ),
        WF_NATIVE_LEGAL_DECISION_HISTORY => (
            "SELECT d.* FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id WHERE i.record_type='legal' AND i.record_id=? AND i.company_id=? ORDER BY d.insertion_order",
            2,
        ),
        WF_NATIVE_FLOW_DEFINITIONS_INSTANCE => (
            "SELECT * FROM approval_instances WHERE company_id=? AND record_type=? AND record_id=? ORDER BY insertion_order DESC LIMIT 1",
            3,
        ),
        WF_NATIVE_APPROVAL_INSTANCE_CURRENT => (
            "SELECT * FROM approval_instances WHERE record_type=? AND record_id=? AND company_id=? ORDER BY insertion_order DESC LIMIT 1",
            3,
        ),
        WF_NATIVE_APPROVAL_INSTANCE_BY_ID => (
            "SELECT * FROM approval_instances WHERE id=? AND company_id=?",
            2,
        ),
        WF_NATIVE_APPROVAL_STEPS_BY_INSTANCE => (APPROVAL_STEPS_BY_INSTANCE_SQL, 1),
        WF_NATIVE_FLOW_ROUTES_BY_COMPANY => ("SELECT * FROM flow_routes WHERE company_id=?", 1),
        WF_NATIVE_FLOW_ROUTES_BY_COMPANY_KIND_RECORD => (
            "SELECT * FROM flow_routes WHERE company_id=? AND kind=? AND record_id=?",
            3,
        ),
        WF_NATIVE_FLOW_DEFAULTS_BY_COMPANY => (
            "SELECT * FROM flow_defaults WHERE company_id=? ORDER BY CASE WHEN department_id IS NOT NULL THEN 3 WHEN branch_id IS NOT NULL THEN 2 ELSE 1 END DESC,revision DESC",
            1,
        ),
        WF_NATIVE_FLOW_DEFAULTS_REVISION => (
            "SELECT COALESCE(MAX(revision),0) revision FROM flow_defaults WHERE company_id=?",
            1,
        ),
        WF_NATIVE_FLOW_DEFAULTS_BY_KIND_REVISION => (
            "SELECT revision,step_key,primary_user_id FROM flow_defaults WHERE company_id=? AND kind=? AND (branch_id IS NULL OR branch_id=?) AND (department_id IS NULL OR department_id=?) AND revision<=? ORDER BY CASE WHEN department_id IS NOT NULL THEN 3 WHEN branch_id IS NOT NULL THEN 2 ELSE 1 END DESC,revision DESC",
            5,
        ),
        WF_NATIVE_FLOW_ROUTES_STEPS_JSON => (
            "SELECT steps_json FROM flow_routes WHERE company_id=? AND kind=? AND record_id=?",
            3,
        ),
        WF_NATIVE_FINANCE_SALES_COMPLETION => (
            "SELECT result_json FROM command_receipts WHERE record_id=? AND operation='finance.sales-invoice.prepare' AND authority_json::jsonb->>'companyId'=? ORDER BY created_at DESC LIMIT 1",
            2,
        ),
        WF_NATIVE_FINANCE_SOURCE_REVISION => (
            "SELECT (SELECT count(*) FROM command_receipts WHERE authority_json::jsonb->>'companyId'=? AND (operation LIKE 'finance.%' OR operation LIKE 'commerce.%' OR operation LIKE 'expense.%' OR operation LIKE 'pms.%' OR operation LIKE 'people.payroll.%') AND operation NOT LIKE 'finance.ai.%' AND operation NOT LIKE 'expense.ai.%') AS revision",
            1,
        ),
        WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE => (
            "SELECT jsonb_build_object('receipts',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.command_id) FROM command_receipts r WHERE r.record_id=? AND r.authority_json::jsonb->>'companyId'=?),'audit',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM audit_events a JOIN command_receipts r ON r.command_id=a.command_id WHERE a.record_id=? AND r.authority_json::jsonb->>'companyId'=?),'outbox',(SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM outbox_events o WHERE o.aggregate_id=? AND o.payload_json::jsonb->>'companyId'=?))::text image",
            6,
        ),
        WF_NATIVE_COMMAND_RECEIPT_REPLAY => (
            "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=?",
            1,
        ),
        WF_NATIVE_OPEN_APPROVAL_PREVIOUS => (
            "SELECT COALESCE(MAX(cycle),0) cycle FROM approval_instances WHERE record_type=? AND record_id=? AND phase=?",
            3,
        ),
        WF_NATIVE_APPROVAL_VIEW_HISTORY => (
            "SELECT d.*,COALESCE(p.legal_name,d.actor_user_id) actor_name,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=i.company_id AND iam_same_person(user_id,d.previous_approver_user_id,company_id) AND merged_into_id IS NULL LIMIT 1) previous_approver_name,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=i.company_id AND iam_same_person(user_id,d.approver_user_id,company_id) AND merged_into_id IS NULL LIMIT 1) approver_name FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=d.actor_user_id AND p.company_id=i.company_id AND p.merged_into_id IS NULL WHERE i.record_type=? AND i.record_id=? AND i.company_id=? ORDER BY d.created_at,d.insertion_order",
            3,
        ),
        WF_NATIVE_APPROVAL_VIEW_HISTORY_BATCH => (
            "SELECT i.record_id batch_record_id,d.*,COALESCE(p.legal_name,d.actor_user_id) actor_name,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=i.company_id AND iam_same_person(user_id,d.previous_approver_user_id,company_id) AND merged_into_id IS NULL LIMIT 1) previous_approver_name,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=i.company_id AND iam_same_person(user_id,d.approver_user_id,company_id) AND merged_into_id IS NULL LIMIT 1) approver_name FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=d.actor_user_id AND p.company_id=i.company_id AND p.merged_into_id IS NULL WHERE i.record_type='expense' AND i.record_id IN(SELECT value FROM erpx_json_each(?)) AND i.company_id=? ORDER BY d.created_at,d.insertion_order",
            2,
        ),
        WF_NATIVE_APPROVAL_STEPS_APPROVER => (
            "SELECT s.*,COALESCE(p.legal_name,s.approver_user_id) approver_name FROM approval_steps s LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=s.approver_user_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE s.instance_id=? ORDER BY s.ordinal",
            2,
        ),
        WF_NATIVE_APPROVAL_STEPS_BATCH => (
            "SELECT s.*,COALESCE(p.legal_name,s.approver_user_id) approver_name FROM approval_steps s LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=s.approver_user_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE s.instance_id IN(SELECT value FROM erpx_json_each(?)) ORDER BY s.ordinal",
            2,
        ),
        WF_NATIVE_EXPENSE_BATCH_INSTANCES => (
            "SELECT DISTINCT ON(record_id) * FROM approval_instances WHERE record_type='expense' AND company_id=? AND record_id IN(SELECT value FROM erpx_json_each(?)) ORDER BY record_id,insertion_order DESC",
            2,
        ),
        WF_NATIVE_CALENDAR_INDEX_FACTS => (
            "SELECT record_id,action,actor,at FROM (SELECT e.record_id,e.action,coalesce(p.legal_name,'Authorized colleague') actor,e.created_at at,row_number() OVER(PARTITION BY e.record_id ORDER BY e.created_at DESC,e.id DESC) ordinal FROM audit_events e JOIN command_receipts r ON r.command_id=e.command_id LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=e.actor_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE r.authority_json::jsonb->>'companyId'=? AND e.record_id IN (SELECT jsonb_array_elements_text(?::jsonb))) h WHERE ordinal<=20 ORDER BY at DESC",
            3,
        ),
        WF_NATIVE_RECORD_DETAILS_HISTORY => (
            "SELECT action,actor_id,created_at,record_version FROM audit_events WHERE record_id=? ORDER BY created_at DESC LIMIT 50",
            1,
        ),
        WF_NATIVE_INVENTORY_AUDIT_HISTORY => (
            "SELECT a.id,a.action,a.created_at,COALESCE(p.legal_name,a.actor_id) actor_name FROM audit_events a LEFT JOIN hr_people p ON p.user_id=a.actor_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE a.record_id=? ORDER BY a.created_at DESC",
            2,
        ),
        WF_NATIVE_FLOW_EVENTS_HISTORY => (
            "SELECT kind,record_id,action,actor_name,created_at,reason,step_key FROM flow_events WHERE company_id=? ORDER BY created_at,id",
            1,
        ),
        WF_NATIVE_FLOW_EVENTS_RECORD_HISTORY => (
            "SELECT action,actor_name,created_at,reason,step_key FROM flow_events WHERE company_id=? AND kind=? AND record_id=? ORDER BY created_at,id",
            3,
        ),
        WF_NATIVE_READ_APPROVAL_STEP_BY_ORDINAL => (APPROVAL_STEP_BY_ORDINAL_SQL, 2),
        WF_NATIVE_READ_APPROVAL_STEP_APPROVER_BY_ORDINAL => (
            APPROVAL_STEP_APPROVER_BY_ORDINAL_SQL,
            2,
        ),
        WF_NATIVE_READ_COMMAND_RECEIPT_RECORD_ID => (COMMAND_RECEIPT_RECORD_ID_SQL, 1),
        WF_NATIVE_READ_COMMAND_RECEIPT_RESULT_BY_OPERATION => (
            COMMAND_RECEIPT_RESULT_BY_OPERATION_SQL,
            2,
        ),
        WF_NATIVE_READ_COMMAND_RECEIPT_OPERATION => (COMMAND_RECEIPT_OPERATION_SQL, 1),
        WF_NATIVE_LOCK_WORK_SETTLEMENT_SOURCES => (WORK_SETTLEMENT_READ_LOCK_SQL, 0),
        WF_NATIVE_LOCK_WORK_TASK_SOURCES => (WORK_TASK_SOURCE_LOCK_SQL, 0),
        WF_NATIVE_COMMAND_ASSERTION_CLEAR => (COMMAND_ASSERTION_CLEAR_SQL, 1),
        WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION => ("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (%ASSERTION_CONDITION%) THEN 1 ELSE 0 END)", 2),
        WF_NATIVE_ASSET_ATTACHMENT_ASSERTION => ("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (%ASSERTION_CONDITION%) THEN 1 ELSE 0 END)", 2),
        WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP => (ASSET_ATTACHMENT_VERSION_STEP_SQL, 3),
        WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK => (ASSET_FINANCIAL_PHYSICAL_LOCK_SQL, 0),
_ => return None,
    })
}

pub fn supported(kind: &str) -> bool {
    statement(kind).is_some() || FRAG_KINDS.contains(&kind) || GUARD_KINDS.contains(&kind)
}

fn frag_span_ok(span: &str) -> bool {
    !span.trim().is_empty()
        && span.chars().count() <= 32768
        && !span.contains(';')
        && !span.contains("--")
        && !span.contains("/*")
        && !span.contains("*/")
}

fn ident_ok(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn expr_ok(value: &str) -> bool {
    value == "?"
        || value.split('.').all(|part| {
            let mut chars = part.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

fn approver_union(variant: &str) -> Option<String> {
    use crate::domain::read_fragments::{json_each, SELECT_HEAD};
    match variant {
        "step" => Some(format!(
            "{}ast.approver_user_id user_id UNION {}",
            SELECT_HEAD,
            json_each("COALESCE(ast.approver_pool_json,'[]')")
        )),
        "plain" => Some(format!(
            "{}approver_user_id UNION {}",
            SELECT_HEAD,
            json_each("COALESCE(approver_pool_json,'[]')")
        )),
        _ => None,
    }
}

fn record_table(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind {
        "expense" | "legal" => Some(("finance_expenses", "status")),
        "leave" | "leave_cancellation" => Some(("leave_requests", "state")),
        "overtime" => Some(("overtime_requests", "state")),
        "task" => Some(("staff_tasks", "state")),
        _ => None,
    }
}

fn flow_table(kind: &str) -> Option<&'static str> {
    match kind {
        "expense" => Some("finance_expenses"),
        "leave" => Some("leave_requests"),
        "staff_task" => Some("staff_tasks"),
        "request" => Some("employee_requests"),
        "stock_count" => Some("inventory_counts"),
        "transfer" => Some("inventory_transfers"),
        "order" => Some("commerce_orders"),
        "invoice" => Some("finance_invoices"),
        "journal" => Some("finance_journals"),
        "payroll" => Some("hr_payroll_runs"),
        "record" => Some("workspace_records"),
        _ => None,
    }
}

fn plan_fragment(
    kind: &str,
    values: &[Value],
) -> Result<Option<WorkflowWave3Statement>, BusinessError> {
    use crate::domain::read_fragments as fragments;
    if !FRAG_KINDS.contains(&kind) {
        return Ok(None);
    }
    let text = |index: usize| -> Result<&str, BusinessError> {
        values
            .get(index)
            .and_then(Value::as_str)
            .ok_or_else(invalid)
    };
    let zero_input = |sql: String| -> Result<WorkflowWave3Statement, BusinessError> {
        if values.len() == 1 && values.first().and_then(Value::as_str) == Some(kind) {
            Ok(WorkflowWave3Statement {
                sql,
                values: vec![],
            })
        } else {
            Err(invalid())
        }
    };
    let rendered = match kind {
        WF_NATIVE_FRAG_SELECT_HEAD => zero_input(fragments::SELECT_HEAD.to_owned())?,
        WF_NATIVE_FRAG_FINANCE_SOURCE_REVISION => {
            zero_input(fragments::FINANCE_SOURCE_REVISION.to_owned())?
        }
        WF_NATIVE_FRAG_APPROVAL_INDEX => zero_input(fragments::APPROVAL_INDEX.to_owned())?,
        WF_NATIVE_FRAG_EXPENSE_POLICY_EXISTS => zero_input(
            fragments::expense_policy_exists(fragments::APPROVAL_INDEX),
        )?,
        WF_NATIVE_FRAG_ORDER_FULFILLED_HEAD => zero_input(
            fragments::ORDER_FULFILLED_EXISTS
                .split_once("{from}")
                .map(|(head, _)| head.to_owned())
                .ok_or_else(invalid)?,
        )?,
        WF_NATIVE_FRAG_PAYROLL_PAYMENT_BATCH_HEAD => zero_input(
            fragments::PAYROLL_PAYMENT_BATCH
                .split_once("{from}")
                .map(|(head, _)| head.to_owned())
                .ok_or_else(invalid)?,
        )?,
        WF_NATIVE_FRAG_PAYROLL_CANCELLATION_FROM => {
            zero_input(fragments::PAYROLL_CANCELLATION_FLOW_ROUTES_FROM.to_owned())?
        }
        WF_NATIVE_FRAG_PEOPLE_LIFECYCLE_FROM => {
            zero_input(fragments::PEOPLE_LIFECYCLE_COMMAND_RECEIPTS_FROM.to_owned())?
        }
        WF_NATIVE_FRAG_PROJECTION => {
            if values.len() != 1 {
                return Err(invalid());
            }
            let sql = match text(0)? {
                "approval_decisions" => fragments::APPROVAL_DECISIONS,
                "approval_instances" => fragments::APPROVAL_INSTANCES,
                "approval_steps" => fragments::APPROVAL_STEPS,
                "audit_events" => fragments::AUDIT_EVENTS,
                _ => return Err(invalid()),
            };
            WorkflowWave3Statement {
                sql: sql.to_owned(),
                values: vec![],
            }
        }
        WF_NATIVE_FRAG_APPROVER_UNION => {
            if values.len() != 1 {
                return Err(invalid());
            }
            WorkflowWave3Statement {
                sql: approver_union(text(0)?).ok_or_else(invalid)?,
                values: vec![],
            }
        }
        WF_NATIVE_FRAG_TABLE_EXISTS_GUARD => {
            if values.len() != 2 {
                return Err(invalid());
            }
            let (table, tail) = (text(0)?, text(1)?);
            if !ident_ok(table) || !frag_span_ok(tail) {
                return Err(invalid());
            }
            WorkflowWave3Statement {
                sql: fragments::table_exists_guard(table, tail),
                values: vec![],
            }
        }
        WF_NATIVE_FRAG_PARTICIPANT => {
            if values.len() != 5 {
                return Err(invalid());
            }
            let (kind_in, alias, user, union, role) =
                (text(0)?, text(1)?, text(2)?, text(3)?, text(4)?);
            if record_table(kind_in).is_none()
                || !ident_ok(alias)
                || !expr_ok(user)
                || !frag_span_ok(union)
                || !(role.is_empty() || frag_span_ok(role))
            {
                return Err(invalid());
            }
            WorkflowWave3Statement {
                sql: fragments::participant(kind_in, alias, user, union, role),
                values: vec![],
            }
        }
        WF_NATIVE_FRAG_PARTICIPANT_ROLE_CHECK => {
            if values.len() != 2 {
                return Err(invalid());
            }
            let (from, active) = (text(0)?, text(1)?);
            if !frag_span_ok(from) || !expr_ok(active) {
                return Err(invalid());
            }
            WorkflowWave3Statement {
                sql: fragments::participant_role_check(from, active),
                values: vec![],
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(rendered))
}

fn plan_guard(
    kind: &str,
    values: Vec<Value>,
) -> Result<Option<WorkflowWave3Statement>, BusinessError> {
    use crate::domain::read_fragments as fragments;
    if !GUARD_KINDS.contains(&kind) {
        return Ok(None);
    }
    if values.len() < 3 || values.len() > 64 {
        return Err(invalid());
    }
    let text = |index: usize| -> Result<&str, BusinessError> {
        values
            .get(index)
            .and_then(Value::as_str)
            .ok_or_else(invalid)
    };
    let (condition, binds): (String, Vec<Value>) = match kind {
        WF_NATIVE_GUARD_LEGACY_ROUTE => {
            if values.len() != 5 {
                return Err(invalid());
            }
            (
                format!(
                    "{}blocked') AND {} WHERE instance_id=?)",
                    fragments::APPROVAL_INSTANCE_STATE_PREFIX,
                    fragments::NO_APPROVAL_STEP_EXISTS
                ),
                values[2..].to_vec(),
            )
        }
        WF_NATIVE_GUARD_LEGACY_RECORD => {
            if values.len() != 7 {
                return Err(invalid());
            }
            let (table, column) = record_table(text(2)?).ok_or_else(invalid)?;
            if !matches!(text(5)?, "pending_approval" | "in_review") {
                return Err(invalid());
            }
            (
                fragments::table_exists_guard(
                    table,
                    &format!("id=? AND company_id=? AND {column}=? AND version=?)"),
                ),
                vec![
                    values[3].clone(),
                    values[4].clone(),
                    values[5].clone(),
                    values[6].clone(),
                ],
            )
        }
        WF_NATIVE_GUARD_APPROVAL_VERSION => {
            if values.len() != 8 {
                return Err(invalid());
            }
            let override_flag = values[2].as_bool().ok_or_else(invalid)?;
            let condition = if override_flag {
                format!(
                    "{}state='pending' AND approver_user_id<>?)",
                    fragments::PENDING_INSTANCE_AND_STEP
                )
            } else {
                format!(
                    "{}? IN ({}) AND state='pending')",
                    fragments::PENDING_INSTANCE_AND_STEP,
                    approver_union("plain").ok_or_else(invalid)?
                )
            };
            (condition, values[3..].to_vec())
        }
        WF_NATIVE_GUARD_ROUTE_VERSION => {
            if values.len() != 10 {
                return Err(invalid());
            }
            let (table, column) = record_table(text(2)?).ok_or_else(invalid)?;
            if !matches!(
                text(9)?,
                "approved"
                    | "pending_approval"
                    | "in_review"
                    | "pending_authorization"
                    | "pending_hr"
                    | "pending_verification"
                    | "start_approval"
                    | "completion_approval"
            ) {
                return Err(invalid());
            }
            (
                format!(
                    "{}pending' AND current_step=?) AND {}",
                    fragments::APPROVAL_INSTANCE_STATE_PREFIX,
                    fragments::table_exists_guard(
                        table,
                        &format!("id=? AND company_id=? AND version=? AND {column}=?)"),
                    )
                ),
                values[3..].to_vec(),
            )
        }
        WF_NATIVE_GUARD_FLOW_ROUTE => {
            if values.len() != 6 {
                return Err(invalid());
            }
            (
                fragments::table_exists_guard(
                    "flow_routes",
                    "company_id=? AND kind=? AND record_id=? AND version=?)",
                ),
                values[2..].to_vec(),
            )
        }
        WF_NATIVE_GUARD_FLOW_DEFAULTS => {
            if values.len() != 4 {
                return Err(invalid());
            }
            (
                format!(
                    "({} FROM flow_defaults WHERE company_id=?)=?",
                    fragments::FLOW_DEFAULTS_MAX_REVISION
                ),
                values[2..].to_vec(),
            )
        }
        WF_NATIVE_GUARD_FLOW_DOCUMENT => {
            if values.len() != 6 {
                return Err(invalid());
            }
            let table = flow_table(text(2)?).ok_or_else(invalid)?;
            (
                fragments::table_exists_guard(table, "company_id=? AND id=? AND version=?)"),
                vec![values[3].clone(), values[4].clone(), values[5].clone()],
            )
        }
        _ => return Ok(None),
    };
    let mut out_values = vec![values[0].clone(), values[1].clone()];
    out_values.extend(binds);
    let sql = ASSERTION_GUARD_TEMPLATE.replace("%ASSERTION_CONDITION%", &condition);
    if sql.matches('?').count() != out_values.len() {
        return Err(invalid());
    }
    Ok(Some(WorkflowWave3Statement { sql, values: out_values }))
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "WORKFLOW_WAVE3_WRITE_INVALID",
        "Review the Workflow owner write request.",
    )
}

pub fn plan(kind: &str, values: Vec<Value>) -> Result<WorkflowWave3Statement, BusinessError> {
    if kind == WF_NATIVE_COMMAND_ASSERTIONS_3
        || kind == WF_NATIVE_ROUTE_CHECK_ASSERTION
        || kind == WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION
        || kind == WF_NATIVE_ASSET_ATTACHMENT_ASSERTION
    {
        let (template, _) = statement(kind).ok_or_else(invalid)?;
        if values.len() < 3 || values.len() > 64 {
            return Err(invalid());
        }
        let selected = values
            .last()
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        // Route-check assertions never embed caller text: the selector must
        // byte-match a closed owner condition, and the owner's own copy is
        // substituted into the template.
        let condition = if kind == WF_NATIVE_ASSET_ATTACHMENT_ASSERTION {
            if selected != "asset-attachment-owner-version" {
                return Err(invalid());
            }
            ASSET_ATTACHMENT_OWNER_VERSION_CONDITION
        } else if kind == WF_NATIVE_ROUTE_CHECK_ASSERTION {
            ROUTE_CHECK_CONDITIONS
                .iter()
                .copied()
                .find(|owner| *owner == selected)
                .ok_or_else(invalid)?
        } else if kind == WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION {
            if selected != "override-independent" {
                return Err(invalid());
            }
            OVERRIDE_INDEPENDENT_CONDITION
        } else {
            assertion_condition_by_identifier(selected).ok_or_else(invalid)?
        };
        if condition.trim().is_empty()
            || condition.chars().count() > 32768
            || condition.contains(';')
            || condition.contains("--")
            || condition.contains("/*")
            || condition.contains("*/")
        {
            return Err(invalid());
        }
        let sql = template.replace("%ASSERTION_CONDITION%", condition);
        let values = values[..values.len() - 1].to_vec();
        if sql.matches('?').count() != values.len() {
            return Err(invalid());
        }
        return Ok(WorkflowWave3Statement { sql, values });
    }
    // The zero-bind physical lock rides the wire with its single closed
    // selector value because the wire boundary requires at least one
    // value; the planner strips the selector and returns zero binds.
    // Any other selector, type or arity fails closed.
    if kind == WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK {
        if values.len() != 1
            || values.first().and_then(Value::as_str) != Some("asset-financial-physical")
        {
            return Err(invalid());
        }
        return Ok(WorkflowWave3Statement {
            sql: ASSET_FINANCIAL_PHYSICAL_LOCK_SQL.to_owned(),
            values: vec![],
        });
    }
    // Flow-advance: values[0] selects the per-kind UPDATE owned by
    // `flow_advance`; the four binds pass through unchanged. Unknown flow
    // kinds or wrong arity fail closed.
    if kind == crate::domain::flow_advance::FLOW_ADVANCE_KIND {
        if values.len() != 4 {
            return Err(invalid());
        }
        let flow_kind = values
            .first()
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        let sql = crate::domain::flow_advance::flow_advance_sql(flow_kind)
            .ok_or_else(invalid)?;
        if sql.matches('?').count() != 4 {
            return Err(invalid());
        }
        return Ok(WorkflowWave3Statement {
            sql: sql.to_owned(),
            values,
        });
    }
    if let Some(planned) = plan_fragment(kind, &values)? {
        return Ok(planned);
    }
    if let Some(planned) = plan_guard(kind, values.clone())? {
        return Ok(planned);
    }
    let (sql, expected) = statement(kind).ok_or_else(invalid)?;
    if values.len() > 64 || values.len() != expected {
        return Err(invalid());
    }
    if sql.matches('?').count() != expected {
        return Err(invalid());
    }
    Ok(WorkflowWave3Statement {
        sql: sql.to_owned(),
        values,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kinds_are_parameterized_and_placeholder_exact() {
        for kind in KINDS {
            let (sql, expected) = statement(kind).expect("statement");
            assert!(expected == 0 || sql.contains('?'));
            assert_eq!(sql.matches('?').count(), expected);
        }
    }

    #[test]
    fn planner_rejects_mismatch_and_unknown_kinds() {
        assert!(plan(COMMAND_RECEIPT, vec![json!(1)]).is_err());
        assert!(plan("unknown", vec![json!(1)]).is_err());
    }

    #[test]
    fn tech_provision_outbox_plans_the_retained_binds() {
        let planned = plan(
            WF_NATIVE_TECH_PROVISION_OUTBOX,
            vec![
                json!("provision:op-1"),
                json!("op-1"),
                json!(r#"{"id":"op-1","companyId":"co-1"}"#),
                json!(123),
                json!("provision:op-1"),
            ],
        )
        .expect("planned");
        assert_eq!(planned.sql.matches('?').count(), 5);
        assert_eq!(planned.values.len(), 5);
    }

    #[test]
    fn runtime_claim_skips_native_owned_rows_before_limit_and_picks_in_order() {
        let planned = plan(
            WF_NATIVE_RUNTIME_JOB_EFFECTS_20,
            vec![json!(1), json!(2), json!("token"), json!(3)],
        )
        .expect("planned");
        let owned = planned
            .sql
            .find("NOT erpx_native_outbox_owned(e)")
            .expect("owned filter");
        let limit = planned.sql.find("LIMIT 50").expect("candidate limit");
        assert!(owned < limit, "{}", planned.sql);
        assert!(
            planned
                .sql
                .contains("ORDER BY c.created_at,c.id LIMIT 1"),
            "{}",
            planned.sql
        );
        assert!(planned.sql.contains("e.dead_letter_at IS NULL"), "{}", planned.sql);
        assert_eq!(planned.sql.matches("NOT (e.event_type LIKE 'task.%'").count(), 2);
        assert!(planned.sql.contains("e.event_type = 'routine.run'"), "{}", planned.sql);
        assert!(planned.sql.contains("e.event_type NOT LIKE 'leave.policy.%'"), "{}", planned.sql);
        assert!(planned.sql.contains("e.event_type <> 'overtime.eligibility'"), "{}", planned.sql);
        assert!(planned.sql.contains("'pms.night.step'"), "{}", planned.sql);
        assert!(planned.sql.contains("'request.ai.prepare'"), "{}", planned.sql);
        assert!(planned.sql.contains("attempts=attempts+1"), "{}", planned.sql);
        assert_eq!(planned.sql.matches('?').count(), 4);
        assert_eq!(planned.values.len(), 4);
    }

    #[test]
    fn flow_advance_kind_plans_all_kinds_and_rejects_unknown() {
        use crate::domain::flow_advance::{flow_advance_sql, KINDS};
        assert_eq!(WF_FLOW_FLOWAFTEREFFECTS, "wf_flow_flowaftereffects");
        for flow_kind in KINDS {
            let planned = plan(
                WF_FLOW_FLOWAFTEREFFECTS,
                vec![json!(flow_kind), json!("key"), json!("co"), json!("id")],
            )
            .expect("flow kind must plan");
            assert_eq!(planned.sql, flow_advance_sql(flow_kind).expect("sql"));
            assert_eq!(planned.values.len(), 4);
            assert_eq!(planned.values[0], json!(flow_kind));
        }
        assert!(plan(
            WF_FLOW_FLOWAFTEREFFECTS,
            vec![json!("unknown"), json!("k"), json!("c"), json!("i")]
        )
        .is_err());
        assert!(plan(WF_FLOW_FLOWAFTEREFFECTS, vec![json!("expense")]).is_err());
    }

    fn frag(kind: &str, values: Vec<Value>) -> String {
        let planned = plan(kind, values).expect("fragment kind must plan");
        assert!(planned.values.is_empty(), "{kind} must return zero binds");
        planned.sql
    }

    #[test]
    fn fragment_kinds_render_byte_identical_fragments() {
        use crate::domain::read_fragments as fragments;
        for kind in FRAG_KINDS {
            assert!(supported(kind), "{kind}");
        }
        assert_eq!(frag(WF_NATIVE_FRAG_SELECT_HEAD, vec![json!(WF_NATIVE_FRAG_SELECT_HEAD)]), "SELECT ");
        assert_eq!(
            frag(WF_NATIVE_FRAG_FINANCE_SOURCE_REVISION, vec![json!(WF_NATIVE_FRAG_FINANCE_SOURCE_REVISION)]),
            fragments::FINANCE_SOURCE_REVISION
        );
        assert_eq!(frag(WF_NATIVE_FRAG_APPROVAL_INDEX, vec![json!(WF_NATIVE_FRAG_APPROVAL_INDEX)]), fragments::APPROVAL_INDEX);
        assert_eq!(
            frag(WF_NATIVE_FRAG_EXPENSE_POLICY_EXISTS, vec![json!(WF_NATIVE_FRAG_EXPENSE_POLICY_EXISTS)]),
            fragments::expense_policy_exists(fragments::APPROVAL_INDEX)
        );
        assert_eq!(
            frag(WF_NATIVE_FRAG_ORDER_FULFILLED_HEAD, vec![json!(WF_NATIVE_FRAG_ORDER_FULFILLED_HEAD)]),
            "WHEN d.state='fulfilled' AND EXISTS(SELECT 1 "
        );
        assert_eq!(
            frag(WF_NATIVE_FRAG_PAYROLL_PAYMENT_BATCH_HEAD, vec![json!(WF_NATIVE_FRAG_PAYROLL_PAYMENT_BATCH_HEAD)]),
            "(SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END "
        );
        assert_eq!(
            frag(WF_NATIVE_FRAG_PAYROLL_CANCELLATION_FROM, vec![json!(WF_NATIVE_FRAG_PAYROLL_CANCELLATION_FROM)]),
            fragments::PAYROLL_CANCELLATION_FLOW_ROUTES_FROM
        );
        assert_eq!(
            frag(WF_NATIVE_FRAG_PEOPLE_LIFECYCLE_FROM, vec![json!(WF_NATIVE_FRAG_PEOPLE_LIFECYCLE_FROM)]),
            fragments::PEOPLE_LIFECYCLE_COMMAND_RECEIPTS_FROM
        );
        for (selector, expected) in [
            ("approval_decisions", fragments::APPROVAL_DECISIONS),
            ("approval_instances", fragments::APPROVAL_INSTANCES),
            ("approval_steps", fragments::APPROVAL_STEPS),
            ("audit_events", fragments::AUDIT_EVENTS),
        ] {
            assert_eq!(frag(WF_NATIVE_FRAG_PROJECTION, vec![json!(selector)]), expected);
        }
        assert_eq!(
            frag(WF_NATIVE_FRAG_APPROVER_UNION, vec![json!("step")]),
            "SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))"
        );
        assert_eq!(
            frag(WF_NATIVE_FRAG_APPROVER_UNION, vec![json!("plain")]),
            "SELECT approver_user_id UNION SELECT value FROM erpx_json_each(COALESCE(approver_pool_json,'[]'))"
        );
        assert_eq!(
            frag(
                WF_NATIVE_FRAG_TABLE_EXISTS_GUARD,
                vec![json!("flow_routes"), json!("company_id=? AND kind=? AND record_id=? AND version=?)")]
            ),
            "EXISTS(SELECT 1 FROM flow_routes WHERE company_id=? AND kind=? AND record_id=? AND version=?)"
        );
        let union = frag(WF_NATIVE_FRAG_APPROVER_UNION, vec![json!("step")]);
        assert_eq!(
            frag(
                WF_NATIVE_FRAG_PARTICIPANT,
                vec![json!("leave"), json!("d"), json!("?"), json!(union.clone()), json!("")]
            ),
            "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='leave' AND ai.record_id=d.id AND ai.company_id=d.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,?,ai.company_id)))"
        );
        let role = frag(
            WF_NATIVE_FRAG_PARTICIPANT_ROLE_CHECK,
            vec![json!("FROM (SELECT \"id\" FROM assignments) aa"), json!("?")],
        );
        assert!(role.contains("WHERE aa.id=? AND iam_role_allows"), "{role}");
        assert_eq!(
            frag(
                WF_NATIVE_FRAG_PARTICIPANT,
                vec![json!("task"), json!("t"), json!("a.user_id"), json!(union), json!(role)]
            ),
            fragments::participant("task", "t", "a.user_id", &frag(WF_NATIVE_FRAG_APPROVER_UNION, vec![json!("step")]), &frag(WF_NATIVE_FRAG_PARTICIPANT_ROLE_CHECK, vec![json!("FROM (SELECT \"id\" FROM assignments) aa"), json!("?")]))
        );
    }

    #[test]
    fn fragment_kinds_fail_closed() {
        assert!(plan(WF_NATIVE_FRAG_SELECT_HEAD, vec![]).is_err());
        assert!(plan(WF_NATIVE_FRAG_SELECT_HEAD, vec![json!("nope")]).is_err());
        assert!(plan(WF_NATIVE_FRAG_PROJECTION, vec![json!("approval_users")]).is_err());
        assert!(plan(WF_NATIVE_FRAG_APPROVER_UNION, vec![json!("bogus")]).is_err());
        assert!(plan(
            WF_NATIVE_FRAG_TABLE_EXISTS_GUARD,
            vec![json!("flow_routes; DROP TABLE x"), json!("id=?")]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_FRAG_TABLE_EXISTS_GUARD,
            vec![json!("flow_routes"), json!("id=?; SELECT 1")]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_FRAG_PARTICIPANT,
            vec![json!("bogus"), json!("d"), json!("?"), json!("SELECT 1"), json!("")]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_FRAG_PARTICIPANT,
            vec![json!("leave"), json!("d;--"), json!("?"), json!("SELECT 1"), json!("")]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_FRAG_PARTICIPANT,
            vec![json!("leave"), json!("d"), json!("?; SELECT 1"), json!("SELECT 1"), json!("")]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_FRAG_PARTICIPANT_ROLE_CHECK,
            vec![json!("FROM t; SELECT 1"), json!("?")]
        )
        .is_err());
    }

    fn guard_condition(kind: &str, values: Vec<Value>) -> (String, Vec<Value>) {
        let planned = plan(kind, values).expect("guard kind must plan");
        let condition = planned
            .sql
            .strip_prefix("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (")
            .and_then(|rest| rest.strip_suffix(") THEN 1 ELSE 0 END)"))
            .expect("guard template shape");
        (condition.to_owned(), planned.values)
    }

    #[test]
    fn guard_kinds_render_byte_identical_conditions() {
        for kind in GUARD_KINDS {
            assert!(supported(kind), "{kind}");
        }
        let (condition, values) = guard_condition(
            WF_NATIVE_GUARD_LEGACY_ROUTE,
            vec![json!("key"), json!("legacy-route"), json!("id"), json!(1), json!("id2")],
        );
        assert_eq!(
            condition,
            "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='blocked') AND NOT EXISTS(SELECT 1 FROM approval_steps WHERE instance_id=?)"
        );
        assert_eq!(values, vec![json!("key"), json!("legacy-route"), json!("id"), json!(1), json!("id2")]);

        let (condition, values) = guard_condition(
            WF_NATIVE_GUARD_LEGACY_RECORD,
            vec![json!("key"), json!("legacy-record"), json!("expense"), json!("rec"), json!("co"), json!("pending_approval"), json!(3)],
        );
        assert_eq!(condition, "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND status=? AND version=?)");
        assert_eq!(values, vec![json!("key"), json!("legacy-record"), json!("rec"), json!("co"), json!("pending_approval"), json!(3)]);

        let pending = "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='pending' AND current_step=?) AND EXISTS(SELECT 1 FROM approval_steps WHERE id=? AND ";
        let (condition, values) = guard_condition(
            WF_NATIVE_GUARD_APPROVAL_VERSION,
            vec![json!("key"), json!("approval-version"), json!(true), json!("id"), json!(1), json!(0), json!("id2"), json!("user")],
        );
        assert_eq!(condition, format!("{pending}state='pending' AND approver_user_id<>?)"));
        assert_eq!(values, vec![json!("key"), json!("approval-version"), json!("id"), json!(1), json!(0), json!("id2"), json!("user")]);
        let (condition, _) = guard_condition(
            WF_NATIVE_GUARD_APPROVAL_VERSION,
            vec![json!("key"), json!("approval-version"), json!(false), json!("id"), json!(1), json!(0), json!("id2"), json!("user")],
        );
        assert_eq!(
            condition,
            format!("{pending}? IN (SELECT approver_user_id UNION SELECT value FROM erpx_json_each(COALESCE(approver_pool_json,'[]'))) AND state='pending')")
        );

        let (condition, values) = guard_condition(
            WF_NATIVE_GUARD_ROUTE_VERSION,
            vec![json!("key"), json!("route-version"), json!("expense"), json!("inst"), json!(5), json!(2), json!("rec"), json!("co"), json!(9), json!("pending_approval")],
        );
        assert_eq!(
            condition,
            "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='pending' AND current_step=?) AND EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status=?)"
        );
        assert_eq!(values.len(), 9);

        let (condition, values) = guard_condition(
            WF_NATIVE_GUARD_FLOW_ROUTE,
            vec![json!("key"), json!("flow-version-leave"), json!("co"), json!("leave"), json!("rec"), json!(7)],
        );
        assert_eq!(condition, "EXISTS(SELECT 1 FROM flow_routes WHERE company_id=? AND kind=? AND record_id=? AND version=?)");
        assert_eq!(values, vec![json!("key"), json!("flow-version-leave"), json!("co"), json!("leave"), json!("rec"), json!(7)]);

        let (condition, values) = guard_condition(
            WF_NATIVE_GUARD_FLOW_DEFAULTS,
            vec![json!("key"), json!("flow-defaults-version-leave"), json!("co"), json!(7)],
        );
        assert_eq!(condition, "(SELECT COALESCE(MAX(revision),0) FROM flow_defaults WHERE company_id=?)=?");
        assert_eq!(values.len(), 4);

        let (condition, values) = guard_condition(
            WF_NATIVE_GUARD_FLOW_DOCUMENT,
            vec![json!("key"), json!("flow-document-version"), json!("order"), json!("co"), json!("rec"), json!(7)],
        );
        assert_eq!(condition, "EXISTS(SELECT 1 FROM commerce_orders WHERE company_id=? AND id=? AND version=?)");
        assert_eq!(values, vec![json!("key"), json!("flow-document-version"), json!("co"), json!("rec"), json!(7)]);
    }

    #[test]
    fn guard_kinds_fail_closed() {
        assert!(plan(
            WF_NATIVE_GUARD_LEGACY_RECORD,
            vec![json!("k"), json!("s"), json!("bogus"), json!("r"), json!("c"), json!("pending_approval"), json!(1)]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_GUARD_LEGACY_RECORD,
            vec![json!("k"), json!("s"), json!("expense"), json!("r"), json!("c"), json!("bogus"), json!(1)]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_GUARD_APPROVAL_VERSION,
            vec![json!("k"), json!("s"), json!("yes"), json!("i"), json!(1), json!(0), json!("i2"), json!("u")]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_GUARD_ROUTE_VERSION,
            vec![json!("k"), json!("s"), json!("expense"), json!("i"), json!(1), json!(0), json!("r"), json!("c"), json!(1), json!("bogus")]
        )
        .is_err());
        assert!(plan(
            WF_NATIVE_GUARD_FLOW_DOCUMENT,
            vec![json!("k"), json!("s"), json!("bogus"), json!("c"), json!("r"), json!(1)]
        )
        .is_err());
        assert!(plan(WF_NATIVE_GUARD_FLOW_DEFAULTS, vec![json!("k"), json!("s")]).is_err());
    }

    #[test]
    fn assertions_3_kind_resolves_only_allowlisted_identifiers() {
        for identifier in ASSERTION_CONDITION_IDENTIFIERS {
            assert!(supported(WF_NATIVE_COMMAND_ASSERTIONS_3));
            let condition = assertion_condition_by_identifier(identifier)
                .expect("registered identifier must resolve");
            let binds = condition.matches('?').count();
            let mut values = vec![json!("command-1"), json!("step-0")];
            for index in 0..binds {
                values.push(json!(format!("bind-{index}")));
            }
            values.push(json!(*identifier));
            let planned = plan(WF_NATIVE_COMMAND_ASSERTIONS_3, values.clone())
                .expect("allowlisted identifier must be admitted");
            assert_eq!(
                planned.sql,
                format!(
                    "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
                )
            );
            assert_eq!(planned.values, values[..values.len() - 1]);
            assert_eq!(planned.sql.matches('?').count(), planned.values.len());
            let raw = {
                let mut raw = values.clone();
                *raw.last_mut().expect("selector") = json!(condition);
                raw
            };
            assert!(
                plan(WF_NATIVE_COMMAND_ASSERTIONS_3, raw).is_err(),
                "raw condition text must be rejected for {identifier}"
            );
        }
        let oversized = "é".repeat(32768);
        for unknown in [
            "",
            "unknown-identifier",
            "EXISTS(SELECT 1 FROM t WHERE a=?)",
            "SELECT 1; DELETE FROM approval_instances",
            "finance.finance_rd_guard_transit_open-period",
            "finance.finance_rd_guard_transit_loss_period ",
            "finance.finance_rd_transit_loss_period",
            oversized.as_str(),
        ] {
            let values = vec![json!("command-1"), json!("step-0"), json!(unknown)];
            assert!(
                plan(WF_NATIVE_COMMAND_ASSERTIONS_3, values).is_err(),
                "unknown selector must be rejected: {unknown:?}"
            );
        }
        let known = assertion_condition_by_identifier("override-independent")
            .expect("override-independent identifier");
        let binds = known.matches('?').count();
        let mut inexact = vec![json!("command-1"), json!("step-0")];
        for index in 0..binds - 1 {
            inexact.push(json!(format!("bind-{index}")));
        }
        inexact.push(json!("override-independent"));
        assert!(plan(WF_NATIVE_COMMAND_ASSERTIONS_3, inexact).is_err());
        let non_string = vec![json!("command-1"), json!("step-0"), Value::Null];
        assert!(plan(WF_NATIVE_COMMAND_ASSERTIONS_3, non_string).is_err());
    }

    #[test]
    fn company_bind_indices_find_tenant_positions() {
        assert_eq!(
            company_bind_indices("SELECT * FROM t WHERE company_id=? AND id=?"),
            vec![1]
        );
        assert_eq!(
            company_bind_indices("SELECT * FROM t WHERE id=? AND company_id = ? AND version=?"),
            vec![2]
        );
        assert_eq!(
            company_bind_indices("SELECT * FROM command_receipts WHERE authority_json::jsonb->>'companyId'=?"),
            vec![1]
        );
        assert_eq!(
            company_bind_indices("SELECT '?' , ? WHERE company_id=?"),
            vec![2]
        );
        assert_eq!(
            company_bind_indices("SELECT * FROM t WHERE \"company_id\"=? AND id=?"),
            vec![1]
        );
        assert_eq!(
            company_bind_indices(
                "SELECT * FROM command_receipts WHERE authority_json::jsonb->>'companyId' = ?"
            ),
            vec![1]
        );
        assert!(company_bind_indices("SELECT * FROM t WHERE id=?").is_empty());
    }

    #[test]
    fn assertion_statement_wraps_server_owned_conditions_only() {
        let planned = assertion_statement(
            "command-1",
            "step-0",
            "EXISTS(SELECT 1 FROM t WHERE a=?)",
            vec![json!("bind-0")],
        )
        .expect("server-owned condition must wrap");
        assert_eq!(
            planned.sql,
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (EXISTS(SELECT 1 FROM t WHERE a=?)) THEN 1 ELSE 0 END)"
        );
        assert_eq!(planned.values, vec![json!("command-1"), json!("step-0"), json!("bind-0")]);
        assert!(assertion_statement("k", "s", "", vec![]).is_err());
        assert!(assertion_statement("k", "s", "SELECT 1; SELECT 2", vec![]).is_err());
        assert!(assertion_statement("k", "s", "x--y", vec![]).is_err());
        assert!(
            assertion_statement("k", "s", "EXISTS(SELECT 1 FROM t WHERE a=?)", vec![]).is_err()
        );
    }

    /// Route-check assertions are closed to the four byte-exact producer
    /// conditions (lengths captured from the retired TypeScript renderings);
    /// the planner renders from its own copy, trims the selector from the
    /// binds, and rejects unknown or placeholder-inexact selectors.
    #[test]
    fn route_check_assertion_kind_is_closed_and_byte_exact() {
        let expected_lengths = [88usize, 407, 377, 81];
        assert_eq!(ROUTE_CHECK_CONDITIONS.len(), expected_lengths.len());
        assert!(supported(WF_NATIVE_ROUTE_CHECK_ASSERTION));
        for (condition, len) in ROUTE_CHECK_CONDITIONS.iter().zip(expected_lengths) {
            assert_eq!(condition.len(), len, "route-check condition length");
            let binds = condition.matches('?').count();
            let mut values = vec![json!("command-1"), json!("route-snapshot-0")];
            for index in 0..binds {
                values.push(json!(format!("bind-{index}")));
            }
            values.push(json!(*condition));
            let planned = plan(WF_NATIVE_ROUTE_CHECK_ASSERTION, values.clone())
                .expect("closed route-check condition must be admitted");
            assert_eq!(
                planned.sql,
                format!(
                    "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
                )
            );
            assert_eq!(planned.values, values[..values.len() - 1]);
            assert_eq!(planned.sql.matches('?').count(), planned.values.len());
        }
        for unknown in [
            "EXISTS(SELECT 1 FROM hr_people WHERE user_id=?)",
            "EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=?)",
            "SELECT 1; DELETE FROM approval_instances",
            "",
        ] {
            let values = vec![
                json!("command-1"),
                json!("route-snapshot-0"),
                json!("bind-0"),
                json!("bind-1"),
                json!("bind-2"),
                json!(unknown),
            ];
            assert!(
                plan(WF_NATIVE_ROUTE_CHECK_ASSERTION, values).is_err(),
                "unknown route-check selector must be rejected: {unknown}"
            );
        }
        // Placeholder-inexact binds for a known condition are rejected.
        let known = ROUTE_CHECK_CONDITIONS[3];
        let inexact = vec![
            json!("command-1"),
            json!("route-snapshot-0"),
            json!("only-one-bind"),
            json!(known),
        ];
        assert!(plan(WF_NATIVE_ROUTE_CHECK_ASSERTION, inexact).is_err());
        // Non-string selector (the retired authority-snapshot check shape)
        // fails closed.
        let non_string = vec![
            json!("command-1"),
            json!("route-snapshot-0"),
            json!(Value::Null),
        ];
        assert!(plan(WF_NATIVE_ROUTE_CHECK_ASSERTION, non_string).is_err());
    }

    /// Fam4 read, held and clear kinds stay byte-exact to the retired JSON
    /// contract values under the named SQL consts; held kinds admit zero
    /// binds and nothing else, and wrong bind counts fail closed.
    #[test]
    fn fam4_read_held_and_clear_kinds_are_byte_exact() {
        let reads: &[(&str, &str, usize)] = &[
            (
                WF_NATIVE_READ_APPROVAL_STEP_BY_ORDINAL,
                APPROVAL_STEP_BY_ORDINAL_SQL,
                2,
            ),
            (
                WF_NATIVE_READ_APPROVAL_STEP_APPROVER_BY_ORDINAL,
                APPROVAL_STEP_APPROVER_BY_ORDINAL_SQL,
                2,
            ),
            (
                WF_NATIVE_READ_COMMAND_RECEIPT_RECORD_ID,
                COMMAND_RECEIPT_RECORD_ID_SQL,
                1,
            ),
            (
                WF_NATIVE_READ_COMMAND_RECEIPT_RESULT_BY_OPERATION,
                COMMAND_RECEIPT_RESULT_BY_OPERATION_SQL,
                2,
            ),
            (
                WF_NATIVE_READ_COMMAND_RECEIPT_OPERATION,
                COMMAND_RECEIPT_OPERATION_SQL,
                1,
            ),
        ];
        for (kind, sql, binds) in reads {
            assert_eq!(statement(kind), Some((*sql, *binds)), "{kind}");
            assert!(supported(kind));
            let values: Vec<Value> = (0..*binds).map(|index| json!(format!("bind-{index}"))).collect();
            assert_eq!(plan(kind, values.clone()).expect("planned").sql, *sql);
            assert!(plan(kind, values[..values.len() - 1].to_vec()).is_err(), "{kind} short binds");
            assert!(plan(kind, vec![]).is_err(), "{kind} empty binds");
        }
        assert_eq!(
            statement(WF_NATIVE_APPROVAL_STEPS_BY_INSTANCE),
            Some((APPROVAL_STEPS_BY_INSTANCE_SQL, 1))
        );
        for (kind, sql) in [
            (WF_NATIVE_LOCK_WORK_SETTLEMENT_SOURCES, WORK_SETTLEMENT_READ_LOCK_SQL),
            (WF_NATIVE_LOCK_WORK_TASK_SOURCES, WORK_TASK_SOURCE_LOCK_SQL),
        ] {
            assert_eq!(statement(kind), Some((sql, 0)), "{kind}");
            assert!(supported(kind));
            let planned = plan(kind, vec![]).expect("zero-bind held kind must plan");
            assert_eq!(planned.sql, sql);
            assert!(planned.values.is_empty());
            assert!(plan(kind, vec![json!("bind-0")]).is_err(), "{kind} extra bind");
        }
        assert_eq!(
            statement(WF_NATIVE_COMMAND_ASSERTION_CLEAR),
            Some((COMMAND_ASSERTION_CLEAR_SQL, 1))
        );
        assert_eq!(
            plan(WF_NATIVE_COMMAND_ASSERTION_CLEAR, vec![json!("command-1")])
                .expect("clear planned")
                .sql,
            COMMAND_ASSERTION_CLEAR_SQL
        );
        assert!(plan(WF_NATIVE_COMMAND_ASSERTION_CLEAR, vec![]).is_err());
        assert!(plan(WF_NATIVE_COMMAND_ASSERTION_CLEAR, vec![json!(1), json!(2)]).is_err());
    }

    /// The override-independent assertion kind is closed: the trailing
    /// selector must byte-match the step name and the planner substitutes
    /// its own condition copy, trimming the selector from the binds.
    #[test]
    fn override_independent_assertion_kind_is_closed_and_byte_exact() {
        assert_eq!(OVERRIDE_INDEPENDENT_CONDITION.len(), 234);
        assert_eq!(OVERRIDE_INDEPENDENT_CONDITION.matches('?').count(), 11);
        assert!(supported(WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION));
        let mut values = vec![json!("command-1"), json!("override-independent")];
        for index in 0..11 {
            values.push(json!(format!("bind-{index}")));
        }
        values.push(json!("override-independent"));
        let planned = plan(WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION, values.clone())
            .expect("closed override-independent condition must be admitted");
        assert_eq!(
            planned.sql,
            format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({OVERRIDE_INDEPENDENT_CONDITION}) THEN 1 ELSE 0 END)"
            )
        );
        assert_eq!(planned.values, values[..values.len() - 1]);
        assert_eq!(planned.sql.matches('?').count(), planned.values.len());
        for unknown in ["overrideIndependent", "", "OVERRIDE-INDEPENDENT"] {
            let mut bad = values.clone();
            *bad.last_mut().expect("selector") = json!(unknown);
            assert!(
                plan(WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION, bad).is_err(),
                "unknown selector must be rejected: {unknown}"
            );
        }
        let mut short = values.clone();
        short.remove(2);
        assert!(plan(WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION, short).is_err());
        let non_string = {
            let mut v = values.clone();
            *v.last_mut().expect("selector") = Value::Null;
            v
        };
        assert!(plan(WF_NATIVE_OVERRIDE_INDEPENDENT_ASSERTION, non_string).is_err());
    }

    /// The asset attachment guard, version step and Finance physical lock
    /// kinds are closed: the guard selector must byte-match the owner token
    /// and the planner substitutes its own condition copy, the step plans
    /// with exactly three binds, and the lock plans zero binds from its
    /// single selector value. All three texts stay byte-identical to the
    /// retired JSON contract values.
    #[test]
    fn asset_attachment_and_lock_kinds_are_closed_and_byte_exact() {
        assert_eq!(
            ASSET_ATTACHMENT_OWNER_VERSION_CONDITION,
            "EXISTS(SELECT 1 FROM operational_assets WHERE id=? AND company_id=? AND version=?)"
        );
        assert_eq!(ASSET_ATTACHMENT_OWNER_VERSION_CONDITION.matches('?').count(), 3);
        assert_eq!(
            ASSET_ATTACHMENT_VERSION_STEP_SQL,
            "UPDATE operational_assets SET version=version+1,updated_at=? WHERE id=? AND version=?"
        );
        assert_eq!(
            ASSET_FINANCIAL_PHYSICAL_LOCK_SQL,
            "LOCK TABLE operational_assets,operational_asset_events,operational_asset_finance_links,maintenance_work_orders IN SHARE MODE"
        );
        for kind in [
            WF_NATIVE_ASSET_ATTACHMENT_ASSERTION,
            WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP,
            WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK,
        ] {
            assert!(supported(kind), "{kind}");
        }
        assert_eq!(
            statement(WF_NATIVE_ASSET_ATTACHMENT_ASSERTION),
            Some((
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (%ASSERTION_CONDITION%) THEN 1 ELSE 0 END)",
                2
            ))
        );
        assert_eq!(
            statement(WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP),
            Some((ASSET_ATTACHMENT_VERSION_STEP_SQL, 3))
        );
        assert_eq!(
            statement(WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK),
            Some((ASSET_FINANCIAL_PHYSICAL_LOCK_SQL, 0))
        );
        let guard_values = vec![
            json!("command-1"),
            json!("attachment-owner-0"),
            json!("target-1"),
            json!("company-1"),
            json!(7),
            json!("asset-attachment-owner-version"),
        ];
        let planned = plan(WF_NATIVE_ASSET_ATTACHMENT_ASSERTION, guard_values.clone())
            .expect("closed asset attachment guard must be admitted");
        assert_eq!(
            planned.sql,
            format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({ASSET_ATTACHMENT_OWNER_VERSION_CONDITION}) THEN 1 ELSE 0 END)"
            )
        );
        assert_eq!(planned.values, guard_values[..guard_values.len() - 1]);
        assert_eq!(planned.sql.matches('?').count(), 5);
        for unknown in [
            "assetAttachmentOwnerVersion",
            "",
            "ASSET-ATTACHMENT-OWNER-VERSION",
            ASSET_ATTACHMENT_OWNER_VERSION_CONDITION,
        ] {
            let mut bad = guard_values.clone();
            *bad.last_mut().expect("selector") = json!(unknown);
            assert!(
                plan(WF_NATIVE_ASSET_ATTACHMENT_ASSERTION, bad).is_err(),
                "unknown asset guard selector must be rejected: {unknown}"
            );
        }
        let mut short = guard_values.clone();
        short.remove(4);
        assert!(plan(WF_NATIVE_ASSET_ATTACHMENT_ASSERTION, short).is_err());
        let mut long = guard_values.clone();
        long.insert(5, json!("extra-bind"));
        assert!(plan(WF_NATIVE_ASSET_ATTACHMENT_ASSERTION, long).is_err());
        let non_string = {
            let mut v = guard_values.clone();
            *v.last_mut().expect("selector") = Value::Null;
            v
        };
        assert!(plan(WF_NATIVE_ASSET_ATTACHMENT_ASSERTION, non_string).is_err());
        let step_values = vec![json!(11), json!("target-1"), json!(7)];
        let planned_step = plan(WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP, step_values.clone())
            .expect("asset version step must plan");
        assert_eq!(planned_step.sql, ASSET_ATTACHMENT_VERSION_STEP_SQL);
        assert_eq!(planned_step.values, step_values);
        assert!(plan(WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP, vec![]).is_err());
        assert!(
            plan(WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP, vec![json!(11), json!("target-1")]).is_err()
        );
        assert!(
            plan(
                WF_NATIVE_ASSET_ATTACHMENT_VERSION_STEP,
                vec![json!(11), json!("target-1"), json!(7), json!(8)]
            )
            .is_err()
        );
        let planned_lock = plan(
            WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK,
            vec![json!("asset-financial-physical")],
        )
        .expect("asset financial lock selector must plan");
        assert_eq!(planned_lock.sql, ASSET_FINANCIAL_PHYSICAL_LOCK_SQL);
        assert!(planned_lock.values.is_empty());
        assert!(plan(WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK, vec![]).is_err());
        for bad in [
            vec![json!("assetFinancialPhysical")],
            vec![json!("")],
            vec![json!(1)],
            vec![json!("asset-financial-physical"), json!("extra")],
        ] {
            assert!(
                plan(WF_NATIVE_ASSET_FINANCIAL_PHYSICAL_LOCK, bad).is_err(),
                "asset financial lock must reject wrong selector or arity"
            );
        }
        assert!(!supported("wf_native_asset_attachment_unknown"));
        assert!(plan("wf_native_asset_attachment_unknown", vec![json!(1)]).is_err());
    }

    /// Owner-local Work UI read kinds stay fixed, SELECT-only and on the
    /// Workflow-owned approval tables; no caller SQL or write verb is admitted.
    #[test]
    fn work_ui_read_kinds_are_fixed_owner_local_selects() {
        for kind in [
            WF_NATIVE_WORK_UI_APPROVAL_QUEUE,
            WF_NATIVE_WORK_UI_BETA_APPROVAL,
        ] {
            let (sql, expected) = statement(kind).expect("registered owner read kind");
            assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
            assert_eq!(expected, 2);
            assert_eq!(sql.matches('?').count(), expected);
            assert!(sql.contains("approval_instances"), "read must stay owner-local: {sql}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
                assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
            }
            assert!(supported(kind));
            assert!(plan(kind, vec![json!("company"), json!(0)]).is_ok());
            assert!(plan(kind, vec![json!("company")]).is_err());
        }
        assert!(!supported("wf_native_work_ui_unknown"));
    }

    /// The owner-local leave evidence decision read stays fixed, SELECT-only
    /// and on Workflow-owned approval tables; the bridge carries no receipt or
    /// assertion semantics and the planner never accepts caller SQL or writes.
    #[test]
    fn leave_evidence_read_kind_is_fixed_owner_local_select() {
        let (sql, expected) = statement(WF_NATIVE_LEAVE_EVIDENCE_DECISION)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 3);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(
            sql.contains("approval_instances") && sql.contains("approval_decisions"),
            "read must stay owner-local: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_LEAVE_EVIDENCE_DECISION));
        assert!(
            plan(
                WF_NATIVE_LEAVE_EVIDENCE_DECISION,
                vec![json!("company"), json!("leave-1"), json!("user-1")]
            )
            .is_ok()
        );
        assert!(plan(WF_NATIVE_LEAVE_EVIDENCE_DECISION, vec![json!("company")]).is_err());
    }

    /// The owner-local spending settings history read stays fixed, SELECT-only
    /// and on the Workflow-owned audit ledger; the bridge carries no receipt or
    /// assertion semantics and the planner never accepts caller SQL or writes.
    #[test]
    fn spending_settings_history_read_kind_is_fixed_owner_local_select() {
        let (sql, expected) = statement(WF_NATIVE_SPENDING_SETTINGS_HISTORY)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 2);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(sql.contains("audit_events"), "read must stay owner-local: {sql}");
        assert!(
            sql.contains("spending.template.save") && sql.contains("authority_json"),
            "read must keep the exact owner predicate: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_SPENDING_SETTINGS_HISTORY));
        assert!(
            plan(
                WF_NATIVE_SPENDING_SETTINGS_HISTORY,
                vec![json!("company"), json!("company")]
            )
            .is_ok()
        );
        assert!(plan(WF_NATIVE_SPENDING_SETTINGS_HISTORY, vec![json!("company")]).is_err());
    }

    /// The owner-local staff task alert approver read stays fixed, SELECT-only
    /// and on the Workflow-owned approval tables; the bridge carries no receipt
    /// or assertion semantics and the planner never accepts caller SQL or writes.
    #[test]
    fn staff_task_alert_approvers_read_kind_is_fixed_owner_local_select() {
        let (sql, expected) = statement(WF_NATIVE_STAFF_TASK_ALERT_APPROVERS)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 2);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(
            sql.contains("approval_instances") && sql.contains("approval_steps"),
            "read must stay owner-local: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_STAFF_TASK_ALERT_APPROVERS));
        assert!(
            plan(
                WF_NATIVE_STAFF_TASK_ALERT_APPROVERS,
                vec![json!("company"), json!("task-1")]
            )
            .is_ok()
        );
        assert!(plan(WF_NATIVE_STAFF_TASK_ALERT_APPROVERS, vec![json!("company")]).is_err());
    }

    /// The owner-local department approval queue read stays fixed, SELECT-only
    /// and on the Workflow-owned approval tables; the bridge carries no receipt
    /// or assertion semantics and the planner never accepts caller SQL or writes.
    #[test]
    fn department_approval_queue_read_kind_is_fixed_owner_local_select() {
        let (sql, expected) = statement(WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 1);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(
            sql.contains("approval_instances") && sql.contains("approval_steps"),
            "read must stay owner-local: {sql}"
        );
        assert!(
            sql.contains("stage='department_approval'"),
            "read must keep the exact owner predicate: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE));
        assert!(
            plan(WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE, vec![json!("company")]).is_ok()
        );
        assert!(plan(WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE, vec![]).is_err());
    }

    /// The owner-local work report facts reads stay fixed, SELECT-only and on
    /// the Workflow-owned approval tables; the bridge carries no receipt or
    /// assertion semantics and the planner never accepts caller SQL or writes.
    #[test]
    fn work_report_facts_read_kinds_are_fixed_owner_local_selects() {
        for (kind, company_predicate) in [
            (WF_NATIVE_WORK_REPORT_DECISIONS, "i.company_id=?"),
            (WF_NATIVE_WORK_REPORT_SAVED_ROUTES, "i.company_id=?"),
        ] {
            let (sql, expected) = statement(kind).expect("registered owner read kind");
            assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
            assert_eq!(expected, 2);
            assert_eq!(sql.matches('?').count(), expected);
            assert!(
                sql.contains("approval_instances") && sql.contains("approval_steps"),
                "read must stay owner-local: {sql}"
            );
            assert!(sql.contains(company_predicate), "read must stay company-scoped: {sql}");
            assert!(
                sql.contains("jsonb_array_elements_text(?::jsonb)"),
                "read must keep the exact cohort bind: {sql}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
                assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
            }
            assert!(supported(kind));
            assert!(
                plan(kind, vec![json!("company"), json!("[\"record-1\"]")]).is_ok()
            );
            assert!(plan(kind, vec![json!("company")]).is_err());
        }
    }

    /// The owner-local approval administration queue read stays fixed,
    /// SELECT-only and company-scoped on the Workflow-owned approval tables;
    /// the bridge carries no receipt or assertion semantics and the planner
    /// never accepts caller SQL or writes. Null record/record-kind binds keep
    /// the original unfiltered pending/blocked queue behavior.
    #[test]
    fn approval_administration_queue_read_kind_is_fixed_company_scoped_select() {
        let (sql, expected) = statement(WF_NATIVE_APPROVAL_ADMINISTRATION_QUEUE)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 4);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(sql.contains("approval_instances"), "read must stay owner-local: {sql}");
        assert!(sql.contains("company_id=?"), "read must stay company-scoped: {sql}");
        assert!(
            sql.contains("?::text IS NULL OR (record_type=? AND record_id=?)"),
            "read must keep the exact owner predicate: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_APPROVAL_ADMINISTRATION_QUEUE));
        assert!(
            plan(
                WF_NATIVE_APPROVAL_ADMINISTRATION_QUEUE,
                vec![json!("company"), Value::Null, Value::Null, Value::Null]
            )
            .is_ok()
        );
        assert!(
            plan(
                WF_NATIVE_APPROVAL_ADMINISTRATION_QUEUE,
                vec![json!("company"), json!("expense-1"), json!("expense"), json!("expense-1")]
            )
            .is_ok()
        );
        assert!(
            plan(WF_NATIVE_APPROVAL_ADMINISTRATION_QUEUE, vec![json!("company")]).is_err()
        );
    }

    /// The owner-local legal decision history read stays fixed, SELECT-only and
    /// company-scoped on the Workflow-owned approval tables; the bridge carries
    /// no receipt or assertion semantics and the planner never accepts caller
    /// SQL or writes.
    #[test]
    fn legal_decision_history_read_kind_is_fixed_company_scoped_select() {
        let (sql, expected) = statement(WF_NATIVE_LEGAL_DECISION_HISTORY)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 2);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(
            sql.contains("approval_decisions") && sql.contains("approval_instances"),
            "read must stay owner-local: {sql}"
        );
        assert!(sql.contains("i.company_id=?"), "read must stay company-scoped: {sql}");
        assert!(
            sql.contains("i.record_type='legal'") && sql.contains("ORDER BY d.insertion_order"),
            "read must keep the exact owner predicate and order: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_LEGAL_DECISION_HISTORY));
        assert!(
            plan(
                WF_NATIVE_LEGAL_DECISION_HISTORY,
                vec![json!("legal-1"), json!("company")]
            )
            .is_ok()
        );
        assert!(plan(WF_NATIVE_LEGAL_DECISION_HISTORY, vec![json!("legal-1")]).is_err());
    }

    /// The owner-local flow definitions instance read stays fixed, SELECT-only
    /// and company-scoped on the Workflow-owned approval tables; the bridge
    /// carries no receipt or assertion semantics and the planner never accepts
    /// caller SQL or writes.
    #[test]
    fn flow_definitions_instance_read_kind_is_fixed_company_scoped_select() {
        let (sql, expected) = statement(WF_NATIVE_FLOW_DEFINITIONS_INSTANCE)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 3);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(sql.contains("approval_instances"), "read must stay owner-local: {sql}");
        assert!(sql.contains("company_id=?"), "read must stay company-scoped: {sql}");
        assert!(
            sql.contains("record_type=? AND record_id=?")
                && sql.contains("ORDER BY insertion_order DESC LIMIT 1"),
            "read must keep the exact owner predicate and order: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_FLOW_DEFINITIONS_INSTANCE));
        assert!(
            plan(
                WF_NATIVE_FLOW_DEFINITIONS_INSTANCE,
                vec![json!("company"), json!("expense"), json!("record-1")]
            )
            .is_ok()
        );
        assert!(plan(WF_NATIVE_FLOW_DEFINITIONS_INSTANCE, vec![json!("company")]).is_err());
    }

    /// The owner-local approval-instance point reads and the shared approval-step
    /// list stay byte-identical to the retired TypeScript literals, SELECT-only
    /// and company-scoped where the caller supplies a Company.
    #[test]
    fn approval_point_read_kinds_are_fixed_company_scoped_selects() {
        for (kind, sql, binds) in [
            (
                WF_NATIVE_APPROVAL_INSTANCE_CURRENT,
                "SELECT * FROM approval_instances WHERE record_type=? AND record_id=? AND company_id=? ORDER BY insertion_order DESC LIMIT 1",
                3,
            ),
            (
                WF_NATIVE_APPROVAL_INSTANCE_BY_ID,
                "SELECT * FROM approval_instances WHERE id=? AND company_id=?",
                2,
            ),
            (
                WF_NATIVE_APPROVAL_STEPS_BY_INSTANCE,
                "SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal",
                1,
            ),
        ] {
            let (registered, expected) = statement(kind).expect("registered owner read kind");
            assert_eq!(registered, sql);
            assert_eq!(expected, binds);
            assert!(registered.starts_with("SELECT "), "read must be SELECT-only: {registered}");
            assert_eq!(registered.matches('?').count(), expected);
            assert!(supported(kind));
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
                assert!(!registered.contains(forbidden), "read must not mutate: {forbidden}");
            }
            assert!(plan(kind, vec![json!("value"); expected]).is_ok());
            assert!(plan(kind, vec![json!("value"); expected - 1]).is_err());
        }
    }

    /// The company-scoped flow-routes reads stay byte-identical to the retired
    /// TypeScript literals, SELECT-only and fixed to their exact bind counts.
    #[test]
    fn flow_routes_read_kinds_are_fixed_company_scoped_select() {
        let (sql, expected) = statement(WF_NATIVE_FLOW_ROUTES_BY_COMPANY)
            .expect("registered owner read kind");
        assert_eq!(sql, "SELECT * FROM flow_routes WHERE company_id=?");
        assert_eq!(expected, 1);
        assert_eq!(sql.matches('?').count(), expected);

        let (by_id_sql, by_id_expected) = statement(WF_NATIVE_FLOW_ROUTES_BY_COMPANY_KIND_RECORD)
            .expect("registered owner read kind");
        assert_eq!(
            by_id_sql,
            "SELECT * FROM flow_routes WHERE company_id=? AND kind=? AND record_id=?"
        );
        assert_eq!(by_id_expected, 3);
        assert_eq!(by_id_sql.matches('?').count(), by_id_expected);

        for sql in [sql, by_id_sql] {
            assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
            assert!(sql.contains("FROM flow_routes"), "read must stay owner-local: {sql}");
            assert!(sql.contains("company_id=?"), "read must stay company-scoped: {sql}");
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE", "LOCK TABLE"] {
                assert!(!sql.contains(forbidden), "read must not mutate or lock: {forbidden}");
            }
        }

        assert!(supported(WF_NATIVE_FLOW_ROUTES_BY_COMPANY));
        assert!(supported(WF_NATIVE_FLOW_ROUTES_BY_COMPANY_KIND_RECORD));
        assert!(
            plan(WF_NATIVE_FLOW_ROUTES_BY_COMPANY, vec![json!("company")]).is_ok()
        );
        assert!(plan(WF_NATIVE_FLOW_ROUTES_BY_COMPANY, vec![]).is_err());
        assert!(plan(WF_NATIVE_FLOW_ROUTES_BY_COMPANY, vec![json!("company"), json!("expense")]).is_err());
        assert!(
            plan(
                WF_NATIVE_FLOW_ROUTES_BY_COMPANY_KIND_RECORD,
                vec![json!("company"), json!("expense"), json!("record-1")]
            )
            .is_ok()
        );
        assert!(
            plan(
                WF_NATIVE_FLOW_ROUTES_BY_COMPANY_KIND_RECORD,
                vec![json!("company"), json!("expense")]
            )
            .is_err()
        );
    }

    /// The company-scoped flow-defaults and route-steps reads stay byte-identical
    /// to the retired TypeScript literals, SELECT-only and fixed to their exact
    /// bind counts.
    #[test]
    fn flow_defaults_and_route_steps_read_kinds_are_fixed_company_scoped_select() {
        let cases = [
            (
                WF_NATIVE_FLOW_DEFAULTS_BY_COMPANY,
                "SELECT * FROM flow_defaults WHERE company_id=? ORDER BY CASE WHEN department_id IS NOT NULL THEN 3 WHEN branch_id IS NOT NULL THEN 2 ELSE 1 END DESC,revision DESC",
                1,
                vec![json!("company")],
            ),
            (
                WF_NATIVE_FLOW_DEFAULTS_REVISION,
                "SELECT COALESCE(MAX(revision),0) revision FROM flow_defaults WHERE company_id=?",
                1,
                vec![json!("company")],
            ),
            (
                WF_NATIVE_FLOW_DEFAULTS_BY_KIND_REVISION,
                "SELECT revision,step_key,primary_user_id FROM flow_defaults WHERE company_id=? AND kind=? AND (branch_id IS NULL OR branch_id=?) AND (department_id IS NULL OR department_id=?) AND revision<=? ORDER BY CASE WHEN department_id IS NOT NULL THEN 3 WHEN branch_id IS NOT NULL THEN 2 ELSE 1 END DESC,revision DESC",
                5,
                vec![json!("company"), json!("expense"), Value::Null, Value::Null, json!(7)],
            ),
            (
                WF_NATIVE_FLOW_ROUTES_STEPS_JSON,
                "SELECT steps_json FROM flow_routes WHERE company_id=? AND kind=? AND record_id=?",
                3,
                vec![json!("company"), json!("expense"), json!("record-1")],
            ),
        ];
        for (kind, sql, expected, values) in cases {
            let (planned_sql, planned_expected) =
                statement(kind).expect("registered owner read kind");
            assert_eq!(planned_sql, sql, "SQL must stay byte-identical for {kind}");
            assert_eq!(planned_expected, expected, "bind count must stay fixed for {kind}");
            assert_eq!(planned_sql.matches('?').count(), expected);
            assert!(planned_sql.starts_with("SELECT "), "read must be SELECT-only: {planned_sql}");
            assert!(planned_sql.contains("company_id=?"), "read must stay company-scoped: {planned_sql}");
            assert!(
                planned_sql.contains("flow_defaults") || planned_sql.contains("flow_routes"),
                "read must stay owner-local: {planned_sql}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE", "LOCK TABLE"] {
                assert!(!planned_sql.contains(forbidden), "read must not mutate or lock: {forbidden}");
            }
            assert!(supported(kind));
            assert!(plan(kind, values).is_ok(), "valid binds must plan for {kind}");
            assert!(
                plan(kind, vec![json!("company")]).is_err() || expected == 1,
                "under-bound read must fail for {kind}"
            );
        }
        assert!(plan(WF_NATIVE_FLOW_DEFAULTS_BY_COMPANY, vec![]).is_err());
        assert!(plan(WF_NATIVE_FLOW_DEFAULTS_REVISION, vec![]).is_err());
        assert!(plan(WF_NATIVE_FLOW_DEFAULTS_REVISION, vec![json!("company"), json!("x")]).is_err());
        assert!(plan(WF_NATIVE_FLOW_DEFAULTS_BY_KIND_REVISION, vec![json!("company")]).is_err());
        assert!(plan(WF_NATIVE_FLOW_ROUTES_STEPS_JSON, vec![json!("company"), json!("expense")]).is_err());
    }

    /// The owner-local finance sales-invoice completion receipt read stays
    /// fixed, SELECT-only and company-scoped on the Workflow-owned command
    /// ledger; the bridge carries no receipt or assertion semantics and the
    /// planner never accepts caller SQL or writes.
    #[test]
    fn finance_sales_completion_read_kind_is_fixed_company_scoped_select() {
        let (sql, expected) = statement(WF_NATIVE_FINANCE_SALES_COMPLETION)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 2);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(sql.contains("command_receipts"), "read must stay owner-local: {sql}");
        assert!(
            sql.contains("authority_json::jsonb->>'companyId'=?"),
            "read must stay company-scoped: {sql}"
        );
        assert!(
            sql.contains("record_id=?")
                && sql.contains("operation='finance.sales-invoice.prepare'")
                && sql.contains("ORDER BY created_at DESC LIMIT 1"),
            "read must keep the exact owner predicate and order: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_FINANCE_SALES_COMPLETION));
        assert!(
            plan(
                WF_NATIVE_FINANCE_SALES_COMPLETION,
                vec![json!("invoice-1"), json!("company")]
            )
            .is_ok()
        );
        assert!(
            plan(WF_NATIVE_FINANCE_SALES_COMPLETION, vec![json!("invoice-1")]).is_err()
        );
    }

    /// The owner-local finance AI source revision read stays fixed, SELECT-only
    /// and company-scoped on the Workflow-owned command ledger; the bridge
    /// carries no receipt or assertion semantics and the planner never accepts
    /// caller SQL or writes. The exact owner operation-kind predicate is kept.
    #[test]
    fn finance_source_revision_read_kind_is_fixed_company_scoped_select() {
        let (sql, expected) = statement(WF_NATIVE_FINANCE_SOURCE_REVISION)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 1);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(sql.contains("command_receipts"), "read must stay owner-local: {sql}");
        assert!(
            sql.contains("authority_json::jsonb->>'companyId'=?"),
            "read must stay company-scoped: {sql}"
        );
        assert!(
            sql.contains("operation LIKE 'finance.%'")
                && sql.contains("operation LIKE 'people.payroll.%'")
                && sql.contains("operation NOT LIKE 'finance.ai.%'")
                && sql.contains("operation NOT LIKE 'expense.ai.%'"),
            "read must keep the exact owner operation-kind predicate: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_FINANCE_SOURCE_REVISION));
        assert!(plan(WF_NATIVE_FINANCE_SOURCE_REVISION, vec![json!("company")]).is_ok());
        assert!(plan(WF_NATIVE_FINANCE_SOURCE_REVISION, vec![]).is_err());
    }

    /// The owner-local project worker command evidence image read stays fixed,
    /// SELECT-only and company-scoped on the Workflow-owned command ledger; the
    /// bridge carries no receipt or assertion semantics and the planner never
    /// accepts caller SQL or writes. The exact three-source owner image and six
    /// positional binds are kept; cross-owner assertion fragments stay in the
    /// TypeScript public projection.
    #[test]
    fn project_worker_command_evidence_read_kind_is_fixed_company_scoped_select() {
        let (sql, expected) = statement(WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 6);
        assert_eq!(sql.matches('?').count(), expected);
        assert!(sql.contains("jsonb_build_object"), "read must keep the exact owner image: {sql}");
        for source in ["command_receipts", "audit_events", "outbox_events"] {
            assert!(sql.contains(source), "read must stay owner-local: {source}");
        }
        assert_eq!(
            sql.matches("authority_json::jsonb->>'companyId'=?").count(),
            2,
            "read must stay company-scoped on the receipt/audit ledger: {sql}"
        );
        assert_eq!(
            sql.matches("payload_json::jsonb->>'companyId'=?").count(),
            1,
            "read must stay company-scoped on the outbox ledger: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE));
        assert!(
            plan(
                WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE,
                vec![
                    json!("record-1"), json!("company"),
                    json!("record-1"), json!("company"),
                    json!("record-1"), json!("company"),
                ]
            )
            .is_ok()
        );
        assert!(
            plan(WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE, vec![json!("record-1")]).is_err()
        );
    }

    /// The canonical replay receipt read stays fixed, SELECT-only, keyed by
    /// command id only (no company predicate) with the exact six columns. The
    /// bridge executes it on the caller's unit and carries no receipt or
    /// assertion semantics; authority is revalidated by the command application.
    #[test]
    fn command_receipt_replay_read_kind_is_fixed_select() {
        let (sql, expected) = statement(WF_NATIVE_COMMAND_RECEIPT_REPLAY)
            .expect("registered owner read kind");
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert_eq!(expected, 1);
        assert_eq!(sql.matches('?').count(), expected);
        assert_eq!(
            sql,
            "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=?"
        );
        for column in [
            "request_hash",
            "result_json",
            "operation",
            "actor_id",
            "record_id",
            "authority_json",
        ] {
            assert!(sql.contains(column), "read must keep column: {column}");
        }
        assert!(
            sql.contains("command_receipts") && sql.contains("WHERE command_id=?"),
            "read must stay owner-local and keyed by command id: {sql}"
        );
        assert!(
            !sql.contains("company_id") && !sql.contains("companyId"),
            "read must keep the no-company-predicate semantics: {sql}"
        );
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(!sql.contains(forbidden), "read must not mutate: {forbidden}");
        }
        assert!(supported(WF_NATIVE_COMMAND_RECEIPT_REPLAY));
        assert!(
            plan(WF_NATIVE_COMMAND_RECEIPT_REPLAY, vec![json!("command-1")]).is_ok()
        );
        assert!(plan(WF_NATIVE_COMMAND_RECEIPT_REPLAY, vec![]).is_err());
    }

    /// The approval point-read kinds stay fixed, SELECT-only, placeholder-exact
    /// and free of row locks. They are owner-local point reads executed on the
    /// caller's open unit; the bridge carries no receipt or assertion semantics.
    #[test]
    fn approval_point_read_kinds_are_fixed_owner_local_selects() {
        for (kind, expected) in [
            (WF_NATIVE_OPEN_APPROVAL_PREVIOUS, 3),
            (WF_NATIVE_APPROVAL_VIEW_HISTORY, 3),
            (WF_NATIVE_APPROVAL_VIEW_HISTORY_BATCH, 2),
        ] {
            let (sql, binds) = statement(kind).expect("registered owner point read");
            assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
            assert_eq!(binds, expected, "bind count must stay fixed for {kind}");
            assert_eq!(sql.matches('?').count(), expected);
            assert!(
                sql.contains("approval_instances"),
                "read must stay owner-local: {kind}"
            );
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "read must not mutate or lock: {forbidden}"
                );
            }
            assert!(supported(kind));
        }
        assert!(!supported("wf_native_approval_unknown"));
    }

    /// The open-approval previous-cycle read is byte-identical to the retired
    /// TypeScript point read: no company predicate and the exact cycle aggregate.
    #[test]
    fn open_approval_previous_read_is_byte_identical() {
        let (sql, expected) = statement(WF_NATIVE_OPEN_APPROVAL_PREVIOUS).unwrap();
        assert_eq!(
            sql,
            "SELECT COALESCE(MAX(cycle),0) cycle FROM approval_instances WHERE record_type=? AND record_id=? AND phase=?"
        );
        assert_eq!(expected, 3);
        assert!(!sql.contains("company_id"), "legacy read stays unscoped: {sql}");
        assert!(
            plan(
                WF_NATIVE_OPEN_APPROVAL_PREVIOUS,
                vec![json!("expense"), json!("record-1"), json!("start")]
            )
            .is_ok()
        );
        assert!(
            plan(WF_NATIVE_OPEN_APPROVAL_PREVIOUS, vec![json!("expense")]).is_err()
        );
    }

    /// Both approval view-history variants keep the exact owner projection and
    /// company scope; the batched variant keeps the expense cohort bind.
    #[test]
    fn approval_view_history_reads_keep_owner_projection_and_company_scope() {
        let (single, single_expected) = statement(WF_NATIVE_APPROVAL_VIEW_HISTORY).unwrap();
        assert_eq!(single_expected, 3);
        assert!(single.starts_with("SELECT d.*,"));
        assert!(single.contains("previous_approver_name"));
        assert!(single.contains("approver_name"));
        assert!(single.contains("i.record_type=? AND i.record_id=? AND i.company_id=?"));
        assert!(single.contains("ORDER BY d.created_at,d.insertion_order"));
        assert_eq!(single.matches("iam_same_person(user_id,d.").count(), 2);
        assert_eq!(single.matches("FROM hr_people) hr_people").count(), 2);

        let (batch, batch_expected) = statement(WF_NATIVE_APPROVAL_VIEW_HISTORY_BATCH).unwrap();
        assert_eq!(batch_expected, 2);
        assert!(batch.starts_with("SELECT i.record_id batch_record_id,d.*,"));
        assert!(batch.contains("i.record_type='expense'"));
        assert!(batch.contains("i.record_id IN(SELECT value FROM erpx_json_each(?))"));
        assert!(batch.contains("i.company_id=?"));
        assert!(batch.contains("ORDER BY d.created_at,d.insertion_order"));
        assert_eq!(batch.matches("iam_same_person(user_id,d.").count(), 2);

        for (kind, values) in [
            (
                WF_NATIVE_APPROVAL_VIEW_HISTORY,
                vec![json!("expense"), json!("record-1"), json!("company")],
            ),
            (
                WF_NATIVE_APPROVAL_VIEW_HISTORY_BATCH,
                vec![json!("[\"record-1\"]"), json!("company")],
            ),
        ] {
            assert!(plan(kind, values).is_ok(), "valid binds must plan for {kind}");
            assert!(plan(kind, vec![json!("company")]).is_err());
        }
    }

    /// The r46 approval-step approver, approval-step batch and expense batch
    /// instances reads stay byte-identical to the retired TypeScript literals,
    /// SELECT-only, company-scoped and placeholder-exact with two binds each.
    #[test]
    fn approval_steps_and_expense_batch_reads_are_byte_identical_owner_selects() {
        let hr = "\"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\"";
        let steps_prefix = format!(
            "SELECT s.*,COALESCE(p.legal_name,s.approver_user_id) approver_name FROM approval_steps s LEFT JOIN (SELECT {hr} FROM hr_people) p ON p.user_id=s.approver_user_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE s.instance_id"
        );
        let cases = [
            (
                WF_NATIVE_APPROVAL_STEPS_APPROVER,
                format!("{steps_prefix}=? ORDER BY s.ordinal"),
                vec![json!("company"), json!("inst-1")],
            ),
            (
                WF_NATIVE_APPROVAL_STEPS_BATCH,
                format!("{steps_prefix} IN(SELECT value FROM erpx_json_each(?)) ORDER BY s.ordinal"),
                vec![json!("company"), json!("[\"inst-1\"]")],
            ),
            (
                WF_NATIVE_EXPENSE_BATCH_INSTANCES,
                "SELECT DISTINCT ON(record_id) * FROM approval_instances WHERE record_type='expense' AND company_id=? AND record_id IN(SELECT value FROM erpx_json_each(?)) ORDER BY record_id,insertion_order DESC"
                    .to_owned(),
                vec![json!("company"), json!("[\"e1\"]")],
            ),
        ];
        for (kind, expected_sql, values) in cases {
            let (sql, binds) = statement(kind).expect("registered owner read kind");
            assert_eq!(sql, expected_sql, "SQL must stay byte-identical for {kind}");
            assert_eq!(binds, 2, "bind count must stay fixed for {kind}");
            assert_eq!(sql.matches('?').count(), binds);
            assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
            assert!(sql.contains("company_id=?"), "read must stay company-scoped: {sql}");
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE", "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "read must not mutate or lock: {forbidden}"
                );
            }
            assert!(supported(kind));
            assert!(plan(kind, values).is_ok(), "valid binds must plan for {kind}");
            assert!(plan(kind, vec![json!("company")]).is_err());
            assert!(plan(kind, vec![json!("company"), json!("a"), json!("b")]).is_err());
        }
        assert!(!supported("wf_native_approval_steps_unknown"));
    }

    /// The r47 calendar index facts and record-details history reads stay
    /// byte-identical to the retired TypeScript literals: SELECT-only,
    /// placeholder-exact with three and one binds respectively, and no
    /// receipt/audit/outbox ledger on either kind.
    #[test]
    fn calendar_index_and_record_details_reads_are_byte_identical_owner_selects() {
        let hr = "\"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\"";
        let calendar = format!(
            "SELECT record_id,action,actor,at FROM (SELECT e.record_id,e.action,coalesce(p.legal_name,'Authorized colleague') actor,e.created_at at,row_number() OVER(PARTITION BY e.record_id ORDER BY e.created_at DESC,e.id DESC) ordinal FROM audit_events e JOIN command_receipts r ON r.command_id=e.command_id LEFT JOIN (SELECT {hr} FROM hr_people) p ON p.user_id=e.actor_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE r.authority_json::jsonb->>'companyId'=? AND e.record_id IN (SELECT jsonb_array_elements_text(?::jsonb))) h WHERE ordinal<=20 ORDER BY at DESC"
        );
        let history = "SELECT action,actor_id,created_at,record_version FROM audit_events WHERE record_id=? ORDER BY created_at DESC LIMIT 50";
        for (kind, expected_sql, expected_binds, values) in [
            (
                WF_NATIVE_CALENDAR_INDEX_FACTS,
                calendar,
                3usize,
                vec![json!("company"), json!("company"), json!("[\"r1\"]")],
            ),
            (
                WF_NATIVE_RECORD_DETAILS_HISTORY,
                history.to_owned(),
                1usize,
                vec![json!("r1")],
            ),
        ] {
            let (sql, binds) = statement(kind).expect("registered owner read kind");
            assert_eq!(sql, expected_sql, "SQL must stay byte-identical for {kind}");
            assert_eq!(
                binds, expected_binds,
                "bind count must stay fixed for {kind}"
            );
            assert_eq!(sql.matches('?').count(), binds);
            assert!(
                sql.starts_with("SELECT "),
                "read must be SELECT-only: {sql}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "read must not mutate or lock: {forbidden}"
                );
            }
            assert!(supported(kind));
            assert!(
                plan(kind, values).is_ok(),
                "valid binds must plan for {kind}"
            );
            assert!(plan(kind, vec![]).is_err());
            assert!(plan(kind, vec![json!("company"); expected_binds + 1]).is_err());
        }
        assert!(sql_mentions_company_scope(WF_NATIVE_CALENDAR_INDEX_FACTS));
        assert!(!supported("wf_native_calendar_index_unknown"));
        assert!(!supported("wf_native_record_details_unknown"));
    }

    /// The Inventory closed audit-history read is byte-identical to the retired
    /// TypeScript literal shared by count and transfer owner sources. The
    /// caller-unit bridge carries no receipt/assertion semantics; the planner
    /// never accepts caller SQL or writes.
    #[test]
    fn inventory_audit_history_read_kind_is_fixed_company_scoped_select() {
        let expected = "SELECT a.id,a.action,a.created_at,COALESCE(p.legal_name,a.actor_id) actor_name FROM audit_events a LEFT JOIN hr_people p ON p.user_id=a.actor_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE a.record_id=? ORDER BY a.created_at DESC";
        let (sql, expected_binds) =
            statement(WF_NATIVE_INVENTORY_AUDIT_HISTORY).expect("registered owner read kind");
        assert_eq!(sql, expected, "SQL must stay byte-identical to the retired TS literal");
        assert_eq!(sql.len(), 239);
        assert_eq!(expected_binds, 2);
        assert_eq!(sql.matches('?').count(), expected_binds);
        assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
        assert!(
            sql.contains("p.company_id=?"),
            "read must keep the company-scoped people join: {sql}"
        );
        assert!(
            sql.contains("a.record_id=?") && sql.contains("ORDER BY a.created_at DESC"),
            "read must keep the record key and history order: {sql}"
        );
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
        ] {
            assert!(
                !sql.contains(forbidden),
                "read must not mutate or lock: {forbidden}"
            );
        }
        assert!(supported(WF_NATIVE_INVENTORY_AUDIT_HISTORY));
        let planned = plan(
            WF_NATIVE_INVENTORY_AUDIT_HISTORY,
            vec![json!("company"), json!("record-1")],
        )
        .expect("valid binds must plan");
        assert_eq!(planned.sql, expected);
        assert_eq!(planned.values, vec![json!("company"), json!("record-1")]);
        assert!(plan(WF_NATIVE_INVENTORY_AUDIT_HISTORY, vec![]).is_err());
        assert!(plan(WF_NATIVE_INVENTORY_AUDIT_HISTORY, vec![json!("company")]).is_err());
        assert!(plan(
            WF_NATIVE_INVENTORY_AUDIT_HISTORY,
            vec![json!("company"); 3]
        )
        .is_err());
        assert!(!supported("wf_native_inventory_audit_history_unknown"));
    }

    /// The company-scoped flow-event history reads are byte-identical to the
    /// retired TypeScript generator output. The caller-unit bridge carries no
    /// receipt/assertion semantics; the planner never accepts caller SQL or
    /// writes.
    #[test]
    fn flow_event_history_read_kinds_are_fixed_company_scoped_selects() {
        let snapshot = "SELECT kind,record_id,action,actor_name,created_at,reason,step_key FROM flow_events WHERE company_id=? ORDER BY created_at,id";
        let record = "SELECT action,actor_name,created_at,reason,step_key FROM flow_events WHERE company_id=? AND kind=? AND record_id=? ORDER BY created_at,id";
        let cases: [(&str, &str, Vec<Value>); 2] = [
            (
                WF_NATIVE_FLOW_EVENTS_HISTORY,
                snapshot,
                vec![json!("company")],
            ),
            (
                WF_NATIVE_FLOW_EVENTS_RECORD_HISTORY,
                record,
                vec![json!("company"), json!("expense"), json!("record-1")],
            ),
        ];
        for (kind, expected, values) in cases {
            let (sql, expected_binds) = statement(kind).expect("registered owner read kind");
            assert_eq!(
                sql, expected,
                "SQL must stay byte-identical to the retired TS literal"
            );
            assert_eq!(expected_binds, values.len());
            assert_eq!(sql.matches('?').count(), expected_binds);
            assert!(sql.starts_with("SELECT "), "read must be SELECT-only: {sql}");
            assert!(
                sql.contains("FROM flow_events WHERE company_id=?"),
                "read must stay company-scoped: {sql}"
            );
            assert!(
                sql.contains("ORDER BY created_at,id"),
                "read must keep the history order: {sql}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "read must not mutate or lock: {forbidden}"
                );
            }
            assert!(supported(kind));
            let planned = plan(kind, values.clone()).expect("valid binds must plan");
            assert_eq!(planned.sql, expected);
            assert_eq!(planned.values, values);
            assert!(plan(kind, vec![]).is_err());
            assert!(plan(
                kind,
                vec![json!("company"); expected_binds + 1]
            )
            .is_err());
        }
        assert!(!supported("wf_native_flow_events_unknown"));
    }

    fn sql_mentions_company_scope(kind: &str) -> bool {
        statement(kind).expect("kind").0.contains("company_id=?")
    }
}
