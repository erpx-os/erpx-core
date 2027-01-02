//! Native Billing owner-write command kinds.
//!
//! Every remaining TypeScript write literal in the Billing owner is a
//! typed, allow-listed kind here. The SQL for each kind lives only in the
//! owner adapter; transport callers send a kind plus positional values and
//! never send or hold statement text. Any unknown kind fails closed.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const BETA_RETAIN_CUSTOMER: &str = "beta_retain_customer";
pub const BETA_ENQUEUE_EVENT: &str = "beta_enqueue_event";
pub const BETA_IGNORE_EVENT: &str = "beta_ignore_event";
pub const BETA_APPLY_SUBSCRIPTION: &str = "beta_apply_subscription";
pub const BETA_APPLY_EVENT: &str = "beta_apply_event";
pub const BETA_PREPARE_BILLING: &str = "beta_prepare_billing";
pub const BETA_MANAGEMENT_BILLING_STATUS: &str = "beta_management_billing_status";
pub const BETA_CUSTOMER: &str = "beta_customer";
pub const BETA_INBOX_STATE: &str = "beta_inbox_state";
pub const BETA_LEGACY_CUSTOMER: &str = "beta_legacy_customer";
pub const TARGET_STATEMENTS: &str = "target_statements";
pub const RECONCILIATION_RUN: &str = "reconciliation_run";
pub const MIRROR_INVOICE_STATE: &str = "mirror_invoice_state";
pub const RELEASE_VOIDED_COSTS: &str = "release_voided_costs";
pub const MARK_VOIDED_PERIOD_INCOMPLETE: &str = "mark_voided_period_incomplete";
pub const RETAIN_TEST_FINANCE_PROJECTION: &str = "retain_test_finance_projection";
pub const APP_FINANCE_PROJECTION: &str = "app_finance_projection";
pub const RETAIN_JOB_PROGRESS: &str = "retain_job_progress";
pub const RETAIN_STRIPE_INVOICE: &str = "retain_stripe_invoice";
pub const RETAIN_INVOICE_MODE: &str = "retain_invoice_mode";
pub const COMPLETE_JOB: &str = "complete_job";
pub const RETAIN_CURRENT_CARD: &str = "retain_current_card";
pub const RESCHEDULE_JOB: &str = "reschedule_job";
pub const RETAIN_SETUP_STATE: &str = "retain_setup_state";
pub const RETAIN_SETUP_CARD: &str = "retain_setup_card";
pub const APPLY_STRIPE_EVENT: &str = "apply_stripe_event";
pub const RESCHEDULE_STRIPE_EVENT: &str = "reschedule_stripe_event";
pub const JOBS_RETRY_LEGACY_EVENT: &str = "jobs_retry_legacy_event";
pub const RECORD_RATING_RUN: &str = "record_rating_run";
pub const RETAIN_RATED_PERIOD: &str = "retain_rated_period";
pub const APPROVED_RATED_PERIOD: &str = "approved_rated_period";
pub const ACTIVE_TARGET_ENROLLMENT: &str = "active_target_enrollment";
pub const SELECTED_TARGET_PRICE: &str = "selected_target_price";
pub const RECORD_SCHEDULED_CHANGE: &str = "record_scheduled_change";
pub const END_ENROLLMENT: &str = "end_enrollment";
pub const ACTIVATE_PENDING_PLAN: &str = "activate_pending_plan";
pub const CREATE_BILLING_PERIOD: &str = "create_billing_period";
pub const CLOSE_ELAPSED_PERIODS: &str = "close_elapsed_periods";
pub const ENSURE_ACCOUNT: &str = "ensure_account";
pub const RETAIN_CUSTOMER: &str = "retain_customer";
pub const ENROLL: &str = "enroll";
pub const RETAIN_CONSENTED_CARD: &str = "retain_consented_card";
pub const QUEUE_MANUAL_INVOICE: &str = "queue_manual_invoice";
pub const WITHDRAW_CONSENT: &str = "withdraw_consent";
pub const SET_PAYMENT_MODE: &str = "set_payment_mode";
pub const ENROLL_TARGET: &str = "enroll_target";
pub const INSERT_TARGET_INVOICE: &str = "insert_target_invoice";
pub const APPROVE_TARGET_RATING: &str = "approve_target_rating";
pub const QUEUE_TARGET_ISSUE: &str = "queue_target_issue";
pub const INCREMENT_ACCOUNT_VERSION: &str = "increment_account_version";
pub const RECORD_COMMAND_AUDIT: &str = "record_command_audit";
pub const RECORD_COMMAND_RECEIPT: &str = "record_command_receipt";
pub const BILLING_RD_TARGET_SNAPSHOT_LOCK: &str = "billing_rd_target_snapshot_lock";
pub const BILLING_RD_ADVISORY_XACT_LOCK: &str = "billing_rd_advisory_xact_lock";
pub const BILLING_RD_ADVISORY_UNLOCK: &str = "billing_rd_advisory_unlock";
pub const BILLING_RD_TX_BEGIN: &str = "billing_rd_tx_begin";
pub const BILLING_RD_TX_COMMIT: &str = "billing_rd_tx_commit";
pub const BILLING_RD_TX_ROLLBACK: &str = "billing_rd_tx_rollback";
pub const BILLING_RD_ACTIVE_ENROLLMENT_LOCK: &str = "billing_rd_active_enrollment_lock";
pub const BILLING_RD_LOCKED_ACCOUNT: &str = "billing_rd_locked_account";
pub const BILLING_RD_RECEIPT: &str = "billing_rd_receipt";
pub const BILLING_RD_LATEST_ENROLLMENT_PERIOD: &str = "billing_rd_latest_enrollment_period";
pub const BILLING_RD_EFFECTIVE_PLAN: &str = "billing_rd_effective_plan";
pub const BILLING_RD_ACTIVE_ENROLLMENT: &str = "billing_rd_active_enrollment";
pub const BILLING_RD_AUTOMATIC_OPEN_INVOICES: &str = "billing_rd_automatic_open_invoices";
pub const BILLING_RD_TARGET_ROLLOUT_ELIGIBLE: &str = "billing_rd_target_rollout_eligible";
pub const BILLING_RD_LEGACY_ENROLLMENT_OVERLAP: &str = "billing_rd_legacy_enrollment_overlap";
pub const BILLING_RD_MONTH_INVOICE_EXISTS: &str = "billing_rd_month_invoice_exists";
pub const BILLING_RD_TARGET_PERIOD: &str = "billing_rd_target_period";
pub const BILLING_RD_TARGET_OPERATING_COSTS: &str = "billing_rd_target_operating_costs";
pub const BILLING_RD_TARGET_ASSIGNMENT: &str = "billing_rd_target_assignment";
pub const BILLING_RD_TARGET_APPROVED_RATING: &str = "billing_rd_target_approved_rating";
pub const BILLING_RD_TARGET_APPROVED_INVOICE: &str = "billing_rd_target_approved_invoice";
pub const BILLING_RD_TARGET_PAYMENT_CONSENT: &str = "billing_rd_target_payment_consent";
pub const BILLING_RD_TARGET_PROVIDER_COSTS: &str = "billing_rd_target_provider_costs";
pub const BILLING_RD_TARGET_APPROVED_EXTRAS: &str = "billing_rd_target_approved_extras";
pub const BILLING_RD_INVOICE_BY_ID: &str = "billing_rd_invoice_by_id";
pub const BILLING_RD_USAGE_SNAPSHOT_IDENTITY: &str = "billing_rd_usage_snapshot_identity";
pub const BILLING_RD_USAGE_SNAPSHOT_SEATS: &str = "billing_rd_usage_snapshot_seats";
pub const BILLING_RD_USAGE_MEASURED_METERS: &str = "billing_rd_usage_measured_meters";
pub const BILLING_RD_USAGE_MEASURED_SEAT_INTERVALS: &str =
    "billing_rd_usage_measured_seat_intervals";
