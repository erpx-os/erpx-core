use super::{
    PersistenceError,
    pool::{DatabasePool, SessionLease},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) const MIGRATION_LOCK_KEY: i64 = 714928001;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MigrationTrack {
    Control,
    ControlRead,
    HoldingWrite,
    HoldingRead,
}
impl MigrationTrack {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Control => "control",
            Self::ControlRead => "control-read",
            Self::HoldingWrite => "holding-write",
            Self::HoldingRead => "holding-read",
        }
    }
}
#[derive(Clone, Debug)]
pub struct MigrationFile {
    name: String,
    sql: String,
    checksum: String,
}
impl MigrationFile {
    /// Administrative trusted migration input, never request SQL. Raw UTF-8 is hashed unchanged.
    pub fn from_sql(
        name: impl Into<String>,
        sql: impl Into<String>,
    ) -> Result<Self, PersistenceError> {
        let name = name.into();
        let sql = sql.into();
        if !name.ends_with(".sql")
            || name.len() > 240
            || name
                .bytes()
                .any(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'_' | b'-' | b'.'))
            || name.starts_with('.')
        {
            return Err(PersistenceError::new("INVALID_MIGRATION_NAME"));
        }
        let checksum = hex::encode(Sha256::digest(sql.as_bytes()));
        Ok(Self {
            name,
            sql,
            checksum,
        })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn checksum(&self) -> &str {
        &self.checksum
    }
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationStatus {
    pub track: MigrationTrack,
    pub applied: usize,
    pub pending: Vec<String>,
    pub latest_applied: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationRun {
    pub applied: usize,
    pub skipped: usize,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationPreflight {
    pub track: MigrationTrack,
    pub applied: usize,
    pub pending: Vec<String>,
    pub receipts: usize,
}
const CONTROL_MIGRATIONS: &[(&str, &str)] = &[
    ("0001_baseline.sql", include_str!("../../../../../../migrations/postgres/control/0001_baseline.sql")),
    ("0004_hr_invitations.sql", include_str!("../../../../../../migrations/postgres/control/0004_hr_invitations.sql")),
    ("0005_workspace_preferences.sql", include_str!("../../../../../../migrations/postgres/control/0005_workspace_preferences.sql")),
    ("0006_iam.sql", include_str!("../../../../../../migrations/postgres/control/0006_iam.sql")),
    ("0007_iam_catalog.sql", include_str!("../../../../../../migrations/postgres/control/0007_iam_catalog.sql")),
    ("0008_directory_hierarchy.sql", include_str!("../../../../../../migrations/postgres/control/0008_directory_hierarchy.sql")),
    ("0009_billing.sql", include_str!("../../../../../../migrations/postgres/control/0009_billing.sql")),
    ("0010_billing_setup_state.sql", include_str!("../../../../../../migrations/postgres/control/0010_billing_setup_state.sql")),
    ("0010_pos_stripe.sql", include_str!("../../../../../../migrations/postgres/control/0010_pos_stripe.sql")),
    ("0011_page_layouts.sql", include_str!("../../../../../../migrations/postgres/control/0011_page_layouts.sql")),
    ("0012_account_invitation_delivery.sql", include_str!("../../../../../../migrations/postgres/control/0012_account_invitation_delivery.sql")),
    ("0013_account_invitation_delivery_backfill.sql", include_str!("../../../../../../migrations/postgres/control/0013_account_invitation_delivery_backfill.sql")),
    ("0014_account_recovery_delivery.sql", include_str!("../../../../../../migrations/postgres/control/0014_account_recovery_delivery.sql")),
    ("0015_platform_migration_runs.sql", include_str!("../../../../../../migrations/postgres/control/0015_platform_migration_runs.sql")),
    ("0016_platform_holding_provisioning.sql", include_str!("../../../../../../migrations/postgres/control/0016_platform_holding_provisioning.sql")),
    ("0017_sandbox_email_deliveries.sql", include_str!("../../../../../../migrations/postgres/control/0017_sandbox_email_deliveries.sql")),
    ("0018_platform_executive.sql", include_str!("../../../../../../migrations/postgres/control/0018_platform_executive.sql")),
    ("0019_quick_access_preferences.sql", include_str!("../../../../../../migrations/postgres/control/0019_quick_access_preferences.sql")),
    ("0020_billing_attachment_lifecycle.sql", include_str!("../../../../../../migrations/postgres/control/0020_billing_attachment_lifecycle.sql")),
    ("0021_billing_attachment_reconciliation.sql", include_str!("../../../../../../migrations/postgres/control/0021_billing_attachment_reconciliation.sql")),
    ("0022_usage_meter_projection.sql", include_str!("../../../../../../migrations/postgres/control/0022_usage_meter_projection.sql")),
    ("0023_local_ai_usage_projection.sql", include_str!("../../../../../../migrations/postgres/control/0023_local_ai_usage_projection.sql")),
    ("0023_target_usage_billing.sql", include_str!("../../../../../../migrations/postgres/control/0023_target_usage_billing.sql")),
    ("0024_billing_usage_evidence_projection.sql", include_str!("../../../../../../migrations/postgres/control/0024_billing_usage_evidence_projection.sql")),
    ("0025_billing_test_finance_projection.sql", include_str!("../../../../../../migrations/postgres/control/0025_billing_test_finance_projection.sql")),
    ("0026_target_seat_gate.sql", include_str!("../../../../../../migrations/postgres/control/0026_target_seat_gate.sql")),
    ("0027_target_multicurrency_statements.sql", include_str!("../../../../../../migrations/postgres/control/0027_target_multicurrency_statements.sql")),
    ("0028_target_runtime_grants.sql", include_str!("../../../../../../migrations/postgres/control/0028_target_runtime_grants.sql")),
    ("0029_active_seat_snapshot.sql", include_str!("../../../../../../migrations/postgres/control/0029_active_seat_snapshot.sql")),
    ("0030_account_time_preferences.sql", include_str!("../../../../../../migrations/postgres/control/0030_account_time_preferences.sql")),
    ("0031_account_time_preference_runtime_grants.sql", include_str!("../../../../../../migrations/postgres/control/0031_account_time_preference_runtime_grants.sql")),
    ("0032_executive_external_connections.sql", include_str!("../../../../../../migrations/postgres/control/0032_executive_external_connections.sql")),
    ("0033_product_sso.sql", include_str!("../../../../../../migrations/postgres/control/0033_product_sso.sql")),
    ("0034_platform_commercial.sql", include_str!("../../../../../../migrations/postgres/control/0034_platform_commercial.sql")),
    ("0035_account_preferences.sql", include_str!("../../../../../../migrations/postgres/control/0035_account_preferences.sql")),
    ("0036_admin_provider_contexts.sql", include_str!("../../../../../../migrations/postgres/control/0036_admin_provider_contexts.sql")),
    ("0037_migration_receipts.sql", include_str!("../../../../../../migrations/postgres/control/0037_migration_receipts.sql")),
    ("0038_sandbox_email_body_encryption.sql", include_str!("../../../../../../migrations/postgres/control/0038_sandbox_email_body_encryption.sql")),
    ("0039_auth_provider_account_identity.sql", include_str!("../../../../../../migrations/postgres/control/0039_auth_provider_account_identity.sql")),
    ("0040_device_accounts.sql", include_str!("../../../../../../migrations/postgres/control/0040_device_accounts.sql")),
    ("0041_native_account_auth.sql", include_str!("../../../../../../migrations/postgres/control/0041_native_account_auth.sql")),
    ("0042_native_account_mail_delivery.sql", include_str!("../../../../../../migrations/postgres/control/0042_native_account_mail_delivery.sql")),
    ("0043_native_device_group_keys.sql", include_str!("../../../../../../migrations/postgres/control/0043_native_device_group_keys.sql")),
    ("0044_configured_account_environments.sql", include_str!("../../../../../../migrations/postgres/control/0044_configured_account_environments.sql")),
    ("0045_first_admin_credential_event.sql", include_str!("../../../../../../migrations/postgres/control/0045_first_admin_credential_event.sql")),
    ("0046_portal_credential_event.sql", include_str!("../../../../../../migrations/postgres/control/0046_portal_credential_event.sql")),
];
const CONTROL_READ_MIGRATIONS: &[(&str, &str)] = &[
    ("0001_baseline.sql", include_str!("../../../../../../migrations/postgres/control-read/0001_baseline.sql")),
    ("0002_migration_receipts.sql", include_str!("../../../../../../migrations/postgres/control-read/0002_migration_receipts.sql")),
];
const HOLDING_WRITE_MIGRATIONS: &[(&str, &str)] = &[
    ("0001_baseline.sql", include_str!("../../../../../../migrations/postgres/holding-write/0001_baseline.sql")),
    ("0002_insertion_order.sql", include_str!("../../../../../../migrations/postgres/holding-write/0002_insertion_order.sql")),
    ("0003_views.sql", include_str!("../../../../../../migrations/postgres/holding-write/0003_views.sql")),
    ("0004_messaging.sql", include_str!("../../../../../../migrations/postgres/holding-write/0004_messaging.sql")),
    ("0005_ai_provider_protocols.sql", include_str!("../../../../../../migrations/postgres/holding-write/0005_ai_provider_protocols.sql")),
    ("0006_social_mentions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0006_social_mentions.sql")),
    ("0007_workflow_handoffs.sql", include_str!("../../../../../../migrations/postgres/holding-write/0007_workflow_handoffs.sql")),
    ("0008_count_approval.sql", include_str!("../../../../../../migrations/postgres/holding-write/0008_count_approval.sql")),
    ("0009_flow_handoff_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0009_flow_handoff_evidence.sql")),
    ("0010_people_organization.sql", include_str!("../../../../../../migrations/postgres/holding-write/0010_people_organization.sql")),
    ("0011_organization_channels.sql", include_str!("../../../../../../migrations/postgres/holding-write/0011_organization_channels.sql")),
    ("0012_spending_templates.sql", include_str!("../../../../../../migrations/postgres/holding-write/0012_spending_templates.sql")),
    ("0013_payment_request_payee.sql", include_str!("../../../../../../migrations/postgres/holding-write/0013_payment_request_payee.sql")),
    ("0014_spending_scope_readiness.sql", include_str!("../../../../../../migrations/postgres/holding-write/0014_spending_scope_readiness.sql")),
    ("0015_active_work_context.sql", include_str!("../../../../../../migrations/postgres/holding-write/0015_active_work_context.sql")),
    ("0016_queued_work_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/0016_queued_work_authority.sql")),
    ("0017_decision_work_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/0017_decision_work_authority.sql")),
    ("0018_home_read_cursors.sql", include_str!("../../../../../../migrations/postgres/holding-write/0018_home_read_cursors.sql")),
    ("0019_work_role_preferences.sql", include_str!("../../../../../../migrations/postgres/holding-write/0019_work_role_preferences.sql")),
    ("0020_iam.sql", include_str!("../../../../../../migrations/postgres/holding-write/0020_iam.sql")),
    ("0021_iam_catalog.sql", include_str!("../../../../../../migrations/postgres/holding-write/0021_iam_catalog.sql")),
    ("0022_directory_hierarchy.sql", include_str!("../../../../../../migrations/postgres/holding-write/0022_directory_hierarchy.sql")),
    ("0023_user_management.sql", include_str!("../../../../../../migrations/postgres/holding-write/0023_user_management.sql")),
    ("0024_user_management_eligibility.sql", include_str!("../../../../../../migrations/postgres/holding-write/0024_user_management_eligibility.sql")),
    ("0025_workspace_branding.sql", include_str!("../../../../../../migrations/postgres/holding-write/0025_workspace_branding.sql")),
    ("0026_people_lifecycle.sql", include_str!("../../../../../../migrations/postgres/holding-write/0026_people_lifecycle.sql")),
    ("0027_people_preparation_changes.sql", include_str!("../../../../../../migrations/postgres/holding-write/0027_people_preparation_changes.sql")),
    ("0028_people_protected_account_link.sql", include_str!("../../../../../../migrations/postgres/holding-write/0028_people_protected_account_link.sql")),
    ("0029_people_directory_operations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0029_people_directory_operations.sql")),
    ("0030_pos.sql", include_str!("../../../../../../migrations/postgres/holding-write/0030_pos.sql")),
    ("0031_pms.sql", include_str!("../../../../../../migrations/postgres/holding-write/0031_pms.sql")),
    ("0032_pos_recovery.sql", include_str!("../../../../../../migrations/postgres/holding-write/0032_pos_recovery.sql")),
    ("0033_pos_provider_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0033_pos_provider_evidence.sql")),
    ("0034_pms_finance_ownership.sql", include_str!("../../../../../../migrations/postgres/holding-write/0034_pms_finance_ownership.sql")),
    ("0035_people_roster.sql", include_str!("../../../../../../migrations/postgres/holding-write/0035_people_roster.sql")),
    ("0036_pms_booking.sql", include_str!("../../../../../../migrations/postgres/holding-write/0036_pms_booking.sql")),
    ("0037_pms_booking_receipt_snapshot.sql", include_str!("../../../../../../migrations/postgres/holding-write/0037_pms_booking_receipt_snapshot.sql")),
    ("0038_calendar.sql", include_str!("../../../../../../migrations/postgres/holding-write/0038_calendar.sql")),
    ("0039_navigation_preferences.sql", include_str!("../../../../../../migrations/postgres/holding-write/0039_navigation_preferences.sql")),
    ("0040_people_retirement.sql", include_str!("../../../../../../migrations/postgres/holding-write/0040_people_retirement.sql")),
    ("0041_leave_self_service.sql", include_str!("../../../../../../migrations/postgres/holding-write/0041_leave_self_service.sql")),
    ("0042_self_service_integrity.sql", include_str!("../../../../../../migrations/postgres/holding-write/0042_self_service_integrity.sql")),
    ("0043_overtime_requests.sql", include_str!("../../../../../../migrations/postgres/holding-write/0043_overtime_requests.sql")),
    ("0044_self_service_reporting.sql", include_str!("../../../../../../migrations/postgres/holding-write/0044_self_service_reporting.sql")),
    ("0045_self_service_request_links.sql", include_str!("../../../../../../migrations/postgres/holding-write/0045_self_service_request_links.sql")),
    ("0046_leave_legacy_provenance.sql", include_str!("../../../../../../migrations/postgres/holding-write/0046_leave_legacy_provenance.sql")),
    ("0047_overtime_eligibility_versions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0047_overtime_eligibility_versions.sql")),
    ("0048_self_service_builtin_permissions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0048_self_service_builtin_permissions.sql")),
    ("0049_work_cache_revision.sql", include_str!("../../../../../../migrations/postgres/holding-write/0049_work_cache_revision.sql")),
    ("0050_work_cache_housekeeping.sql", include_str!("../../../../../../migrations/postgres/holding-write/0050_work_cache_housekeeping.sql")),
    ("0051_workspace_assistant.sql", include_str!("../../../../../../migrations/postgres/holding-write/0051_workspace_assistant.sql")),
    ("0052_executive_canvas.sql", include_str!("../../../../../../migrations/postgres/holding-write/0052_executive_canvas.sql")),
    ("0053_executive_refresh_and_english.sql", include_str!("../../../../../../migrations/postgres/holding-write/0053_executive_refresh_and_english.sql")),
    ("0054_executive_access_package.sql", include_str!("../../../../../../migrations/postgres/holding-write/0054_executive_access_package.sql")),
    ("0055_page_layouts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0055_page_layouts.sql")),
    ("0056_hr_it_separation.sql", include_str!("../../../../../../migrations/postgres/holding-write/0056_hr_it_separation.sql")),
    ("0057_applied_access_integrity.sql", include_str!("../../../../../../migrations/postgres/holding-write/0057_applied_access_integrity.sql")),
    ("0058_provisioning_cache_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/0058_provisioning_cache_authority.sql")),
    ("0059_legal.sql", include_str!("../../../../../../migrations/postgres/holding-write/0059_legal.sql")),
    ("0060_legal_operations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0060_legal_operations.sql")),
    ("0061_legal_cache.sql", include_str!("../../../../../../migrations/postgres/holding-write/0061_legal_cache.sql")),
    ("0062_legal_history.sql", include_str!("../../../../../../migrations/postgres/holding-write/0062_legal_history.sql")),
    ("0063_legal_workflows.sql", include_str!("../../../../../../migrations/postgres/holding-write/0063_legal_workflows.sql")),
    ("0064_legal_retention.sql", include_str!("../../../../../../migrations/postgres/holding-write/0064_legal_retention.sql")),
    ("0065_legal_destruction_recovery.sql", include_str!("../../../../../../migrations/postgres/holding-write/0065_legal_destruction_recovery.sql")),
    ("0066_legal_processing.sql", include_str!("../../../../../../migrations/postgres/holding-write/0066_legal_processing.sql")),
    ("0067_legal_review.sql", include_str!("../../../../../../migrations/postgres/holding-write/0067_legal_review.sql")),
    ("0068_legal_evidence_guards.sql", include_str!("../../../../../../migrations/postgres/holding-write/0068_legal_evidence_guards.sql")),
    ("0069_legal_attachment_guard.sql", include_str!("../../../../../../migrations/postgres/holding-write/0069_legal_attachment_guard.sql")),
    ("0070_legal_enrollment.sql", include_str!("../../../../../../migrations/postgres/holding-write/0070_legal_enrollment.sql")),
    ("0071_legal_native_references.sql", include_str!("../../../../../../migrations/postgres/holding-write/0071_legal_native_references.sql")),
    ("0200_finance_payment_corrections.sql", include_str!("../../../../../../migrations/postgres/holding-write/0200_finance_payment_corrections.sql")),
    ("0201_commerce_returns.sql", include_str!("../../../../../../migrations/postgres/holding-write/0201_commerce_returns.sql")),
    ("0202_payroll_core_configuration.sql", include_str!("../../../../../../migrations/postgres/holding-write/0202_payroll_core_configuration.sql")),
    ("0203_return_refund_obligations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0203_return_refund_obligations.sql")),
    ("0204_supplier_payment_batches.sql", include_str!("../../../../../../migrations/postgres/holding-write/0204_supplier_payment_batches.sql")),
    ("0205_sales_stock_reservations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0205_sales_stock_reservations.sql")),
    ("0206_quality_holds.sql", include_str!("../../../../../../migrations/postgres/holding-write/0206_quality_holds.sql")),
    ("0207_inventory_transit.sql", include_str!("../../../../../../migrations/postgres/holding-write/0207_inventory_transit.sql")),
    ("0208_supplier_promises.sql", include_str!("../../../../../../migrations/postgres/holding-write/0208_supplier_promises.sql")),
    ("0209_procurement_rfqs.sql", include_str!("../../../../../../migrations/postgres/holding-write/0209_procurement_rfqs.sql")),
    ("0210_rfq_requisition_links.sql", include_str!("../../../../../../migrations/postgres/holding-write/0210_rfq_requisition_links.sql")),
    ("0211_supplier_bill_matching.sql", include_str!("../../../../../../migrations/postgres/holding-write/0211_supplier_bill_matching.sql")),
    ("0212_customer_contact_notes.sql", include_str!("../../../../../../migrations/postgres/holding-write/0212_customer_contact_notes.sql")),
    ("0213_quality_hold_cancellation.sql", include_str!("../../../../../../migrations/postgres/holding-write/0213_quality_hold_cancellation.sql")),
    ("0214_customer_followups.sql", include_str!("../../../../../../migrations/postgres/holding-write/0214_customer_followups.sql")),
    ("0215_crm_leads_opportunities.sql", include_str!("../../../../../../migrations/postgres/holding-write/0215_crm_leads_opportunities.sql")),
    ("0216_support_tickets.sql", include_str!("../../../../../../migrations/postgres/holding-write/0216_support_tickets.sql")),
    ("0217_support_sla.sql", include_str!("../../../../../../migrations/postgres/holding-write/0217_support_sla.sql")),
    ("0218_support_sla_alerts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0218_support_sla_alerts.sql")),
    ("0219_support_incidents.sql", include_str!("../../../../../../migrations/postgres/holding-write/0219_support_incidents.sql")),
    ("0220_support_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0220_support_evidence.sql")),
    ("0221_customer_access.sql", include_str!("../../../../../../migrations/postgres/holding-write/0221_customer_access.sql")),
    ("0222_customer_duplicate_reviews.sql", include_str!("../../../../../../migrations/postgres/holding-write/0222_customer_duplicate_reviews.sql")),
    ("0223_customer_identity_changes.sql", include_str!("../../../../../../migrations/postgres/holding-write/0223_customer_identity_changes.sql")),
    ("0224_support_sessions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0224_support_sessions.sql")),
    ("0225_asset_maintenance.sql", include_str!("../../../../../../migrations/postgres/holding-write/0225_asset_maintenance.sql")),
    ("0226_field_service.sql", include_str!("../../../../../../migrations/postgres/holding-write/0226_field_service.sql")),
    ("0227_collaboration_work.sql", include_str!("../../../../../../migrations/postgres/holding-write/0227_collaboration_work.sql")),
    ("0228_learning.sql", include_str!("../../../../../../migrations/postgres/holding-write/0228_learning.sql")),
    ("0229_benefits.sql", include_str!("../../../../../../migrations/postgres/holding-write/0229_benefits.sql")),
    ("0230_talent.sql", include_str!("../../../../../../migrations/postgres/holding-write/0230_talent.sql")),
    ("0231_agent_governance.sql", include_str!("../../../../../../migrations/postgres/holding-write/0231_agent_governance.sql")),
    ("0232_marketing.sql", include_str!("../../../../../../migrations/postgres/holding-write/0232_marketing.sql")),
    ("0233_planning_manufacturing.sql", include_str!("../../../../../../migrations/postgres/holding-write/0233_planning_manufacturing.sql")),
    ("0234_ecommerce.sql", include_str!("../../../../../../migrations/postgres/holding-write/0234_ecommerce.sql")),
    ("0235_finance_calculation_engines.sql", include_str!("../../../../../../migrations/postgres/holding-write/0235_finance_calculation_engines.sql")),
    ("0236_multi_receipt_supplier_invoices.sql", include_str!("../../../../../../migrations/postgres/holding-write/0236_multi_receipt_supplier_invoices.sql")),
    ("0237_supplier_invoice_matching_policy.sql", include_str!("../../../../../../migrations/postgres/holding-write/0237_supplier_invoice_matching_policy.sql")),
    ("0238_split_requisition_uom.sql", include_str!("../../../../../../migrations/postgres/holding-write/0238_split_requisition_uom.sql")),
    ("0239_inventory_lot_serial.sql", include_str!("../../../../../../migrations/postgres/holding-write/0239_inventory_lot_serial.sql")),
    ("0240_transfer_lot_allocations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0240_transfer_lot_allocations.sql")),
    ("0241_zero_stock_quality_holds.sql", include_str!("../../../../../../migrations/postgres/holding-write/0241_zero_stock_quality_holds.sql")),
    ("0242_return_lot_allocations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0242_return_lot_allocations.sql")),
    ("0243_inventory_landed_costs.sql", include_str!("../../../../../../migrations/postgres/holding-write/0243_inventory_landed_costs.sql")),
    ("0244_quality_scrap_disposition.sql", include_str!("../../../../../../migrations/postgres/holding-write/0244_quality_scrap_disposition.sql")),
    ("0245_quality_structured_measurements.sql", include_str!("../../../../../../migrations/postgres/holding-write/0245_quality_structured_measurements.sql")),
    ("0246_quality_spec_retention.sql", include_str!("../../../../../../migrations/postgres/holding-write/0246_quality_spec_retention.sql")),
    ("0247_sales_pricing_controls.sql", include_str!("../../../../../../migrations/postgres/holding-write/0247_sales_pricing_controls.sql")),
    ("0248_sales_price_list_draft_edits.sql", include_str!("../../../../../../migrations/postgres/holding-write/0248_sales_price_list_draft_edits.sql")),
    ("0249_dated_active_price_lists.sql", include_str!("../../../../../../migrations/postgres/holding-write/0249_dated_active_price_lists.sql")),
    ("0250_sales_delivery_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0250_sales_delivery_evidence.sql")),
    ("0251_sales_customer_notifications.sql", include_str!("../../../../../../migrations/postgres/holding-write/0251_sales_customer_notifications.sql")),
    ("0252_customer_return_quality_disposition.sql", include_str!("../../../../../../migrations/postgres/holding-write/0252_customer_return_quality_disposition.sql")),
    ("0253_finance_control_account_kinds.sql", include_str!("../../../../../../migrations/postgres/holding-write/0253_finance_control_account_kinds.sql")),
    ("0254_finance_close_reconciliations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0254_finance_close_reconciliations.sql")),
    ("0255_finance_multi_currency.sql", include_str!("../../../../../../migrations/postgres/holding-write/0255_finance_multi_currency.sql")),
    ("0256_finance_fx_revaluation.sql", include_str!("../../../../../../migrations/postgres/holding-write/0256_finance_fx_revaluation.sql")),
    ("0257_organization_node_changes.sql", include_str!("../../../../../../migrations/postgres/holding-write/0257_organization_node_changes.sql")),
    ("0258_iam_access_review_campaigns.sql", include_str!("../../../../../../migrations/postgres/holding-write/0258_iam_access_review_campaigns.sql")),
    ("0259_payroll_corrections.sql", include_str!("../../../../../../migrations/postgres/holding-write/0259_payroll_corrections.sql")),
    ("0260_payroll_final_pay.sql", include_str!("../../../../../../migrations/postgres/holding-write/0260_payroll_final_pay.sql")),
    ("0261_payroll_advances.sql", include_str!("../../../../../../migrations/postgres/holding-write/0261_payroll_advances.sql")),
    ("0262_finance_accrual_schedules.sql", include_str!("../../../../../../migrations/postgres/holding-write/0262_finance_accrual_schedules.sql")),
    ("0263_staff_task_delegations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0263_staff_task_delegations.sql")),
    ("0264_customer_duplicate_merge.sql", include_str!("../../../../../../migrations/postgres/holding-write/0264_customer_duplicate_merge.sql")),
    ("0265_customer_duplicate_reconciliation.sql", include_str!("../../../../../../migrations/postgres/holding-write/0265_customer_duplicate_reconciliation.sql")),
    ("0266_customer_contact_identity.sql", include_str!("../../../../../../migrations/postgres/holding-write/0266_customer_contact_identity.sql")),
    ("0267_customer_portal_actions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0267_customer_portal_actions.sql")),
    ("0268_field_service_warranty_pricing.sql", include_str!("../../../../../../migrations/postgres/holding-write/0268_field_service_warranty_pricing.sql")),
    ("0269_field_service_warranty_snapshots.sql", include_str!("../../../../../../migrations/postgres/holding-write/0269_field_service_warranty_snapshots.sql")),
    ("0270_work_cache_coverage.sql", include_str!("../../../../../../migrations/postgres/holding-write/0270_work_cache_coverage.sql")),
    ("0271_staff_task_delegation_history.sql", include_str!("../../../../../../migrations/postgres/holding-write/0271_staff_task_delegation_history.sql")),
    ("0272_company_business_acceptance.sql", include_str!("../../../../../../migrations/postgres/holding-write/0272_company_business_acceptance.sql")),
    ("0273_company_provisioning_receipts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0273_company_provisioning_receipts.sql")),
    ("0274_organization_archive_relocation.sql", include_str!("../../../../../../migrations/postgres/holding-write/0274_organization_archive_relocation.sql")),
    ("0275_migration_receipts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0275_migration_receipts.sql")),
    ("0276_payroll_gl_posting.sql", include_str!("../../../../../../migrations/postgres/holding-write/0276_payroll_gl_posting.sql")),
    ("0277_finance_intercompany_workflow.sql", include_str!("../../../../../../migrations/postgres/holding-write/0277_finance_intercompany_workflow.sql")),
    ("0278_finance_group_entity_setup.sql", include_str!("../../../../../../migrations/postgres/holding-write/0278_finance_group_entity_setup.sql")),
    ("0279_finance_consolidation_workflow.sql", include_str!("../../../../../../migrations/postgres/holding-write/0279_finance_consolidation_workflow.sql")),
    ("0280_finance_consolidation_eliminations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0280_finance_consolidation_eliminations.sql")),
    ("0281_quality_partial_disposition.sql", include_str!("../../../../../../migrations/postgres/holding-write/0281_quality_partial_disposition.sql")),
    ("0282_quality_partial_stock_guard.sql", include_str!("../../../../../../migrations/postgres/holding-write/0282_quality_partial_stock_guard.sql")),
    ("0283_quality_whole_hold_error.sql", include_str!("../../../../../../migrations/postgres/holding-write/0283_quality_whole_hold_error.sql")),
    ("0284_quality_hold_alerts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0284_quality_hold_alerts.sql")),
    ("0285_customer_standalone_notes.sql", include_str!("../../../../../../migrations/postgres/holding-write/0285_customer_standalone_notes.sql")),
    ("0286_crm_lead_activities.sql", include_str!("../../../../../../migrations/postgres/holding-write/0286_crm_lead_activities.sql")),
    ("0287_pos_room_charge_reversals.sql", include_str!("../../../../../../migrations/postgres/holding-write/0287_pos_room_charge_reversals.sql")),
    ("0288_company_feature_rollouts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0288_company_feature_rollouts.sql")),
    ("0289_hospitality_work_cache.sql", include_str!("../../../../../../migrations/postgres/holding-write/0289_hospitality_work_cache.sql")),
    ("0290_hospitality_tax_documents.sql", include_str!("../../../../../../migrations/postgres/holding-write/0290_hospitality_tax_documents.sql")),
    ("0291_hospitality_tax_document_amounts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0291_hospitality_tax_document_amounts.sql")),
    ("0292_pms_verified_transfers.sql", include_str!("../../../../../../migrations/postgres/holding-write/0292_pms_verified_transfers.sql")),
    ("0293_executive_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0293_executive_evidence.sql")),
    ("0294_inventory_reorder_policies.sql", include_str!("../../../../../../migrations/postgres/holding-write/0294_inventory_reorder_policies.sql")),
    ("0295_project_milestones.sql", include_str!("../../../../../../migrations/postgres/holding-write/0295_project_milestones.sql")),
    ("0296_project_actuals.sql", include_str!("../../../../../../migrations/postgres/holding-write/0296_project_actuals.sql")),
    ("0297_project_dependencies.sql", include_str!("../../../../../../migrations/postgres/holding-write/0297_project_dependencies.sql")),
    ("0298_company_stripe_promptpay.sql", include_str!("../../../../../../migrations/postgres/holding-write/0298_company_stripe_promptpay.sql")),
    ("0299_pms_stripe_checkout.sql", include_str!("../../../../../../migrations/postgres/holding-write/0299_pms_stripe_checkout.sql")),
    ("0300_pms_counter_promptpay.sql", include_str!("../../../../../../migrations/postgres/holding-write/0300_pms_counter_promptpay.sql")),
    ("0301_pms_counter_refunds.sql", include_str!("../../../../../../migrations/postgres/holding-write/0301_pms_counter_refunds.sql")),
    ("0302_manage_erpx.sql", include_str!("../../../../../../migrations/postgres/holding-write/0302_manage_erpx.sql")),
    ("0303_storefront_app_brands.sql", include_str!("../../../../../../migrations/postgres/holding-write/0303_storefront_app_brands.sql")),
    ("0304_production_release_acceptance.sql", include_str!("../../../../../../migrations/postgres/holding-write/0304_production_release_acceptance.sql")),
    ("0305_department_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/0305_department_authority.sql")),
    ("0306_department_authority_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0306_department_authority_evidence.sql")),
    ("0307_department_authority_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0307_department_authority_grants.sql")),
    ("0308_position_level_defaults.sql", include_str!("../../../../../../migrations/postgres/holding-write/0308_position_level_defaults.sql")),
    ("0309_position_level_defaults_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0309_position_level_defaults_grants.sql")),
    ("0310_crm_marketing_analytics.sql", include_str!("../../../../../../migrations/postgres/holding-write/0310_crm_marketing_analytics.sql")),
    ("0311_crm_marketing_analytics_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0311_crm_marketing_analytics_grants.sql")),
    ("0312_staff_inbox_calendar.sql", include_str!("../../../../../../migrations/postgres/holding-write/0312_staff_inbox_calendar.sql")),
    ("0313_staff_inbox_calendar_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0313_staff_inbox_calendar_grants.sql")),
    ("0314_account_calendar_organizer.sql", include_str!("../../../../../../migrations/postgres/holding-write/0314_account_calendar_organizer.sql")),
    ("0314_position_gpo_reconcile.sql", include_str!("../../../../../../migrations/postgres/holding-write/0314_position_gpo_reconcile.sql")),
    ("0315_position_gpo_unmap.sql", include_str!("../../../../../../migrations/postgres/holding-write/0315_position_gpo_unmap.sql")),
    ("0316_position_gpo_config_intent.sql", include_str!("../../../../../../migrations/postgres/holding-write/0316_position_gpo_config_intent.sql")),
    ("0317_position_gpo_config_written.sql", include_str!("../../../../../../migrations/postgres/holding-write/0317_position_gpo_config_written.sql")),
    ("0318_position_gpo_job_cycles.sql", include_str!("../../../../../../migrations/postgres/holding-write/0318_position_gpo_job_cycles.sql")),
    ("0319_social_post_content.sql", include_str!("../../../../../../migrations/postgres/holding-write/0319_social_post_content.sql")),
    ("0320_organization_gpo_rules.sql", include_str!("../../../../../../migrations/postgres/holding-write/0320_organization_gpo_rules.sql")),
    ("0321_organization_position_moves.sql", include_str!("../../../../../../migrations/postgres/holding-write/0321_organization_position_moves.sql")),
    ("0322_staff_tasks_optional_due.sql", include_str!("../../../../../../migrations/postgres/holding-write/0322_staff_tasks_optional_due.sql")),
    ("0323_social_post_audience_purpose.sql", include_str!("../../../../../../migrations/postgres/holding-write/0323_social_post_audience_purpose.sql")),
    ("0324_staff_daily_plans.sql", include_str!("../../../../../../migrations/postgres/holding-write/0324_staff_daily_plans.sql")),
    ("0325_social_post_revisions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0325_social_post_revisions.sql")),
    ("0326_social_scoped_audiences_sources.sql", include_str!("../../../../../../migrations/postgres/holding-write/0326_social_scoped_audiences_sources.sql")),
    ("0327_social_access_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0327_social_access_grants.sql")),
    ("0328_web_push.sql", include_str!("../../../../../../migrations/postgres/holding-write/0328_web_push.sql")),
    ("0329_support_general_reports.sql", include_str!("../../../../../../migrations/postgres/holding-write/0329_support_general_reports.sql")),
    ("0330_social_handover_acknowledgements.sql", include_str!("../../../../../../migrations/postgres/holding-write/0330_social_handover_acknowledgements.sql")),
    ("0331_attachment_sources_links.sql", include_str!("../../../../../../migrations/postgres/holding-write/0331_attachment_sources_links.sql")),
    ("0332_leave_evidence_policy.sql", include_str!("../../../../../../migrations/postgres/holding-write/0332_leave_evidence_policy.sql")),
    ("0333_sensitive_document_permissions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0333_sensitive_document_permissions.sql")),
    ("0334_specialized_attachment_adapters.sql", include_str!("../../../../../../migrations/postgres/holding-write/0334_specialized_attachment_adapters.sql")),
    ("0335_brand_media_publications.sql", include_str!("../../../../../../migrations/postgres/holding-write/0335_brand_media_publications.sql")),
    ("0336_attachment_security_destruction_seal.sql", include_str!("../../../../../../migrations/postgres/holding-write/0336_attachment_security_destruction_seal.sql")),
    ("0337_attachment_derivative_storage_ledger.sql", include_str!("../../../../../../migrations/postgres/holding-write/0337_attachment_derivative_storage_ledger.sql")),
    ("0338_legal_document_retention_compatibility.sql", include_str!("../../../../../../migrations/postgres/holding-write/0338_legal_document_retention_compatibility.sql")),
    ("0339_legal_attachment_hold_race_guard.sql", include_str!("../../../../../../migrations/postgres/holding-write/0339_legal_attachment_hold_race_guard.sql")),
    ("0340_attachment_jobs_storage_grant.sql", include_str!("../../../../../../migrations/postgres/holding-write/0340_attachment_jobs_storage_grant.sql")),
    ("0341_usage_meter_provenance.sql", include_str!("../../../../../../migrations/postgres/holding-write/0341_usage_meter_provenance.sql")),
    ("0342_ai_gateway.sql", include_str!("../../../../../../migrations/postgres/holding-write/0342_ai_gateway.sql")),
    ("0343_billing_test_finance_ledger.sql", include_str!("../../../../../../migrations/postgres/holding-write/0343_billing_test_finance_ledger.sql")),
    ("0344_billing_seat_access_history.sql", include_str!("../../../../../../migrations/postgres/holding-write/0344_billing_seat_access_history.sql")),
    ("0345_billing_gateway_seat_runtime_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0345_billing_gateway_seat_runtime_grants.sql")),
    ("0346_billing_test_finance_runtime_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0346_billing_test_finance_runtime_grants.sql")),
    ("0347_position_roster_required.sql", include_str!("../../../../../../migrations/postgres/holding-write/0347_position_roster_required.sql")),
    ("0348_home_rich_ai.sql", include_str!("../../../../../../migrations/postgres/holding-write/0348_home_rich_ai.sql")),
    ("0349_ai_gateway_jobs_write.sql", include_str!("../../../../../../migrations/postgres/holding-write/0349_ai_gateway_jobs_write.sql")),
    ("0350_ai_home_name_history_app_grant.sql", include_str!("../../../../../../migrations/postgres/holding-write/0350_ai_home_name_history_app_grant.sql")),
    ("0351_social_post_edit_uploads.sql", include_str!("../../../../../../migrations/postgres/holding-write/0351_social_post_edit_uploads.sql")),
    ("0352_payroll_review_schedule.sql", include_str!("../../../../../../migrations/postgres/holding-write/0352_payroll_review_schedule.sql")),
    ("0353_payroll_accounting_settlement.sql", include_str!("../../../../../../migrations/postgres/holding-write/0353_payroll_accounting_settlement.sql")),
    ("0354_payroll_statutory_remittances.sql", include_str!("../../../../../../migrations/postgres/holding-write/0354_payroll_statutory_remittances.sql")),
    ("0355_payroll_posting_mapping_version.sql", include_str!("../../../../../../migrations/postgres/holding-write/0355_payroll_posting_mapping_version.sql")),
    ("0356_payroll_finance_table_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0356_payroll_finance_table_grants.sql")),
    ("0357_payroll_cost_assignments.sql", include_str!("../../../../../../migrations/postgres/holding-write/0357_payroll_cost_assignments.sql")),
    ("0358_payroll_payment_retry.sql", include_str!("../../../../../../migrations/postgres/holding-write/0358_payroll_payment_retry.sql")),
    ("0359_people_work_contacts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0359_people_work_contacts.sql")),
    ("0360_position_gpo_tasks.sql", include_str!("../../../../../../migrations/postgres/holding-write/0360_position_gpo_tasks.sql")),
    ("0361_member_profiles.sql", include_str!("../../../../../../migrations/postgres/holding-write/0361_member_profiles.sql")),
    ("0362_member_profile_runtime_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0362_member_profile_runtime_grants.sql")),
    ("0363_organization_drafts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0363_organization_drafts.sql")),
    ("0364_organization_draft_baselines.sql", include_str!("../../../../../../migrations/postgres/holding-write/0364_organization_draft_baselines.sql")),
    ("0365_pos_daily_operations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0365_pos_daily_operations.sql")),
    ("0366_pos_receipt_backfill.sql", include_str!("../../../../../../migrations/postgres/holding-write/0366_pos_receipt_backfill.sql")),
    ("0900_work_cache_coverage.sql", include_str!("../../../../../../migrations/postgres/holding-write/0900_work_cache_coverage.sql")),
    ("0901_finance_approver_pms_module.sql", include_str!("../../../../../../migrations/postgres/holding-write/0901_finance_approver_pms_module.sql")),
    ("0902_pms_charge_corrections.sql", include_str!("../../../../../../migrations/postgres/holding-write/0902_pms_charge_corrections.sql")),
    ("0903_company_money_currency.sql", include_str!("../../../../../../migrations/postgres/holding-write/0903_company_money_currency.sql")),
    ("0904_money_company_invariants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0904_money_company_invariants.sql")),
    ("0905_pms_charge_correction_app_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0905_pms_charge_correction_app_grants.sql")),
    ("0906_hospitality_money_jobs_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0906_hospitality_money_jobs_grants.sql")),
    ("0907_hospitality_correction_jobs_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0907_hospitality_correction_jobs_grants.sql")),
    ("0908_pms_social_sources.sql", include_str!("../../../../../../migrations/postgres/holding-write/0908_pms_social_sources.sql")),
    ("0909_accounting_foundation.sql", include_str!("../../../../../../migrations/postgres/holding-write/0909_accounting_foundation.sql")),
    ("0910_accounting_review_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0910_accounting_review_evidence.sql")),
    ("0910_pms_cutover_import.sql", include_str!("../../../../../../migrations/postgres/holding-write/0910_pms_cutover_import.sql")),
    ("0911_pms_opening_trace.sql", include_str!("../../../../../../migrations/postgres/holding-write/0911_pms_opening_trace.sql")),
    ("0911_vat_register_and_filing.sql", include_str!("../../../../../../migrations/postgres/holding-write/0911_vat_register_and_filing.sql")),
    ("0912_posted_document_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0912_posted_document_evidence.sql")),
    ("0913_vat_register_application_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0913_vat_register_application_grants.sql")),
    ("0914_vat_correction_history.sql", include_str!("../../../../../../migrations/postgres/holding-write/0914_vat_correction_history.sql")),
    ("0915_legal_release_gates.sql", include_str!("../../../../../../migrations/postgres/holding-write/0915_legal_release_gates.sql")),
    ("0916_legal_executed_copies.sql", include_str!("../../../../../../migrations/postgres/holding-write/0916_legal_executed_copies.sql")),
    ("0917_legal_law_corpus.sql", include_str!("../../../../../../migrations/postgres/holding-write/0917_legal_law_corpus.sql")),
    ("0918_legal_runtime_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0918_legal_runtime_grants.sql")),
    ("0919_finance_ai_proposals.sql", include_str!("../../../../../../migrations/postgres/holding-write/0919_finance_ai_proposals.sql")),
    ("0920_finance_ai_runtime_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/0920_finance_ai_runtime_grants.sql")),
    ("0921_thai_payroll_adapter.sql", include_str!("../../../../../../migrations/postgres/holding-write/0921_thai_payroll_adapter.sql")),
    ("0922_daily_payroll_wages.sql", include_str!("../../../../../../migrations/postgres/holding-write/0922_daily_payroll_wages.sql")),
    ("0923_people_consumption_receipts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0923_people_consumption_receipts.sql")),
    ("0925_finance_asset_lifecycle.sql", include_str!("../../../../../../migrations/postgres/holding-write/0925_finance_asset_lifecycle.sql")),
    ("0926_refund_cash_carrying_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0926_refund_cash_carrying_evidence.sql")),
    ("0927_finance_reporting_lifecycle.sql", include_str!("../../../../../../migrations/postgres/holding-write/0927_finance_reporting_lifecycle.sql")),
    ("0928_payroll_review_exports_immutable.sql", include_str!("../../../../../../migrations/postgres/holding-write/0928_payroll_review_exports_immutable.sql")),
    ("0929_finance_invoice_line_versions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0929_finance_invoice_line_versions.sql")),
    ("0930_finance_thai_documents.sql", include_str!("../../../../../../migrations/postgres/holding-write/0930_finance_thai_documents.sql")),
    ("0931_payroll_issued_payslips.sql", include_str!("../../../../../../migrations/postgres/holding-write/0931_payroll_issued_payslips.sql")),
    ("0932_finance_withholding_remittance.sql", include_str!("../../../../../../migrations/postgres/holding-write/0932_finance_withholding_remittance.sql")),
    ("0933_payroll_draft_cancellation.sql", include_str!("../../../../../../migrations/postgres/holding-write/0933_payroll_draft_cancellation.sql")),
    ("0934_payroll_posted_adjustments.sql", include_str!("../../../../../../migrations/postgres/holding-write/0934_payroll_posted_adjustments.sql")),
    ("0935_payroll_recovery_handoffs.sql", include_str!("../../../../../../migrations/postgres/holding-write/0935_payroll_recovery_handoffs.sql")),
    ("0940_production_accounting_and_resources.sql", include_str!("../../../../../../migrations/postgres/holding-write/0940_production_accounting_and_resources.sql")),
    ("0941_production_lot_genealogy.sql", include_str!("../../../../../../migrations/postgres/holding-write/0941_production_lot_genealogy.sql")),
    ("0942_operational_asset_finance_links.sql", include_str!("../../../../../../migrations/postgres/holding-write/0942_operational_asset_finance_links.sql")),
    ("0943_commerce_return_carrying_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0943_commerce_return_carrying_evidence.sql")),
    ("0944_operational_inventory_consumption.sql", include_str!("../../../../../../migrations/postgres/holding-write/0944_operational_inventory_consumption.sql")),
    ("0945_maintenance_preventive_plans.sql", include_str!("../../../../../../migrations/postgres/holding-write/0945_maintenance_preventive_plans.sql")),
    ("0946_project_structure_and_handoffs.sql", include_str!("../../../../../../migrations/postgres/holding-write/0946_project_structure_and_handoffs.sql")),
    ("0947_commerce_functional_stock.sql", include_str!("../../../../../../migrations/postgres/holding-write/0947_commerce_functional_stock.sql")),
    ("0960_agent_runtime_lifecycle.sql", include_str!("../../../../../../migrations/postgres/holding-write/0960_agent_runtime_lifecycle.sql")),
    ("0961_support_typed_sources.sql", include_str!("../../../../../../migrations/postgres/holding-write/0961_support_typed_sources.sql")),
    ("0962_collaboration_source_types.sql", include_str!("../../../../../../migrations/postgres/holding-write/0962_collaboration_source_types.sql")),
    ("0963_operations_exceptions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0963_operations_exceptions.sql")),
    ("0964_brand_identity_lifecycle.sql", include_str!("../../../../../../migrations/postgres/holding-write/0964_brand_identity_lifecycle.sql")),
    ("0965_engineering_verification_contexts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0965_engineering_verification_contexts.sql")),
    ("0966_collaboration_maintenance_sources.sql", include_str!("../../../../../../migrations/postgres/holding-write/0966_collaboration_maintenance_sources.sql")),
    ("0967_legal_destruction_manifest.sql", include_str!("../../../../../../migrations/postgres/holding-write/0967_legal_destruction_manifest.sql")),
    ("0980_money_snapshot_reversals.sql", include_str!("../../../../../../migrations/postgres/holding-write/0980_money_snapshot_reversals.sql")),
    ("0981_pos_product_file_sources.sql", include_str!("../../../../../../migrations/postgres/holding-write/0981_pos_product_file_sources.sql")),
    ("0982_file_orphan_preservation.sql", include_str!("../../../../../../migrations/postgres/holding-write/0982_file_orphan_preservation.sql")),
    ("0983_file_preservation_integrity.sql", include_str!("../../../../../../migrations/postgres/holding-write/0983_file_preservation_integrity.sql")),
    ("0984_money_snapshot_carry.sql", include_str!("../../../../../../migrations/postgres/holding-write/0984_money_snapshot_carry.sql")),
    ("0985_pms_reviewed_price_backfill.sql", include_str!("../../../../../../migrations/postgres/holding-write/0985_pms_reviewed_price_backfill.sql")),
    ("0986_money_carry_allocations.sql", include_str!("../../../../../../migrations/postgres/holding-write/0986_money_carry_allocations.sql")),
    ("0987_finance_books_dimensions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0987_finance_books_dimensions.sql")),
    ("0988_finance_planning_editions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0988_finance_planning_editions.sql")),
    ("0989_finance_bank_collections.sql", include_str!("../../../../../../migrations/postgres/holding-write/0989_finance_bank_collections.sql")),
    ("0990_finance_company_tools.sql", include_str!("../../../../../../migrations/postgres/holding-write/0990_finance_company_tools.sql")),
    ("0991_finance_book_account_identity.sql", include_str!("../../../../../../migrations/postgres/holding-write/0991_finance_book_account_identity.sql")),
    ("0992_finance_book_opening_cutoff.sql", include_str!("../../../../../../migrations/postgres/holding-write/0992_finance_book_opening_cutoff.sql")),
    ("0993_finance_business_contracts.sql", include_str!("../../../../../../migrations/postgres/holding-write/0993_finance_business_contracts.sql")),
    ("0994_finance_book_adjustments.sql", include_str!("../../../../../../migrations/postgres/holding-write/0994_finance_book_adjustments.sql")),
    ("0995_finance_report_export_bytes.sql", include_str!("../../../../../../migrations/postgres/holding-write/0995_finance_report_export_bytes.sql")),
    ("0996_finance_instrument_lifecycle.sql", include_str!("../../../../../../migrations/postgres/holding-write/0996_finance_instrument_lifecycle.sql")),
    ("0997_finance_asset_policy_lifecycle.sql", include_str!("../../../../../../migrations/postgres/holding-write/0997_finance_asset_policy_lifecycle.sql")),
    ("0998_finance_expansion_cache_revisions.sql", include_str!("../../../../../../migrations/postgres/holding-write/0998_finance_expansion_cache_revisions.sql")),
    ("0999_finance_asset_disposal_policy_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/0999_finance_asset_disposal_policy_evidence.sql")),
    ("1000_finance_group_reporting_editions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1000_finance_group_reporting_editions.sql")),
    ("1001_finance_group_owned_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/1001_finance_group_owned_evidence.sql")),
    ("1002_finance_intercompany_document_pairs.sql", include_str!("../../../../../../migrations/postgres/holding-write/1002_finance_intercompany_document_pairs.sql")),
    ("1003_finance_acquisition_calculation_owner.sql", include_str!("../../../../../../migrations/postgres/holding-write/1003_finance_acquisition_calculation_owner.sql")),
    ("1004_finance_expansion_review_files.sql", include_str!("../../../../../../migrations/postgres/holding-write/1004_finance_expansion_review_files.sql")),
    ("1005_finance_due_drafts.sql", include_str!("../../../../../../migrations/postgres/holding-write/1005_finance_due_drafts.sql")),
    ("1006_finance_zero_usage_billing.sql", include_str!("../../../../../../migrations/postgres/holding-write/1006_finance_zero_usage_billing.sql")),
    ("1007_finance_billing_revision_history.sql", include_str!("../../../../../../migrations/postgres/holding-write/1007_finance_billing_revision_history.sql")),
    ("1008_finance_posted_billing_corrections.sql", include_str!("../../../../../../migrations/postgres/holding-write/1008_finance_posted_billing_corrections.sql")),
    ("1009_finance_billing_correction_integrity.sql", include_str!("../../../../../../migrations/postgres/holding-write/1009_finance_billing_correction_integrity.sql")),
    ("1010_finance_manual_draft_history.sql", include_str!("../../../../../../migrations/postgres/holding-write/1010_finance_manual_draft_history.sql")),
    ("1011_finance_asset_reviewed_carrying.sql", include_str!("../../../../../../migrations/postgres/holding-write/1011_finance_asset_reviewed_carrying.sql")),
    ("1012_finance_asset_reversal_dates.sql", include_str!("../../../../../../migrations/postgres/holding-write/1012_finance_asset_reversal_dates.sql")),
    ("1013_finance_collection_editions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1013_finance_collection_editions.sql")),
    ("1014_finance_acquisition_editions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1014_finance_acquisition_editions.sql")),
    ("1015_finance_closed_date_boundaries.sql", include_str!("../../../../../../migrations/postgres/holding-write/1015_finance_closed_date_boundaries.sql")),
    ("1016_pms_direct_booking.sql", include_str!("../../../../../../migrations/postgres/holding-write/1016_pms_direct_booking.sql")),
    ("1017_pms_booking_recovery.sql", include_str!("../../../../../../migrations/postgres/holding-write/1017_pms_booking_recovery.sql")),
    ("1018_pms_counter_receipt_guards.sql", include_str!("../../../../../../migrations/postgres/holding-write/1018_pms_counter_receipt_guards.sql")),
    ("1019_pms_counter_refund_recovery.sql", include_str!("../../../../../../migrations/postgres/holding-write/1019_pms_counter_refund_recovery.sql")),
    ("1020_people_evaluation.sql", include_str!("../../../../../../migrations/postgres/holding-write/1020_people_evaluation.sql")),
    ("1021_evaluation_pay_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/1021_evaluation_pay_evidence.sql")),
    ("1022_evaluation_role_period_history.sql", include_str!("../../../../../../migrations/postgres/holding-write/1022_evaluation_role_period_history.sql")),
    ("1023_evaluation_pay_draft_withdrawal.sql", include_str!("../../../../../../migrations/postgres/holding-write/1023_evaluation_pay_draft_withdrawal.sql")),
    ("1024_evaluation_history_actor.sql", include_str!("../../../../../../migrations/postgres/holding-write/1024_evaluation_history_actor.sql")),
    ("1025_evaluation_pay_review_reason.sql", include_str!("../../../../../../migrations/postgres/holding-write/1025_evaluation_pay_review_reason.sql")),
    ("1026_guest_accounts_and_hospitality_boundaries.sql", include_str!("../../../../../../migrations/postgres/holding-write/1026_guest_accounts_and_hospitality_boundaries.sql")),
    ("1027_hospitality_reversal_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/1027_hospitality_reversal_evidence.sql")),
    ("1028_pms_booking_pace_history.sql", include_str!("../../../../../../migrations/postgres/holding-write/1028_pms_booking_pace_history.sql")),
    ("1029_crm_guest_sharing_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/1029_crm_guest_sharing_authority.sql")),
    ("1030_pms_reservation_reference_reader.sql", include_str!("../../../../../../migrations/postgres/holding-write/1030_pms_reservation_reference_reader.sql")),
    ("1031_pms_guest_account_dependencies.sql", include_str!("../../../../../../migrations/postgres/holding-write/1031_pms_guest_account_dependencies.sql")),
    ("1032_pms_current_day_readers.sql", include_str!("../../../../../../migrations/postgres/holding-write/1032_pms_current_day_readers.sql")),
    ("1033_finance_sales_workspace.sql", include_str!("../../../../../../migrations/postgres/holding-write/1033_finance_sales_workspace.sql")),
    ("1034_service_credit_company_scope.sql", include_str!("../../../../../../migrations/postgres/holding-write/1034_service_credit_company_scope.sql")),
    ("1035_pms_stay_command_dependencies.sql", include_str!("../../../../../../migrations/postgres/holding-write/1035_pms_stay_command_dependencies.sql")),
    ("1036_pms_booking_history_cache_lock_order.sql", include_str!("../../../../../../migrations/postgres/holding-write/1036_pms_booking_history_cache_lock_order.sql")),
    ("1037_pms_pos_source_dependencies.sql", include_str!("../../../../../../migrations/postgres/holding-write/1037_pms_pos_source_dependencies.sql")),
    ("1038_pms_property_cache_counters.sql", include_str!("../../../../../../migrations/postgres/holding-write/1038_pms_property_cache_counters.sql")),
    ("1039_transaction_local_command_assertions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1039_transaction_local_command_assertions.sql")),
    ("1040_command_receipt_hash_partitions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1040_command_receipt_hash_partitions.sql")),
    ("1041_pms_upgrade_periods_pending_group_claims.sql", include_str!("../../../../../../migrations/postgres/holding-write/1041_pms_upgrade_periods_pending_group_claims.sql")),
    ("1042_people_external_access.sql", include_str!("../../../../../../migrations/postgres/holding-write/1042_people_external_access.sql")),
    ("1043_people_attribute_definition_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/1043_people_attribute_definition_authority.sql")),
    ("1044_company_package_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/1044_company_package_grants.sql")),
    ("1045_company_package_change_sets.sql", include_str!("../../../../../../migrations/postgres/holding-write/1045_company_package_change_sets.sql")),
    ("1046_company_package_review_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/1046_company_package_review_evidence.sql")),
    ("1047_company_package_history_rights.sql", include_str!("../../../../../../migrations/postgres/holding-write/1047_company_package_history_rights.sql")),
    ("1048_service_intake_cases.sql", include_str!("../../../../../../migrations/postgres/holding-write/1048_service_intake_cases.sql")),
    ("1049_legal_retention_execution_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/1049_legal_retention_execution_authority.sql")),
    ("1050_sales_notification_execution_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/1050_sales_notification_execution_authority.sql")),
    ("1051_sales_notification_reconciliations.sql", include_str!("../../../../../../migrations/postgres/holding-write/1051_sales_notification_reconciliations.sql")),
    ("1052_work_routine_execution_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/1052_work_routine_execution_authority.sql")),
    ("1053_customer_portal_support_responses.sql", include_str!("../../../../../../migrations/postgres/holding-write/1053_customer_portal_support_responses.sql")),
    ("1054_calendar_reminder_execution_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/1054_calendar_reminder_execution_authority.sql")),
    ("1055_finance_service_no_charge_confirmation.sql", include_str!("../../../../../../migrations/postgres/holding-write/1055_finance_service_no_charge_confirmation.sql")),
    ("1056_company_service_return_refunds.sql", include_str!("../../../../../../migrations/postgres/holding-write/1056_company_service_return_refunds.sql")),
    ("1057_refund_bank_evidence_consumption.sql", include_str!("../../../../../../migrations/postgres/holding-write/1057_refund_bank_evidence_consumption.sql")),
    ("1058_initial_physical_stock_count_source.sql", include_str!("../../../../../../migrations/postgres/holding-write/1058_initial_physical_stock_count_source.sql")),
    ("1059_manufacturing_initial_physical_stock_count_source.sql", include_str!("../../../../../../migrations/postgres/holding-write/1059_manufacturing_initial_physical_stock_count_source.sql")),
    ("1060_manufacturing_existing_posting_confirmation.sql", include_str!("../../../../../../migrations/postgres/holding-write/1060_manufacturing_existing_posting_confirmation.sql")),
    ("1061_pos_initial_physical_stock_count_source.sql", include_str!("../../../../../../migrations/postgres/holding-write/1061_pos_initial_physical_stock_count_source.sql")),
    ("1062_service_parts_initial_physical_stock.sql", include_str!("../../../../../../migrations/postgres/holding-write/1062_service_parts_initial_physical_stock.sql")),
    ("1063_project_worker_startup_source.sql", include_str!("../../../../../../migrations/postgres/holding-write/1063_project_worker_startup_source.sql")),
    ("1064_learning_worker_startup_source.sql", include_str!("../../../../../../migrations/postgres/holding-write/1064_learning_worker_startup_source.sql")),
    ("1065_support_ticket_portal.sql", include_str!("../../../../../../migrations/postgres/holding-write/1065_support_ticket_portal.sql")),
    ("1066_payroll_other_liability_remittances.sql", include_str!("../../../../../../migrations/postgres/holding-write/1066_payroll_other_liability_remittances.sql")),
    ("1067_payroll_final_pay_cancelled_parent_closure.sql", include_str!("../../../../../../migrations/postgres/holding-write/1067_payroll_final_pay_cancelled_parent_closure.sql")),
    ("1068_company_service_refund_bounded_join_planning.sql", include_str!("../../../../../../migrations/postgres/holding-write/1068_company_service_refund_bounded_join_planning.sql")),
    ("1069_finance_sales_standalone_invoice_source.sql", include_str!("../../../../../../migrations/postgres/holding-write/1069_finance_sales_standalone_invoice_source.sql")),
    ("1070_finance_sales_standalone_evidence_indexes.sql", include_str!("../../../../../../migrations/postgres/holding-write/1070_finance_sales_standalone_evidence_indexes.sql")),
    ("1071_customer_portal_invitations.sql", include_str!("../../../../../../migrations/postgres/holding-write/1071_customer_portal_invitations.sql")),
    ("1072_people_relationship_authority.sql", include_str!("../../../../../../migrations/postgres/holding-write/1072_people_relationship_authority.sql")),
    ("1073_holding_workspace_route_slugs.sql", include_str!("../../../../../../migrations/postgres/holding-write/1073_holding_workspace_route_slugs.sql")),
    ("1074_native_directory_observation_provenance.sql", include_str!("../../../../../../migrations/postgres/holding-write/1074_native_directory_observation_provenance.sql")),
    ("1075_native_directory_principal_provenance.sql", include_str!("../../../../../../migrations/postgres/holding-write/1075_native_directory_principal_provenance.sql")),
    ("1076_finance_manual_draft_receipt_links.sql", include_str!("../../../../../../migrations/postgres/holding-write/1076_finance_manual_draft_receipt_links.sql")),
    ("1077_service_count_runtime_ownership.sql", include_str!("../../../../../../migrations/postgres/holding-write/1077_service_count_runtime_ownership.sql")),
    ("1078_field_files_runtime_ownership.sql", include_str!("../../../../../../migrations/postgres/holding-write/1078_field_files_runtime_ownership.sql")),
    ("1079_field_upload_publication_pins.sql", include_str!("../../../../../../migrations/postgres/holding-write/1079_field_upload_publication_pins.sql")),
    ("1080_native_field_outbox_runtime.sql", include_str!("../../../../../../migrations/postgres/holding-write/1080_native_field_outbox_runtime.sql")),
    ("1081_field_support_collaboration_outbox.sql", include_str!("../../../../../../migrations/postgres/holding-write/1081_field_support_collaboration_outbox.sql")),
    ("1082_native_field_files_outbox.sql", include_str!("../../../../../../migrations/postgres/holding-write/1082_native_field_files_outbox.sql")),
    ("1083_native_field_push_partition.sql", include_str!("../../../../../../migrations/postgres/holding-write/1083_native_field_push_partition.sql")),
    ("1084_native_field_customer_outbox.sql", include_str!("../../../../../../migrations/postgres/holding-write/1084_native_field_customer_outbox.sql")),
    ("1085_native_field_reservation_alerts.sql", include_str!("../../../../../../migrations/postgres/holding-write/1085_native_field_reservation_alerts.sql")),
    ("1086_native_field_inbox_state.sql", include_str!("../../../../../../migrations/postgres/holding-write/1086_native_field_inbox_state.sql")),
    ("1087_native_field_linked_inbox_state.sql", include_str!("../../../../../../migrations/postgres/holding-write/1087_native_field_linked_inbox_state.sql")),
    ("1088_native_field_support_notifications.sql", include_str!("../../../../../../migrations/postgres/holding-write/1088_native_field_support_notifications.sql")),
    ("1089_native_service_count_notifications.sql", include_str!("../../../../../../migrations/postgres/holding-write/1089_native_service_count_notifications.sql")),
    ("1090_native_service_invoice_post.sql", include_str!("../../../../../../migrations/postgres/holding-write/1090_native_service_invoice_post.sql")),
    ("1091_native_service_invoice_outbox.sql", include_str!("../../../../../../migrations/postgres/holding-write/1091_native_service_invoice_outbox.sql")),
    ("1092_native_service_receipt_writers.sql", include_str!("../../../../../../migrations/postgres/holding-write/1092_native_service_receipt_writers.sql")),
    ("1093_native_service_receipt_files_jobs.sql", include_str!("../../../../../../migrations/postgres/holding-write/1093_native_service_receipt_files_jobs.sql")),
    ("1094_native_service_invoice_flow.sql", include_str!("../../../../../../migrations/postgres/holding-write/1094_native_service_invoice_flow.sql")),
    ("1095_native_service_prerequisite_jobs.sql", include_str!("../../../../../../migrations/postgres/holding-write/1095_native_service_prerequisite_jobs.sql")),
    ("1096_native_service_no_charge.sql", include_str!("../../../../../../migrations/postgres/holding-write/1096_native_service_no_charge.sql")),
    ("1097_native_field_journal_flow.sql", include_str!("../../../../../../migrations/postgres/holding-write/1097_native_field_journal_flow.sql")),
    ("1098_native_field_executive_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/1098_native_field_executive_evidence.sql")),
    ("1099_pos_posting_deferred_journal.sql", include_str!("../../../../../../migrations/postgres/holding-write/1099_pos_posting_deferred_journal.sql")),
    ("1100_finance_invoice_source_version.sql", include_str!("../../../../../../migrations/postgres/holding-write/1100_finance_invoice_source_version.sql")),
    ("1101_procurement_bill_match_repair.sql", include_str!("../../../../../../migrations/postgres/holding-write/1101_procurement_bill_match_repair.sql")),
    ("1102_native_benefits_executive_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/1102_native_benefits_executive_evidence.sql")),
    ("1103_company_plugin_installations.sql", include_str!("../../../../../../migrations/postgres/holding-write/1103_company_plugin_installations.sql")),
    ("1104_pos_catalog_schedule.sql", include_str!("../../../../../../migrations/postgres/holding-write/1104_pos_catalog_schedule.sql")),
    ("1105_pos_service_charge_policy.sql", include_str!("../../../../../../migrations/postgres/holding-write/1105_pos_service_charge_policy.sql")),
    ("1106_pos_stripe_provider_profile.sql", include_str!("../../../../../../migrations/postgres/holding-write/1106_pos_stripe_provider_profile.sql")),
    ("1107_installation_pairs.sql", include_str!("../../../../../../migrations/postgres/holding-write/1107_installation_pairs.sql")),
    ("1108_supplementary_menus.sql", include_str!("../../../../../../migrations/postgres/holding-write/1108_supplementary_menus.sql")),
    ("1109_installation_pair_app_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/1109_installation_pair_app_grants.sql")),
    ("1110_ai_provider_local_preset.sql", include_str!("../../../../../../migrations/postgres/holding-write/1110_ai_provider_local_preset.sql")),
    ("1111_supplementary_menu_generation_drafts.sql", include_str!("../../../../../../migrations/postgres/holding-write/1111_supplementary_menu_generation_drafts.sql")),
    ("1112_installation_pair_field_dispositions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1112_installation_pair_field_dispositions.sql")),
    ("1113_installation_pair_commands.sql", include_str!("../../../../../../migrations/postgres/holding-write/1113_installation_pair_commands.sql")),
    ("1114_menu_form_submissions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1114_menu_form_submissions.sql")),
    ("1115_installation_pair_detach_successor_proofs.sql", include_str!("../../../../../../migrations/postgres/holding-write/1115_installation_pair_detach_successor_proofs.sql")),
    ("1116_installation_pair_field_revocations.sql", include_str!("../../../../../../migrations/postgres/holding-write/1116_installation_pair_field_revocations.sql")),
    ("1117_local_ai_funding.sql", include_str!("../../../../../../migrations/postgres/holding-write/1117_local_ai_funding.sql")),
    ("1118_menu_form_submission_edit.sql", include_str!("../../../../../../migrations/postgres/holding-write/1118_menu_form_submission_edit.sql")),
    ("1119_menu_form_submission_placement.sql", include_str!("../../../../../../migrations/postgres/holding-write/1119_menu_form_submission_placement.sql")),
    ("1120_installation_pair_command_callers.sql", include_str!("../../../../../../migrations/postgres/holding-write/1120_installation_pair_command_callers.sql")),
    ("1121_deployment_editions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1121_deployment_editions.sql")),
    ("1122_installation_pair_command_targets.sql", include_str!("../../../../../../migrations/postgres/holding-write/1122_installation_pair_command_targets.sql")),
    ("1123_quality_spec_version_step.sql", include_str!("../../../../../../migrations/postgres/holding-write/1123_quality_spec_version_step.sql")),
    ("1124_installation_pair_field_sharing_fresh_until_not_null.sql", include_str!("../../../../../../migrations/postgres/holding-write/1124_installation_pair_field_sharing_fresh_until_not_null.sql")),
    ("1125_talent_module_permission.sql", include_str!("../../../../../../migrations/postgres/holding-write/1125_talent_module_permission.sql")),
    ("1126_installation_pair_field_sharing_fresh_until_backfill.sql", include_str!("../../../../../../migrations/postgres/holding-write/1126_installation_pair_field_sharing_fresh_until_backfill.sql")),
    ("1127_default_workflow_selection.sql", include_str!("../../../../../../migrations/postgres/holding-write/1127_default_workflow_selection.sql")),
    ("1128_workflow_graph_revisions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1128_workflow_graph_revisions.sql")),
    ("1129_workflow_graph_runs.sql", include_str!("../../../../../../migrations/postgres/holding-write/1129_workflow_graph_runs.sql")),
    ("1130_workspace_revisions.sql", include_str!("../../../../../../migrations/postgres/holding-write/1130_workspace_revisions.sql")),
    ("1131_graph_timers.sql", include_str!("../../../../../../migrations/postgres/holding-write/1131_graph_timers.sql")),
    ("1132_graph_migration.sql", include_str!("../../../../../../migrations/postgres/holding-write/1132_graph_migration.sql")),
    ("1133_graph_dispatch.sql", include_str!("../../../../../../migrations/postgres/holding-write/1133_graph_dispatch.sql")),
    ("1135_graph_branch.sql", include_str!("../../../../../../migrations/postgres/holding-write/1135_graph_branch.sql")),
    ("1136_graph_join.sql", include_str!("../../../../../../migrations/postgres/holding-write/1136_graph_join.sql")),
    ("1137_workspace_collection.sql", include_str!("../../../../../../migrations/postgres/holding-write/1137_workspace_collection.sql")),
    ("1138_graph_branch_steps.sql", include_str!("../../../../../../migrations/postgres/holding-write/1138_graph_branch_steps.sql")),
    ("1139_workspace_query_permission.sql", include_str!("../../../../../../migrations/postgres/holding-write/1139_workspace_query_permission.sql")),
    ("1140_workspace_submission_permission.sql", include_str!("../../../../../../migrations/postgres/holding-write/1140_workspace_submission_permission.sql")),
    ("1141_graph_subflow_steps.sql", include_str!("../../../../../../migrations/postgres/holding-write/1141_graph_subflow_steps.sql")),
    ("1142_workspace_activation_grant_privileges.sql", include_str!("../../../../../../migrations/postgres/holding-write/1142_workspace_activation_grant_privileges.sql")),
    ("1143_crm_vip_reward_grants.sql", include_str!("../../../../../../migrations/postgres/holding-write/1143_crm_vip_reward_grants.sql")),
    ("1144_graph_branch_receipt_instance.sql", include_str!("../../../../../../migrations/postgres/holding-write/1144_graph_branch_receipt_instance.sql")),
    ("1145_graph_approvals.sql", include_str!("../../../../../../migrations/postgres/holding-write/1145_graph_approvals.sql")),
    ("1146_pms_linen_pools.sql", include_str!("../../../../../../migrations/postgres/holding-write/1146_pms_linen_pools.sql")),
    ("1147_agent_menu_approval.sql", include_str!("../../../../../../migrations/postgres/holding-write/1147_agent_menu_approval.sql")),
    ("1148_customer_portal_cancellation.sql", include_str!("../../../../../../migrations/postgres/holding-write/1148_customer_portal_cancellation.sql")),
    ("1149_talent_interview_schedule.sql", include_str!("../../../../../../migrations/postgres/holding-write/1149_talent_interview_schedule.sql")),
    ("1151_manufacturing_inventory_return.sql", include_str!("../../../../../../migrations/postgres/holding-write/1151_manufacturing_inventory_return.sql")),
    ("1152_ecommerce_sales_module_permission.sql", include_str!("../../../../../../migrations/postgres/holding-write/1152_ecommerce_sales_module_permission.sql")),
    ("1153_ecommerce_owner_delegation.sql", include_str!("../../../../../../migrations/postgres/holding-write/1153_ecommerce_owner_delegation.sql")),
    ("1154_pos_stripe_promptpay_provider_evidence.sql", include_str!("../../../../../../migrations/postgres/holding-write/1154_pos_stripe_promptpay_provider_evidence.sql")),
];
const HOLDING_READ_MIGRATIONS: &[(&str, &str)] = &[
    ("0001_baseline.sql", include_str!("../../../../../../migrations/postgres/holding-read/0001_baseline.sql")),
    ("0002_migration_receipts.sql", include_str!("../../../../../../migrations/postgres/holding-read/0002_migration_receipts.sql")),
    ("0003_work_projection_ledger.sql", include_str!("../../../../../../migrations/postgres/holding-read/0003_work_projection_ledger.sql")),
];
fn embedded_migrations(track: MigrationTrack) -> &'static [(&'static str, &'static str)] {
    match track {
        MigrationTrack::Control => CONTROL_MIGRATIONS,
        MigrationTrack::ControlRead => CONTROL_READ_MIGRATIONS,
        MigrationTrack::HoldingWrite => HOLDING_WRITE_MIGRATIONS,
        MigrationTrack::HoldingRead => HOLDING_READ_MIGRATIONS,
    }
}
pub async fn load_migrations(
    root: impl AsRef<Path>,
    track: MigrationTrack,
) -> Result<Vec<MigrationFile>, PersistenceError> {
    if !root.as_ref().is_absolute() {
        return Err(PersistenceError::new("ABSOLUTE_MIGRATION_ROOT_REQUIRED"));
    }
    let entries = embedded_migrations(track);
    let mut migrations = Vec::with_capacity(entries.len());
    for (name, sql) in entries {
        migrations.push(MigrationFile::from_sql(*name, *sql)?);
    }
    migrations.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(migrations)
}
fn allowed_predecessor(track: MigrationTrack, file: &MigrationFile, old: &str) -> bool {
    track == MigrationTrack::HoldingWrite
        && match file.name.as_str() {
            "0041_leave_self_service.sql" => {
                old == "fb926c55f087b296c11f0f3356a32c2473bd3c56ea13834f25f186564da9038a"
                    && file.checksum
                        == "0b964e468801e0d410cbcce5e1b8f5d3c4cc85d095d51ec38feaa0d6844e007e"
            }
            "0293_executive_evidence.sql" => {
                old == "250b2bbc409499b500d4dfc3b667c3e9bd849a15d04749cf3047c804563790e9"
                    && file.checksum
                        == "d713f4a01ef10cee409bc5a6cc40471154691a4d98903539cc698bf0bfd3964b"
            }
            _ => false,
        }
}
pub async fn migrate_database(
    pool: &DatabasePool,
    track: MigrationTrack,
    files: &[MigrationFile],
) -> Result<MigrationRun, PersistenceError> {
    let mut ordered: Vec<_> = files.iter().collect();
    ordered.sort_by(|a, b| a.name.cmp(&b.name));
    if ordered.windows(2).any(|pair| pair[0].name == pair[1].name) {
        return Err(PersistenceError::new("DUPLICATE_MIGRATION_NAME"));
    }
    let mut lease = SessionLease::acquire(pool).await?;
    sqlx::query("SELECT pg_advisory_lock($1::bigint)")
        .bind(MIGRATION_LOCK_KEY)
        .execute(lease.connection())
        .await?;
    let result=async {
        sqlx::query("CREATE TABLE IF NOT EXISTS erpx_migrations(name TEXT PRIMARY KEY,checksum TEXT NOT NULL,applied_at TIMESTAMPTZ NOT NULL DEFAULT now())").execute(lease.connection()).await?;
        let mut run=MigrationRun{applied:0,skipped:0};
        for file in ordered {
            let previous:Option<String>=sqlx::query_scalar("SELECT checksum FROM erpx_migrations WHERE name=$1").bind(&file.name).fetch_optional(lease.connection()).await?;
            if let Some(previous)=previous {
                if previous!=file.checksum && !allowed_predecessor(track,file,&previous) { return Err(PersistenceError::new("MIGRATION_CHANGED").with_context(format!("{}:{}",track.as_str(),file.name))); }
                run.skipped+=1; continue;
            }
            let mut tx=lease.connection().begin().await?;
            // Only reviewed repository migration bytes enter this audited unprepared path.
            // Preserve PL/pgSQL bodies and whole-file transaction atomicity; no semicolon splitting.
            sqlx::raw_sql(AssertSqlSafe(file.sql.as_str())).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO erpx_migrations(name,checksum) VALUES($1,$2)").bind(&file.name).bind(&file.checksum).execute(&mut *tx).await?;
            tx.commit().await?;
            run.applied+=1;
        }
        if track==MigrationTrack::HoldingWrite && sqlx::query_scalar::<_,bool>("SELECT to_regprocedure('ensure_work_cache_coverage()') IS NOT NULL").fetch_one(lease.connection()).await? {
            sqlx::query("SELECT ensure_work_cache_coverage()").execute(lease.connection()).await?;
        }
        Ok(run)
    }.await;
    match sqlx::query_scalar::<_, bool>("SELECT pg_advisory_unlock($1::bigint)")
        .bind(MIGRATION_LOCK_KEY)
        .fetch_one(lease.connection())
        .await
    {
        Ok(true) => lease.dirty = false,
        _ => return Err(PersistenceError::new("MIGRATION_UNLOCK_FAILED")),
    }
    result
}

