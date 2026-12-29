pub(crate) mod supplier_promise_history_http;
pub(crate) mod supplier_bill_detail_http;
pub(crate) mod supplier_bill_id_http;
pub(crate) mod supplier_bill_detail_read;
pub(crate) mod native_command_http;
pub(crate) mod native_command_postgres;
pub(crate) mod native_command_sql;
pub(crate) mod native_lock_plan;
pub(crate) mod native_read_sql;
pub(crate) mod native_read_postgres;
pub(crate) mod supplier_promise_history_read;

pub(crate) mod supplier_promise_command;
pub(crate) mod supplier_bill_command;
pub(crate) mod supplier_bill_command_http;
pub(crate) mod supplier_bill_policy_http;
pub(crate) mod supplier_bill_policy_read;
pub(crate) mod supplier_promise_command_http;
pub(crate) mod commerce_request_link;

pub(crate) mod finance_supplier_bill_match;
pub(crate) mod portal_commerce_locks;

pub(crate) mod supplier_promise_staged;
pub(crate) mod rfq_notification_source;
pub(crate) mod rfq_target_source;
pub(crate) mod rfq_request_allocations;
pub mod native_lane_27;
pub(crate) mod native_r3_supplier_bill_workspace_read;
pub(crate) mod native_r3_supplier_bill_workspace_http;
pub(crate) mod native_r3_rfq_http;
pub(crate) mod native_r3_rfq_read;
pub(crate) mod native_r3_rfq_write;
pub(crate) mod rfq_write_staging;
pub(crate) mod procurement_work;
pub(crate) mod supplier_payment_read;
pub(crate) mod supplier_payment_read_http;
pub(crate) mod purchase_request_progress;
pub(crate) mod purchase_request_progress_http;
pub(crate) mod owner_projection_head;

pub fn rfq_version_assertion_predicate() -> &'static str {
    "EXISTS(SELECT 1 FROM procurement_rfqs r WHERE r.id=$3 AND r.version=$4 AND r.status=$5 AND r.company_id=$6 AND ($7::text IS NULL OR r.branch_id=$7) AND ($8::text IS NULL OR r.department_id=$8))"
}