pub const BILLING_RD_USAGE_RATING_SNAPSHOT: &str = "billing_rd_usage_rating_snapshot";
pub const BILLING_RD_USAGE_RATING_METERS: &str = "billing_rd_usage_rating_meters";
pub const BILLING_RD_USAGE_RATING_SEAT_INTERVALS: &str = "billing_rd_usage_rating_seat_intervals";
pub const BILLING_RD_ACCOUNT: &str = "billing_rd_account";
pub const BILLING_RD_ACCOUNT_CUSTOMER: &str = "billing_rd_account_customer";
pub const BILLING_RD_PENDING_JOBS: &str = "billing_rd_pending_jobs";
pub const BILLING_RD_PENDING_EVENTS: &str = "billing_rd_pending_events";
pub const BILLING_RD_EVENT_INVOICES: &str = "billing_rd_event_invoices";
pub const BILLING_RD_STALE_INVOICES: &str = "billing_rd_stale_invoices";
pub const BILLING_RD_ACCOUNT_HOLDINGS: &str = "billing_rd_account_holdings";
pub const BILLING_RD_PLATFORM_ACCOUNTS: &str = "billing_rd_platform_accounts";
pub const BILLING_RD_LEGACY_EVENTS: &str = "billing_rd_legacy_events";
pub const BILLING_RD_ADVISORY_TRY_LOCK: &str = "billing_rd_advisory_try_lock";
pub const BILLING_RD_EVIDENCE_READINESS_COUNTS: &str = "billing_rd_evidence_readiness_counts";
pub const BILLING_RD_EVIDENCE_LATEST_FINAL_RECONCILIATION: &str =
    "billing_rd_evidence_latest_final_reconciliation";