fn status_from_receipts(
    track: MigrationTrack,
    files: &[MigrationFile],
    receipts: &[(String, String)],
) -> MigrationStatus {
    let mut applied = 0usize;
    let mut pending = Vec::new();
    let mut latest_applied: Option<&str> = None;
    for file in files {
        let exact = receipts.iter().any(|(name, checksum)| {
            name == &file.name
                && (checksum.is_empty()
                    || checksum == &file.checksum
                    || allowed_predecessor(track, file, checksum))
        });
        if exact {
            applied += 1;
            if latest_applied.is_none_or(|latest| file.name.as_str() > latest) {
                latest_applied = Some(file.name.as_str());
            }
        } else {
            pending.push(file.name.clone());
        }
    }
    pending.sort();
    MigrationStatus {
        track,
        applied,
        pending,
        latest_applied: latest_applied.map(str::to_owned),
    }
}
pub async fn inspect_migrations(
    pool: &DatabasePool,
    track: MigrationTrack,
    files: &[MigrationFile],
) -> Result<MigrationStatus, PersistenceError> {
    let receipts: Vec<(String, String)> =
        match sqlx::query_as::<sqlx::Postgres, (String, String)>(
            "SELECT name,checksum FROM erpx_migration_receipts() ORDER BY name",
        )
        .fetch_all(pool.raw())
        .await
        {
            Ok(receipts) => receipts,
            Err(error) => {
                let error = PersistenceError::from(error);
                if error.sql_state() == Some("42703") {
                    match sqlx::query_scalar::<_, String>(
                        "SELECT name FROM erpx_migration_receipts() ORDER BY name",
                    )
                    .fetch_all(pool.raw())
                    .await
                    {
                        Ok(names) => names
                            .into_iter()
                            .map(|name| (name, String::new()))
                            .collect(),
                        Err(error) => return Err(PersistenceError::from(error)),
                    }
                } else if !matches!(error.sql_state(), Some("42P01" | "42883")) {
                    return Err(error);
                } else if sqlx::query_scalar::<_, bool>(
                    "SELECT to_regclass('public.erpx_migrations') IS NOT NULL",
                )
                .fetch_one(pool.raw())
                .await?
                {
                    return Err(PersistenceError::new("MIGRATION_RECEIPTS_UNAVAILABLE"));
                } else {
                    Vec::new()
                }
            }
        };
    Ok(status_from_receipts(track, files, &receipts))
}

