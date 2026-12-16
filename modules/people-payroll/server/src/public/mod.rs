pub mod leave_gate {
    pub use crate::application::leave_gate::{
        AuthorityPort, GateFuture, InnerPort, PgPurchase, PurchasePort, gated_administration,
    };
    pub use crate::domain::leave_gate::{GateActor, LEAVE_POLICY_PERMISSION};
}

pub mod self_service_ports;
pub mod native_r3_people_evaluation;
pub mod expense;
pub mod expense_attachment_read;
pub mod expense_attachment_authority;
pub mod expense_flow_facts;
pub mod expense_posting;
pub mod expense_payment;
pub mod expense_payment_save;
pub mod expense_purchased_read;

/// Native Expense Records-search fence: scope fragment assembly,
/// require-read, and the enforced transaction fence in retained
/// order. Locks/flush/get-chain composition ports fail loud until
/// composition binds them; no TypeScript SQL is retired by this
/// owner port alone (see the adapter module docs).
pub mod expense_records_search {
    pub use crate::adapters::expense_records_search::*;
}
pub mod expense_accounting;
pub mod expense_approval;
pub mod expense_route;
pub mod expense_work;
pub mod identity_facts;
pub mod invitation_person_link;
pub mod leave;
pub mod leave_approval;
pub mod leave_attachment_read;
pub mod leave_flow_facts;
pub mod leave_flow_guard;
pub mod leave_work;
pub mod legacy_approval_init;
pub mod legacy_approval_route;
pub mod lifecycle_review;
pub mod roster_position_exit;
pub mod workforce;
pub mod workforce_reference;
pub mod work_review_detail;

pub mod native_command;
pub mod native_command_http;

pub mod finance_journal_names;
pub mod finance_record_sources;
pub mod identity_snapshot_sources;
pub mod pp_read_tail_r15_sources;
pub mod pp_read_tail_r16_sources;
pub mod pp_read_tail_r18_sources;
pub mod pp_read_tail_r19_sources;
pub mod pp_read_tail_r20_sources;
pub mod pp_read_tail_r21_sources;
pub mod pp_read_tail_r22_sources;
pub mod pp_read_tail_r28_sources;
pub mod pp_read_tail_r32_sources;

pub mod field_service_worker;

pub mod payroll_accounting;
pub mod payroll_run;
pub mod payroll_run_http;
pub mod people_templates;
pub mod people_templates_http;
pub mod final_pay_cancellation {
    pub use crate::adapters::final_pay_cancellation::{
        FinalPayCancellationActor, cancel_final_pay_preparation, cancellation_grant,
        cancellation_receipt_prior, lock_final_pay_cancellation_sources,
        read_final_pay_cancellation,
    };
    pub use crate::domain::final_pay_cancellation::{
        CANCELLATION_OPERATION, FinalPayCancellationInput, FinalPayCancellationResult,
        FinalPayCancellationView, cancellation_blocker, grant_forbidden, parse_input,
    };
}
pub mod final_pay_cancellation_http {
    pub use crate::adapters::final_pay_cancellation_http::{
        FinalPayCancellationHttpBackend, FinalPayCancellationHttpFuture,
        FinalPayCancellationHttpKind, FinalPayCancellationHttpRequest,
        FinalPayCancellationHttpResponse, FinalPayCancellationHttpTarget,
        people_final_pay_cancellation_router,
    };
}
pub mod payroll_schedule;

pub mod payroll_summary;
pub mod payroll_work_rows;

pub mod payroll_record_scope;
pub mod people_record_scope;
pub mod workforce_record_scope;
pub mod payroll_summary_http;

pub mod journal_flow_people;

pub mod benefit_person;
pub mod field_service_workspace;
pub mod learning_person;
pub mod operations_people;
pub mod service_count_flow_people;
pub mod spending_users;

pub mod staff_facts;

pub mod rfq_request_people;
pub mod workflow_projection_source;

/// Native People workforce directory command HTTP ingress.
pub mod workforce_http {
    pub use crate::adapters::workforce_http::{
        WorkforceHttpBackend, WorkforceHttpFuture, WorkforceHttpKind, WorkforceHttpRequest,
        WorkforceHttpResponse, WorkforceHttpTarget, workforce_router,
    };
}
pub mod native_lane_6;
pub mod native_lane_7;
pub mod native_lane_8;
pub mod native_lane_9;
pub mod native_lane_10;
pub mod overtime_approval;
pub mod overtime_flow_facts;
pub mod overtime_work;
pub mod people_lifecycle_work;
pub mod expense_ports;
pub mod people_work_source;
pub mod retirement_work;
pub mod calendar_shift_reschedule;