pub const BILLING_RD_EVIDENCE_SOURCES: &str = "billing_rd_evidence_sources";
pub const BILLING_RD_EVIDENCE_SOURCES_PAGE: &str = "billing_rd_evidence_sources_page";
pub const BILLING_RD_EVIDENCE_SOURCES_SNAPSHOT: &str = "billing_rd_evidence_sources_snapshot";
pub const BILLING_RD_EVIDENCE_SOURCE_LEDGER: &str = "billing_rd_evidence_source_ledger";
pub const BILLING_RD_EVIDENCE_STORED_TOTALS: &str = "billing_rd_evidence_stored_totals";
pub const BILLING_RD_EVIDENCE_PENDING_SCANS: &str = "billing_rd_evidence_pending_scans";

/// Fixed owner statements that carry no caller binds: transaction boundaries,
/// the unbound whole-account holding read, the fixed platform accounts read
/// and the fixed evidence read family. Only these kinds may return an empty
/// values array; every other owner kind stays parameterized.
pub const FIXED_STATEMENT_KINDS: &[&str] = &[
    BILLING_RD_TX_BEGIN,
    BILLING_RD_TX_COMMIT,
    BILLING_RD_TX_ROLLBACK,
    BILLING_RD_ACCOUNT_HOLDINGS,
    BILLING_RD_PLATFORM_ACCOUNTS,
    BILLING_RD_EVIDENCE_READINESS_COUNTS,
    BILLING_RD_EVIDENCE_LATEST_FINAL_RECONCILIATION,
    BILLING_RD_EVIDENCE_SOURCES,
    BILLING_RD_EVIDENCE_SOURCES_SNAPSHOT,
    BILLING_RD_EVIDENCE_STORED_TOTALS,
    BILLING_RD_EVIDENCE_PENDING_SCANS,
];

/// Every owner write kind. Anything else is rejected before an owner unit opens.
pub const BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_STATUS: &str =
    "billing_rd_exec_metric_active_subscriptions_status";
pub const BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_PLAN: &str =
    "billing_rd_exec_metric_active_subscriptions_plan";
pub const BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_DEFAULT: &str =
    "billing_rd_exec_metric_active_subscriptions_default";
pub const BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_MONTH: &str =
    "billing_rd_exec_metric_overdue_invoices_month";
pub const BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_STATUS: &str =
    "billing_rd_exec_metric_overdue_invoices_status";
