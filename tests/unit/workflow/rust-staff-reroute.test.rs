//! Public-surface checks for the retained Staff approval reroute
//! owner unit (`staff_reroute`): pure planning and block-reason mapping.
use erpx_workflow_server::public::approval_planning::StepBlockFacts;
use erpx_workflow_server::public::staff_approvals::{
    StaffRerouteInput, StaffRerouteStepFullRow,
};
use erpx_workflow_server::public::staff_reroute::{
    StaffRerouteResolvedFacts, block_reason, plan_from_resolved,
};

// ApprovalInstance is reached through the planning public surface.
use erpx_workflow_server::public::approval_planning::ApprovalInstance;

fn resolved() -> StaffRerouteResolvedFacts {
    StaffRerouteResolvedFacts {
        step_block: StepBlockFacts {
            approver_active: true,
            assignee_active: true,
            ..StepBlockFacts::default()
        },
        company_authority_condition: "TRUE".into(),
        expense_snapshot: None,
        selected_person_id: Some("person-2".into()),
        selected_position_id: Some("pos-2".into()),
        legacy_authority: None,
        legacy_snapshot_json: None,
    }
}

fn instance(record_type: &str) -> ApprovalInstance {
    ApprovalInstance {
        id: "inst-1".into(),
        company_id: "company".into(),
        branch_id: None,
        department_id: None,
        record_type: record_type.into(),
        record_id: "rec-1".into(),
        phase: "request".into(),
        cycle: 1,
        requester_user_id: "req-1".into(),
        assignee_user_id: None,
        state: "pending".into(),
        current_step: 0,
        blocked_reason: None,
        version: 3,
        created_at: 10,
    }
}

fn step(approver: &str) -> StaffRerouteStepFullRow {
    StaffRerouteStepFullRow {
        id: "step-0".into(),
        ordinal: 0,
        approver_user_id: approver.into(),
        authority: "named".into(),
        approver_pool_json: None,
        stage: None,
        route_snapshot_json: None,
        state: "pending".into(),
        required_role: None,
    }
}

fn input() -> StaffRerouteInput {
    StaffRerouteInput {
        expected_version: 4,
        instance_version: 3,
        approver_user_id: "new-approver".into(),
        reason: "Approver unavailable".into(),
    }
}

#[test]
fn public_plan_from_resolved_covers_record_states() {
    let steps = vec![step("old-approver")];
    let leave = plan_from_resolved(&input(), &instance("leave"), &steps, false, &resolved()).unwrap();
    assert_eq!(leave.record_state, "pending_approval");
    assert_eq!(leave.result, serde_json::json!({"id": "rec-1", "instanceId": "inst-1", "version": 5}));
    let expense =
        plan_from_resolved(&input(), &instance("expense"), &steps, false, &resolved()).unwrap();
    assert_eq!(expense.record_state, "in_review");
    let overtime =
        plan_from_resolved(&input(), &instance("overtime"), &steps, false, &resolved()).unwrap();
    assert_eq!(overtime.record_state, "pending_verification");
}

#[test]
fn public_block_reason_closed_set() {
    assert_eq!(
        block_reason("This approval would be a self-approval.").unwrap(),
        "This approval would be a self-approval."
    );
    assert_eq!(
        block_reason("invented").unwrap_err().code,
        "STAFF_APPROVAL_REROUTE_UNAVAILABLE"
    );
}
