//! Native R3 owner slice for `GET/POST .../expenses/{...path}` and
//! `POST .../expenses/preview`. Reads execute People-owned registry SQLx
//! over `finance_expenses` with the retired visibility, decoration and
//! purchase presentation; preview and AI-status assembly mirror the
//! retired application flows. Write branches execute through the
//! production `ExpenseCommandPort` in `command` (People rows plus
//! receipt ledger in one serializable unit; the composition mount
//! binds the real Workflow/Files/Finance bridges — the fail-closed
//! defaults serve only unbound constructions, and pooled
//! non-override decision evidence stays fail-closed, see `bridges`).
//! AI request stays behind `ExpenseAiPort`. Cross-owner facts
//! (Workflow approval/flow, Operations staff, Records routes, IAM
//! eligibility, provider config, Runtime heartbeat, commercial purchase)
//! are supplied by composition as ports.

mod application;
mod bridges;
mod command;
mod cross_ports;
mod domain;
mod http;
mod pool_evidence;
mod postgres;

pub use application::{
    AiStatusFacts, ExpenseAiAllowedPort, ExpenseAiPort, ExpenseApprovalPort,
    ExpenseAttachmentsPort, ExpenseCommandPort, ExpenseCrossPorts, ExpenseDepartmentPort,
    ExpenseHeartbeatPort, ExpenseOptionsPort, ExpenseOwnerRead, ExpensePayersPort,
    ExpensePeoplePort, ExpensePreviewPort, ExpensePreviewRoutePort, ExpenseProviderPort,
    ExpensePurchasePort, ExpenseStaffPort, NativeExpensePreview, OwnerFuture, StaffFacts,
    assemble_ai_status, employment_facts,
};
pub use bridges::{
    ExpenseApprovalOpenStep, ExpenseEvidencePromotePort, ExpenseEvidencePromoteRequest,
    ExpenseEvidenceRemovePort, ExpenseEvidenceRemoveRequest, ExpenseWorkflowApprovalPort,
    ExpenseWorkflowCloseRequest, ExpenseWorkflowDecisionOutcome, ExpenseWorkflowOpenRequest,
    ExpenseWorkflowPrepareRequest, NoExpenseEvidencePromotePort, NoExpenseEvidenceRemovePort,
    NoExpenseWorkflowApprovalPort, PgExpenseApprovalBridge, PgExpenseEvidenceBridge,
    PgExpenseEvidencePromotePort, PgExpenseEvidenceRemovePort,
};
pub use command::{
    ExpenseActorResolver, PgExpenseCommandPort, PgExpenseCommandPortDefault, PgExpenseCommandRoute,
    PgExpenseCommandStaff, decide_expense_override, pg_expense_command_port,
};
pub use cross_ports::{
    PgExpenseAiAllowed, PgExpenseApproval, PgExpenseAttachmentsFlags, PgExpenseHeartbeat,
    PgExpensePayers, PgExpenseProvider,
};
pub use domain::{
    Decision, EmploymentFacts, ExpenseActor, ExpensePath, ExpenseTarget, MAX_PATH_SEGMENTS,
    MAX_SEGMENT, PreviewInput, ai_documents, claimant_immutable, command_key_required,
    current_ai_proposal, expense_locked, expense_not_found_claim, expense_not_found_workspace,
    invalid, is_incomplete_document, may_edit_value, may_review_value, missing_requirements,
    not_found, origin_forbidden, payment_changed, person_not_found, receipt_missing_message,
    ts_permitted_actions, unavailable, valid_id, valid_segment, valid_slug, validate_preview_input,
    vbool, vnum, vstr,
};
pub use http::{ExpensePorts, router, router_with_ports};
pub use postgres::{
    MAX_ROWS, PgExpenseAiStatus, PgExpenseDepartment, PgExpenseOptions, PgExpenseOwnerRead,
    PgExpensePeople, PgExpensePreviewRoute, PgExpensePurchase, PgExpenseStaff, renumber,
};

#[cfg(test)]
mod tests {
    use super::domain::{ExpensePath, valid_id, valid_segment};

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("e-1"));
        assert!(valid_segment("payments"));
        assert_eq!(
            ExpensePath::parse(&["e-1".to_owned(), "reverse".to_owned()]).unwrap(),
            ExpensePath::Reverse("e-1".into())
        );
    }
}