fn inventory_len(files: &[MigrationFile]) -> Result<usize, PersistenceError> {
    if files.is_empty() || files.len() > 2048 {
        return Err(PersistenceError::new("MIGRATION_INVENTORY_INVALID"));
    }
    Ok(files.len())
}
fn ordered_files(files: &[MigrationFile]) -> Result<Vec<&MigrationFile>, PersistenceError> {
    inventory_len(files)?;
    let mut ordered: Vec<&MigrationFile> = files.iter().collect();
    ordered.sort_by(|a, b| a.name.cmp(&b.name));
    if ordered.windows(2).any(|pair| pair[0].name == pair[1].name) {
        return Err(PersistenceError::new("MIGRATION_INVENTORY_INVALID"));
    }
    Ok(ordered)
}
fn preflight_core(
    track: MigrationTrack,
    files: &[MigrationFile],
    receipts: &[(String, String)],
    exact_checksums: bool,
    require_all: bool,
) -> Result<MigrationPreflight, PersistenceError> {
    let ordered = ordered_files(files)?;
    let mut by_name: BTreeMap<String, &MigrationFile> = BTreeMap::new();
    for file in &ordered {
        by_name.insert(file.name.clone(), file);
    }
    let mut receipt_map: BTreeMap<String, String> = BTreeMap::new();
    for (name, checksum) in receipts {
        if receipt_map.insert(name.clone(), checksum.clone()).is_some() {
            return Err(PersistenceError::new("DUPLICATE_MIGRATION_RECEIPT")
                .with_context(format!("{}:{name}", track.as_str())));
        }
    }
    for (name, checksum) in &receipt_map {
        let Some(file) = by_name.get(name).copied() else {
            return Err(PersistenceError::new("MIGRATION_UNKNOWN_FUTURE")
                .with_context(format!("{}:{name}", track.as_str())));
        };
        if checksum != &file.checksum
            && (exact_checksums || !allowed_predecessor(track, file, checksum))
        {
            return Err(PersistenceError::new("MIGRATION_CHANGED")
                .with_context(format!("{}:{name}", track.as_str())));
        }
    }
    let mut applied = 0usize;
    let mut pending: Vec<String> = Vec::new();
    let mut gap = false;
    for file in &ordered {
        if receipt_map.contains_key(&file.name) {
            if gap {
                return Err(PersistenceError::new("MIGRATION_GAP")
                    .with_context(format!("{}:{}", track.as_str(), file.name)));
            }
            applied += 1;
        } else {
            gap = true;
            pending.push(file.name.clone());
        }
    }
    if require_all && !pending.is_empty() {
        return Err(PersistenceError::new("MIGRATION_RESTORE_INCOMPLETE")
            .with_context(format!("{}:{}", track.as_str(), pending[0])));
    }
    Ok(MigrationPreflight {
        track,
        applied,
        pending,
        receipts: receipt_map.len(),
    })
}
pub fn preflight_from_receipts(
    track: MigrationTrack,
    files: &[MigrationFile],
    receipts: &[(String, String)],
) -> Result<MigrationPreflight, PersistenceError> {
    preflight_core(track, files, receipts, false, false)
}
pub fn validate_restore_from_receipts(
    track: MigrationTrack,
    files: &[MigrationFile],
    receipts: &[(String, String)],
) -> Result<MigrationPreflight, PersistenceError> {
    preflight_core(track, files, receipts, true, true)
}
fn predecessor_ordered<'a>(
    track: MigrationTrack,
    current: &[MigrationFile],
    previous: &'a [MigrationFile],
) -> Result<Vec<&'a MigrationFile>, PersistenceError> {
    let ordered_current = ordered_files(current)?;
    let ordered_previous = ordered_files(previous)?;
    if ordered_previous.len() >= ordered_current.len() {
        return Err(PersistenceError::new("MIGRATION_NOT_PREDECESSOR"));
    }
    for (prev, curr) in ordered_previous.iter().zip(ordered_current.iter()) {
        if prev.name != curr.name
            || (prev.checksum != curr.checksum
                && !allowed_predecessor(track, curr, &prev.checksum))
        {
            return Err(PersistenceError::new("MIGRATION_NOT_PREDECESSOR")
                .with_context(format!("{}:{}", track.as_str(), prev.name)));
        }
    }
    Ok(ordered_previous)
}
pub fn validate_n_minus_1_from_receipts(
    track: MigrationTrack,
    current_files: &[MigrationFile],
    previous_files: &[MigrationFile],
    receipts: &[(String, String)],
) -> Result<MigrationPreflight, PersistenceError> {
    predecessor_ordered(track, current_files, previous_files)?;
    preflight_core(track, previous_files, receipts, false, false)
}
async fn fetch_receipts(
    pool: &DatabasePool,
    limit: usize,
) -> Result<Vec<(String, String)>, PersistenceError> {
    let limit = i64::try_from(limit)
        .map_err(|_| PersistenceError::new("MIGRATION_INVENTORY_INVALID"))?;
    match sqlx::query_as::<sqlx::Postgres, (String, String)>(
        "SELECT name,checksum FROM erpx_migration_receipts() ORDER BY name LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool.raw())
    .await
    {
        Ok(receipts) => Ok(receipts),
        Err(error) => {
            let error = PersistenceError::from(error);
            if error.sql_state() == Some("42703") {
                return match sqlx::query_scalar::<_, String>(
                    "SELECT name FROM erpx_migration_receipts() ORDER BY name LIMIT $1",
                )
                .bind(limit)
                .fetch_all(pool.raw())
                .await
                {
                    Ok(names) => Ok(names
                        .into_iter()
                        .map(|name| (name, String::new()))
                        .collect()),
                    Err(error) => Err(PersistenceError::from(error)),
                };
            }
            if !matches!(error.sql_state(), Some("42P01" | "42883")) {
                return Err(error);
            }
            if sqlx::query_scalar::<_, bool>(
                "SELECT to_regclass('public.erpx_migrations') IS NOT NULL",
            )
            .fetch_one(pool.raw())
            .await?
            {
                return Err(PersistenceError::new("MIGRATION_RECEIPTS_UNAVAILABLE"));
            }
            Ok(Vec::new())
        }
    }
}
pub async fn preflight_migrations(
    pool: &DatabasePool,
    track: MigrationTrack,
    files: &[MigrationFile],
) -> Result<MigrationPreflight, PersistenceError> {
    let count = inventory_len(files)?;
    let receipts = fetch_receipts(pool, count + 1).await?;
    preflight_from_receipts(track, files, &receipts)
}
pub async fn validate_restore_migrations(
    pool: &DatabasePool,
    track: MigrationTrack,
    files: &[MigrationFile],
) -> Result<MigrationPreflight, PersistenceError> {
    let count = inventory_len(files)?;
    let receipts = fetch_receipts(pool, count + 1).await?;
    validate_restore_from_receipts(track, files, &receipts)
}
pub async fn validate_n_minus_1_migrations(
    pool: &DatabasePool,
    track: MigrationTrack,
    current_files: &[MigrationFile],
    previous_files: &[MigrationFile],
) -> Result<MigrationPreflight, PersistenceError> {
    let previous = predecessor_ordered(track, current_files, previous_files)?;
    let receipts = fetch_receipts(pool, previous.len() + 1).await?;
    validate_n_minus_1_from_receipts(track, current_files, previous_files, &receipts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> MigrationFile {
        MigrationFile::from_sql(name, format!("-- {name}
")).unwrap()
    }

    fn receipt(file: &MigrationFile) -> (String, String) {
        (file.name.clone(), file.checksum.clone())
    }

    #[test]
    fn exact_receipts_only_count_toward_the_track() {
        let first = file("0001_baseline.sql");
        let second = file("0002_next.sql");
        let status = status_from_receipts(
            MigrationTrack::ControlRead,
            &[first.clone(), second.clone()],
            &[
                receipt(&first),
                ("0002_next.sql".to_owned(), "0".repeat(64)),
                ("9999_stray.sql".to_owned(), "1".repeat(64)),
            ],
        );
        assert_eq!(status.applied, 1);
        assert_eq!(status.pending, vec!["0002_next.sql".to_owned()]);
        assert_eq!(status.latest_applied.as_deref(), Some("0001_baseline.sql"));
    }

    #[test]
    fn same_name_different_checksum_is_pending_not_applied() {
        let read_baseline = file("0001_baseline.sql");
        let status = status_from_receipts(
            MigrationTrack::ControlRead,
            &[read_baseline],
            &[("0001_baseline.sql".to_owned(), "f".repeat(64))],
        );
        assert_eq!(status.applied, 0);
        assert_eq!(status.pending, vec!["0001_baseline.sql".to_owned()]);
        assert_eq!(status.latest_applied, None);
    }

    #[test]
    fn allowed_predecessor_counts_as_applied() {
        let predecessor = MigrationFile {
            name: "0041_leave_self_service.sql".to_owned(),
            sql: String::new(),
            checksum: "0b964e468801e0d410cbcce5e1b8f5d3c4cc85d095d51ec38feaa0d6844e007e"
                .to_owned(),
        };
        let status = status_from_receipts(
            MigrationTrack::HoldingWrite,
            &[predecessor],
            &[(
                "0041_leave_self_service.sql".to_owned(),
                "fb926c55f087b296c11f0f3356a32c2473bd3c56ea13834f25f186564da9038a".to_owned(),
            )],
        );
        assert_eq!(status.applied, 1);
        assert!(status.pending.is_empty());
        assert_eq!(
            status.latest_applied.as_deref(),
            Some("0041_leave_self_service.sql")
        );
    }

    #[test]
    fn stray_receipts_never_inflate_applied() {
        let only = file("0001_baseline.sql");
        let mut receipts = vec![receipt(&only)];
        for index in 0..50 {
            receipts.push((format!("{index:04}_stray.sql"), "a".repeat(64)));
        }
        let status = status_from_receipts(MigrationTrack::Control, &[only], &receipts);
        assert_eq!(status.applied, 1);
        let empty = status_from_receipts(MigrationTrack::Control, &[file("0001_baseline.sql")], &[]);
        assert_eq!(empty.applied, 0);
        assert_eq!(empty.pending, vec!["0001_baseline.sql".to_owned()]);
        assert_eq!(empty.latest_applied, None);
    }

    #[test]
    fn preflight_accepts_exact_prefix() {
        let files = [
            file("0001_baseline.sql"),
            file("0002_next.sql"),
            file("0003_tail.sql"),
        ];
        let receipts = vec![receipt(&files[0]), receipt(&files[1])];
        let preflight =
            preflight_from_receipts(MigrationTrack::Control, &files, &receipts).unwrap();
        assert_eq!(preflight.applied, 2);
        assert_eq!(preflight.receipts, 2);
        assert_eq!(preflight.pending, vec!["0003_tail.sql".to_owned()]);
        let fresh =
            preflight_from_receipts(MigrationTrack::Control, &files, &[]).unwrap();
        assert_eq!(fresh.applied, 0);
        assert_eq!(fresh.pending.len(), 3);
    }

    #[test]
    fn preflight_rejects_unknown_future_receipt() {
        let files = [file("0001_baseline.sql")];
        let receipts = vec![
            receipt(&files[0]),
            ("9999_future.sql".to_owned(), "1".repeat(64)),
        ];
        let err = preflight_from_receipts(MigrationTrack::Control, &files, &receipts)
            .unwrap_err();
        assert_eq!(err.code, "MIGRATION_UNKNOWN_FUTURE");
    }

    #[test]
    fn preflight_rejects_altered_checksum_and_gap() {
        let files = [
            file("0001_baseline.sql"),
            file("0002_next.sql"),
            file("0003_tail.sql"),
        ];
        let altered = vec![(
            "0001_baseline.sql".to_owned(),
            "0".repeat(64),
        )];
        let err = preflight_from_receipts(MigrationTrack::Control, &files, &altered)
            .unwrap_err();
        assert_eq!(err.code, "MIGRATION_CHANGED");
        let gapped = vec![receipt(&files[2])];
        let err = preflight_from_receipts(MigrationTrack::Control, &files, &gapped)
            .unwrap_err();
        assert_eq!(err.code, "MIGRATION_GAP");
        let duplicated = vec![receipt(&files[0]), receipt(&files[0])];
        let err = preflight_from_receipts(MigrationTrack::Control, &files, &duplicated)
            .unwrap_err();
        assert_eq!(err.code, "DUPLICATE_MIGRATION_RECEIPT");
        let dup_files = [file("0001_baseline.sql"), file("0001_baseline.sql")];
        let err = preflight_from_receipts(MigrationTrack::Control, &dup_files, &[])
            .unwrap_err();
        assert_eq!(err.code, "MIGRATION_INVENTORY_INVALID");
    }

    #[test]
    fn preflight_accepts_allowed_predecessor_but_restore_rejects_it() {
        let predecessor = MigrationFile {
            name: "0041_leave_self_service.sql".to_owned(),
            sql: String::new(),
            checksum: "0b964e468801e0d410cbcce5e1b8f5d3c4cc85d095d51ec38feaa0d6844e007e"
                .to_owned(),
        };
        let receipts = vec![(
            "0041_leave_self_service.sql".to_owned(),
            "fb926c55f087b296c11f0f3356a32c2473bd3c56ea13834f25f186564da9038a".to_owned(),
        )];
        let files = [predecessor.clone()];
        let preflight =
            preflight_from_receipts(MigrationTrack::HoldingWrite, &files, &receipts)
                .unwrap();
        assert_eq!(preflight.applied, 1);
        let err = validate_restore_from_receipts(
            MigrationTrack::HoldingWrite,
            &files,
            &receipts,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_CHANGED");
    }

    #[test]
    fn restore_requires_exact_complete_inventory() {
        let files = [file("0001_baseline.sql"), file("0002_next.sql")];
        let complete: Vec<(String, String)> = files.iter().map(receipt).collect();
        let validated = validate_restore_from_receipts(
            MigrationTrack::ControlRead,
            &files,
            &complete,
        )
        .unwrap();
        assert_eq!(validated.applied, 2);
        assert!(validated.pending.is_empty());
        let partial = vec![receipt(&files[0])];
        let err = validate_restore_from_receipts(
            MigrationTrack::ControlRead,
            &files,
            &partial,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_RESTORE_INCOMPLETE");
        let mut future = complete.clone();
        future.push(("0003_future.sql".to_owned(), "2".repeat(64)));
        let err = validate_restore_from_receipts(
            MigrationTrack::ControlRead,
            &files,
            &future,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_UNKNOWN_FUTURE");
    }

    #[test]
    fn n_minus_1_requires_strict_prefix_and_previous_receipts_only() {
        let current = [
            file("0001_baseline.sql"),
            file("0002_next.sql"),
            file("0003_tail.sql"),
        ];
        let previous = [current[0].clone(), current[1].clone()];
        let receipts = vec![receipt(&current[0]), receipt(&current[1])];
        let preflight = validate_n_minus_1_from_receipts(
            MigrationTrack::Control,
            &current,
            &previous,
            &receipts,
        )
        .unwrap();
        assert_eq!(preflight.applied, 2);
        assert!(preflight.pending.is_empty());
        let beyond = vec![receipt(&current[0]), receipt(&current[2])];
        let err = validate_n_minus_1_from_receipts(
            MigrationTrack::Control,
            &current,
            &previous,
            &beyond,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_UNKNOWN_FUTURE");
        let err = validate_n_minus_1_from_receipts(
            MigrationTrack::Control,
            &current,
            &current,
            &receipts,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_NOT_PREDECESSOR");
        let diverged = [current[0].clone(), file("0002_other.sql")];
        let err = validate_n_minus_1_from_receipts(
            MigrationTrack::Control,
            &current,
            &diverged,
            &receipts,
        )
        .unwrap_err();
        assert_eq!(err.code, "MIGRATION_NOT_PREDECESSOR");
    }

    #[tokio::test]
    async fn embedded_load_succeeds_with_absent_root() {
        for track in [
            MigrationTrack::Control,
            MigrationTrack::ControlRead,
            MigrationTrack::HoldingWrite,
            MigrationTrack::HoldingRead,
        ] {
            let files = load_migrations("/nonexistent/erpx-migration-root-absent", track)
                .await
                .unwrap();
            assert!(!files.is_empty());
            assert!(
                files
                    .windows(2)
                    .all(|pair| pair[0].name() < pair[1].name())
            );
        }
        let err = load_migrations("relative/migrations", MigrationTrack::Control)
            .await
            .unwrap_err();
        assert_eq!(err.code, "ABSOLUTE_MIGRATION_ROOT_REQUIRED");
    }

    #[tokio::test]
    async fn embedded_migrations_match_on_disk_inventory() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        for track in [
            MigrationTrack::Control,
            MigrationTrack::ControlRead,
            MigrationTrack::HoldingWrite,
            MigrationTrack::HoldingRead,
        ] {
            let embedded = load_migrations("/nonexistent/erpx-migration-root-absent", track)
                .await
                .unwrap();
            let mut disk = Vec::new();
            for entry in std::fs::read_dir(root.join(track.as_str())).unwrap() {
                let entry = entry.unwrap();
                let name = entry.file_name().into_string().unwrap();
                if !name.ends_with(".sql") {
                    continue;
                }
                let sql = std::fs::read_to_string(entry.path()).unwrap();
                disk.push(MigrationFile::from_sql(name, sql).unwrap());
            }
            disk.sort_by(|a, b| a.name.cmp(&b.name));
            let embedded_shape: Vec<(&str, &str)> = embedded
                .iter()
                .map(|file| (file.name(), file.checksum()))
                .collect();
            let disk_shape: Vec<(&str, &str)> = disk
                .iter()
                .map(|file| (file.name(), file.checksum()))
                .collect();
            assert_eq!(embedded_shape, disk_shape);
        }
    }
}