pub const BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_DEFAULT: &str =
    "billing_rd_exec_metric_overdue_invoices_default";
pub const BILLING_RD_PAID_TARGET_INVOICES: &str = "billing_rd_paid_target_invoices";
pub const OWNER_WRITE_KINDS: &[&str] = &[
    BETA_RETAIN_CUSTOMER,
    BETA_ENQUEUE_EVENT,
    BETA_IGNORE_EVENT,
    BETA_APPLY_SUBSCRIPTION,
    BETA_APPLY_EVENT,
    BETA_PREPARE_BILLING,
    BETA_MANAGEMENT_BILLING_STATUS,
    BETA_CUSTOMER,
    BETA_INBOX_STATE,
    BETA_LEGACY_CUSTOMER,
    TARGET_STATEMENTS,
    RECONCILIATION_RUN,
    MIRROR_INVOICE_STATE,
    RELEASE_VOIDED_COSTS,
    MARK_VOIDED_PERIOD_INCOMPLETE,
    RETAIN_TEST_FINANCE_PROJECTION,
    APP_FINANCE_PROJECTION,
    RETAIN_JOB_PROGRESS,
    RETAIN_STRIPE_INVOICE,
    RETAIN_INVOICE_MODE,
    COMPLETE_JOB,
    RETAIN_CURRENT_CARD,
    RESCHEDULE_JOB,
    RETAIN_SETUP_STATE,
    RETAIN_SETUP_CARD,
    APPLY_STRIPE_EVENT,
    RESCHEDULE_STRIPE_EVENT,
    JOBS_RETRY_LEGACY_EVENT,
    RECORD_RATING_RUN,
    RETAIN_RATED_PERIOD,
    APPROVED_RATED_PERIOD,
    ACTIVE_TARGET_ENROLLMENT,
    SELECTED_TARGET_PRICE,
    RECORD_SCHEDULED_CHANGE,
    END_ENROLLMENT,
    ACTIVATE_PENDING_PLAN,
    CREATE_BILLING_PERIOD,
    CLOSE_ELAPSED_PERIODS,
    ENSURE_ACCOUNT,
    RETAIN_CUSTOMER,
    ENROLL,
    RETAIN_CONSENTED_CARD,
    QUEUE_MANUAL_INVOICE,
    WITHDRAW_CONSENT,
    SET_PAYMENT_MODE,
    ENROLL_TARGET,
    INSERT_TARGET_INVOICE,
    APPROVE_TARGET_RATING,
    QUEUE_TARGET_ISSUE,
    INCREMENT_ACCOUNT_VERSION,
    RECORD_COMMAND_AUDIT,
    RECORD_COMMAND_RECEIPT,
    BILLING_RD_TARGET_SNAPSHOT_LOCK,
    BILLING_RD_ADVISORY_XACT_LOCK,
    BILLING_RD_ADVISORY_UNLOCK,
    BILLING_RD_TX_BEGIN,
    BILLING_RD_TX_COMMIT,
    BILLING_RD_TX_ROLLBACK,
    BILLING_RD_ACTIVE_ENROLLMENT_LOCK,
    BILLING_RD_LOCKED_ACCOUNT,
    BILLING_RD_RECEIPT,
    BILLING_RD_LATEST_ENROLLMENT_PERIOD,
    BILLING_RD_EFFECTIVE_PLAN,
    BILLING_RD_ACTIVE_ENROLLMENT,
    BILLING_RD_AUTOMATIC_OPEN_INVOICES,
    BILLING_RD_TARGET_ROLLOUT_ELIGIBLE,
    BILLING_RD_LEGACY_ENROLLMENT_OVERLAP,
    BILLING_RD_MONTH_INVOICE_EXISTS,
    BILLING_RD_TARGET_PERIOD,
    BILLING_RD_TARGET_OPERATING_COSTS,
    BILLING_RD_TARGET_ASSIGNMENT,
    BILLING_RD_TARGET_APPROVED_RATING,
    BILLING_RD_TARGET_APPROVED_INVOICE,
    BILLING_RD_TARGET_PAYMENT_CONSENT,
    BILLING_RD_TARGET_PROVIDER_COSTS,
    BILLING_RD_TARGET_APPROVED_EXTRAS,
    BILLING_RD_INVOICE_BY_ID,
    BILLING_RD_ACCOUNT,
    BILLING_RD_ACCOUNT_CUSTOMER,
    BILLING_RD_PENDING_JOBS,
    BILLING_RD_PENDING_EVENTS,
    BILLING_RD_EVENT_INVOICES,
    BILLING_RD_STALE_INVOICES,
    BILLING_RD_ACCOUNT_HOLDINGS,
    BILLING_RD_PLATFORM_ACCOUNTS,
    BILLING_RD_LEGACY_EVENTS,
    BILLING_RD_ADVISORY_TRY_LOCK,
    BILLING_RD_EVIDENCE_READINESS_COUNTS,
    BILLING_RD_EVIDENCE_LATEST_FINAL_RECONCILIATION,
    BILLING_RD_EVIDENCE_SOURCES,
    BILLING_RD_EVIDENCE_SOURCES_PAGE,
    BILLING_RD_EVIDENCE_SOURCES_SNAPSHOT,
    BILLING_RD_EVIDENCE_SOURCE_LEDGER,
    BILLING_RD_EVIDENCE_STORED_TOTALS,
    BILLING_RD_EVIDENCE_PENDING_SCANS,
    BILLING_RD_USAGE_SNAPSHOT_IDENTITY,
    BILLING_RD_USAGE_SNAPSHOT_SEATS,
    BILLING_RD_USAGE_MEASURED_METERS,
    BILLING_RD_USAGE_MEASURED_SEAT_INTERVALS,
    BILLING_RD_USAGE_RATING_SNAPSHOT,
    BILLING_RD_USAGE_RATING_METERS,
    BILLING_RD_USAGE_RATING_SEAT_INTERVALS,
    BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_STATUS,
    BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_PLAN,
    BILLING_RD_EXEC_METRIC_ACTIVE_SUBSCRIPTIONS_DEFAULT,
    BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_MONTH,
    BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_STATUS,
    BILLING_RD_EXEC_METRIC_OVERDUE_INVOICES_DEFAULT,
    BILLING_RD_PAID_TARGET_INVOICES,
];

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "BILLING_OWNER_WRITE_INVALID",
        "Review the Billing owner write request.",
    )
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BillingOwnerWriteInput {
    pub kind: String,
    pub values: Vec<serde_json::Value>,
    pub now: i64,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillingOwnerStatement {
    pub sql: String,
    pub values: Vec<serde_json::Value>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnerWriteKind(&'static str);

impl OwnerWriteKind {
    /// Resolve a transport kind against the owner allow-list.
    pub fn parse(kind: &str) -> Result<Self, BusinessError> {
        OWNER_WRITE_KINDS
            .iter()
            .copied()
            .find(|candidate| *candidate == kind)
            .map(Self)
            .ok_or_else(invalid)
    }
    pub fn as_str(self) -> &'static str {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_parses_and_unknown_is_rejected() {
        for kind in OWNER_WRITE_KINDS {
            assert_eq!(OwnerWriteKind::parse(kind).unwrap().as_str(), *kind);
        }
        assert!(OwnerWriteKind::parse("not_a_billing_write").is_err());
    }

    #[test]
    fn retired_native_command_kinds_stay_rejected() {
        // Superseded by native owner commands (target provider/evidence,
        // retry job, forecast read, native evidence-scan drain, enrollment
        // and admin commands, evidence transfer); the owner-write
        // duplicates were retired fail-closed (152 -> 139 -> 126 -> 106
        // kinds), then the fixed platform accounts read joined (106 -> 107),
        // then the evidence sources pagination reads joined (107 -> 109).
        // The retired-kind literals and their rejection assertions
        // live in the adapter test so this registry file carries no
        // retired-kind text.
        assert_eq!(OWNER_WRITE_KINDS.len(), 109);
    }
}