/// Native Holding people-public-directory owner port and router.
pub mod holding_directory {
    pub use crate::adapters::holding_directory::*;
}

/// Native active pay-group options owner port, sqlx execution and router.
/// Composition mounts `router`/`router_with_reader`; no TypeScript SQL remains.
pub mod native_pay_group_options {
    pub use crate::adapters::native_pay_group_options::*;
}

/// Native people-directory list owner port, sqlx execution and router.
/// Composition mounts `router_for_holdings`/`router_with_reader`; no TypeScript
/// SQL remains in this slice.
pub mod native_people_list {
    pub use crate::adapters::native_people_list::*;
}
pub mod native_r3_worker_people_options;
pub mod native_r3_project_worker_startup;
pub mod native_r3_learning_worker_startup;
pub mod native_r3_leave_summary;
pub mod native_r3_expenses;
pub mod native_r3_self_service;
pub mod native_r3_people_core;
pub mod native_r3_hire_pay_groups;
pub mod native_r3_leave_requests;
pub mod native_r3_overtime_requests;
pub mod native_r3_overtime_commands;
pub mod overtime_evidence;
pub mod native_r3_people_country_packs;
pub mod native_r3_payroll_deferred;
pub mod native_r3_payroll_money_reads;
pub mod native_r3_payroll_tail_reads;
pub mod native_r3_people_catchall_reads { pub use crate::adapters::native_r3_people_catchall_reads::*; }
pub mod native_leave_calendar { pub use crate::adapters::native_leave_calendar::*; }
pub mod native_r3_staff;
pub mod native_r3_people_access;
pub mod native_r3_evaluation;
pub mod native_r3_roster;
pub mod people_person_detail;
pub mod people_lifecycle_data;
pub mod native_r3_leave_admin;

pub mod assistant_quota_sql;

/// Caller-unit read plans shared with composition bindings
/// (Organization member-profile view `work` port).
pub mod native_read_sql {
    pub use crate::adapters::native_read_sql::{
        FRAGMENT_MARKER, NativeReadStatement, RD_EXPENSE_RECORD_CLAIM_ID,
        RD_PAYROLL_RECORD_ALLOWED_READ_AUTH_FRAG, RD_PAYROLL_RECORD_ALLOWED_READ_DENIED_FRAG,
        RD_PROFILE_WORK_MEMBER, RD_TECH_ACCESS_CUTOFF, RD_TECH_ACTIVE_APPLICATIONS,
        RD_TECH_APPLICATIONS, RD_TECH_DUE_OPERATIONS, RD_TECH_EFFECTIVE_CUTOFF,
        RD_TECH_ENGAGEMENT, RD_TECH_GRANT_USER_IS_PERSON, RD_TECH_OPERATIONS,
        RD_TECH_PACKAGE_REVISION, RD_TECH_PERSON_IN_PROGRESS, RD_TECH_POSITION_PACKAGE,
        RD_TECH_RESTORATION_PLACEMENT, RD_TECH_RESTORED_PLACEMENT, RD_TECH_REVIEWER_IS_PERSON,
        RD_TECH_VERIFIED_USERS, assembled_fragment_read, read_statement,
    };
}

/// Caller-unit write statements shared with owner adapters executing
/// on their own open unit (Technology provisioning writes).
pub mod native_command_sql {
    pub use crate::adapters::native_command_sql::{NativeStatement, statement};
}

/// Caller-unit lock statements shared with owner adapters executing
/// on their own open unit (Technology provisioning retry lock).
pub mod native_lock_sql {
    pub use crate::adapters::native_lock_sql::{
        NativeLockStatement, PP_LOCK_TECH_RETRY_OPERATION, lock_statement,
    };
}
pub mod native_r3_payment_batches;
pub mod native_r3_payroll_account_mappings;
pub mod native_r3_payroll_advances;
pub mod native_r3_payroll_other_remittances;
pub mod native_r3_payroll_posting_prerequisites;
pub mod native_r3_payroll_recoveries;
pub mod native_r3_payroll_run_writes;
pub mod native_r3_people_core_writes;
pub mod native_r3_people_directory_access;
pub mod native_r3_people_hire_consume;
pub mod native_r3_people_lifecycle_cases;
pub mod native_r3_people_lifecycle_extras;
pub mod native_r3_people_lifecycle_read;
pub mod native_r3_people_lifecycle_writes;
pub mod native_r3_people_org_drafts;
pub mod native_r3_people_org_readiness;
pub mod native_r3_people_org_writes;
pub mod native_r3_people_time_entries;
pub mod native_r3_hire_handoff_pay_group;
pub mod native_r3_people_explorer_detail;
