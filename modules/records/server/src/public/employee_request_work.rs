//! Public native employee-request work-projection port for Work
//! Projection F4 (`employeeRequestWork`).
//!
//! Composition/WP binding contract: on the caller's serializable
//! Holding transaction, enumerate candidate ids from the retained
//! employee-request list read, resolve `requestAccess` visibility per
//! candidate on the same connection (dropping 404 rows), fill
//! [`EmployeeRequestWorkAccess`] from that run, read the retained row
//! facts with [`read_employee_request_work_facts`] /
//! [`read_employee_request_work_facts_for_ids`], and map each visible
//! row with [`employee_request_work_item`] (`None` = retained routing
//! skip). Project the item onto the WP snapshot fact
//! (`id`/`work_type`/`href`/`status`/`updated_at`/`queue`/`can_act`/
//! `action_kind`/`relationships` + title/detail/responsible/next/
//! blocker/due presentation). Beta-skip (none for this job in the
//! retained construction) and the production `people_payroll` module
//! gate stay with the WP job construction; a `REQUEST_NOT_FOUND` row
//! is deny-to-empty, while `REQUEST_SOURCE_INVALID`/persistence
//! failures degrade the `employeeRequestWork` source by label.
pub use crate::adapters::employee_request_work::{
    read_employee_request_work_facts, read_employee_request_work_facts_for_ids,
};
pub use crate::application::employee_request_work::prepare_employee_request_work_facts;
pub use crate::domain::employee_request_work::{
    BLOCKED_APPROVER_UNAVAILABLE, BLOCKED_TEAM_UNAVAILABLE, CONTRACT_VERSION, EDITABLE_STATES,
    EmployeeRequestWorkAccess, EmployeeRequestWorkFacts, EmployeeRequestWorkItem,
    EmployeeRequestWorkQueue, NON_ACTIONABLE_ACTIONS, TERMINAL_STATES, blocked_reason,
    detail_actions, due_at_millis, employee_request_work_item, work_type,
};
