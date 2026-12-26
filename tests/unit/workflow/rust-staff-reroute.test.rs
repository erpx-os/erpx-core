use erpx_platform_shared_server::public::FailureKind;
use erpx_workflow_server::public::approval_planning::{ApprovalInstance, StepBlockFacts};
use erpx_workflow_server::public::staff_approvals::{
    StaffRerouteFacts, StaffRerouteInput, StaffRerouteInstanceRow, StaffRerouteStepFullRow,
    StaffRerouteStepRow, plan_staff_reroute, reroute_record_state,
    rewrite_department_policy_snapshot,
};
use erpx_workflow_server::public::staff_reroute::{
    StaffRerouteResolvedFacts, block_reason, plan_from_resolved,
};
use serde_json::{Value, json};

fn inst(kind: &str) -> StaffRerouteInstanceRow {
    StaffRerouteInstanceRow {
        id: "inst-1".into(),
        company_id: "company".into(),
        record_type: kind.into(),
        record_id: "rec-1".into(),
        phase: "request".into(),
        state: "pending".into(),
        current_step: 0,
        version: 3,
    }
}
fn step(ordinal: i64, approver: &str, authority: &str) -> StaffRerouteStepRow {
    StaffRerouteStepRow {
        id: format!("step-{ordinal}"),
        ordinal,
        approver_user_id: approver.into(),
        authority: authority.into(),
        approver_pool_json: None,
        stage: None,
        route_snapshot_json: None,
    }
}
fn inp() -> StaffRerouteInput {
    StaffRerouteInput {
        expected_version: 4,
        instance_version: 3,
        approver_user_id: "new-approver".into(),
        reason: "Approver unavailable".into(),
    }
}
fn full_inst(kind: &str) -> ApprovalInstance {
    ApprovalInstance {
        id: "inst-1".into(),
        company_id: "company".into(),
        branch_id: None,
        department_id: None,
        record_type: kind.into(),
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
fn fstep(
    ordinal: i64,
    approver: &str,
    authority: &str,
    stage: Option<&str>,
    snapshot: Option<&str>,
) -> StaffRerouteStepFullRow {
    StaffRerouteStepFullRow {
        id: format!("step-{ordinal}"),
        ordinal,
        approver_user_id: approver.into(),
        authority: authority.into(),
        approver_pool_json: None,
        stage: stage.map(str::to_owned),
        route_snapshot_json: snapshot.map(str::to_owned),
        state: "pending".into(),
        required_role: None,
    }
}
fn resolved() -> StaffRerouteResolvedFacts {
    StaffRerouteResolvedFacts {
        step_block: StepBlockFacts {
            approver_active: true,
            assignee_active: true,
            expense_pool_has_eligible: true,
            eligible_role_user: true,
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

#[test]
fn parse_trims_reason_strips_unknown_keys_and_keeps_approver_verbatim() {
    let parsed = StaffRerouteInput::parse(&json!({
        "expectedVersion": 4,
        "instanceVersion": 3,
        "approverUserId": " user-2 ",
        "reason": "  padded  reason  ",
        "extra": {"nested": true}
    }))
    .unwrap();
    assert_eq!(parsed.expected_version, 4);
    assert_eq!(parsed.instance_version, 3);
    assert_eq!(parsed.approver_user_id, " user-2 ");
    assert_eq!(parsed.reason, "padded  reason");
    let blank_approver = StaffRerouteInput::parse(&json!({
        "expectedVersion": 1, "instanceVersion": 1, "approverUserId": " ", "reason": "abc"
    }))
    .unwrap();
    assert_eq!(blank_approver.approver_user_id, " ");
}

#[test]
fn parse_rejects_non_object_missing_fields_and_bad_versions() {
    for (body, message) in [
        (json!([1, 2]), "Expected object, received array"),
        (
            json!({"instanceVersion": 1, "approverUserId": "u", "reason": "abc"}),
            "Required",
        ),
        (
            json!({"expectedVersion": 1, "approverUserId": "u", "reason": "abc"}),
            "Required",
        ),
        (
            json!({"expectedVersion": 1, "instanceVersion": 1, "reason": "abc"}),
            "Required",
        ),
        (
            json!({"expectedVersion": 1, "instanceVersion": 1, "approverUserId": "u"}),
            "Required",
        ),
        (
            json!({"expectedVersion": 0, "instanceVersion": 1, "approverUserId": "u", "reason": "abc"}),
            "Number must be greater than 0",
        ),
        (
            json!({"expectedVersion": 1, "instanceVersion": -2, "approverUserId": "u", "reason": "abc"}),
            "Number must be greater than 0",
        ),
        (
            json!({"expectedVersion": 1.5, "instanceVersion": 1, "approverUserId": "u", "reason": "abc"}),
            "Expected integer, received float",
        ),
        (
            json!({"expectedVersion": "4", "instanceVersion": 1, "approverUserId": "u", "reason": "abc"}),
            "Expected number, received string",
        ),
        (
            json!({"expectedVersion": true, "instanceVersion": 1, "approverUserId": "u", "reason": "abc"}),
            "Expected number, received string",
        ),
        (
            json!({"expectedVersion": 1, "instanceVersion": null, "approverUserId": "u", "reason": "abc"}),
            "Expected number, received string",
        ),
        (
            json!({"expectedVersion": 1e20, "instanceVersion": 1, "approverUserId": "u", "reason": "abc"}),
            "Number must be less than or equal to 9007199254740991",
        ),
        (
            json!({"expectedVersion": 1, "instanceVersion": 1, "approverUserId": "", "reason": "abc"}),
            "String must contain at least 1 character(s)",
        ),
        (
            json!({"expectedVersion": 1, "instanceVersion": 1, "approverUserId": 7, "reason": "abc"}),
            "String must contain at least 1 character(s)",
        ),
        (
            json!({"expectedVersion": 1, "instanceVersion": 1, "approverUserId": "u", "reason": 7}),
            "Expected string, received number",
        ),
    ] {
        let error = StaffRerouteInput::parse(&body).unwrap_err();
        assert_eq!(
            (error.code, error.kind, error.message),
            ("VALIDATION_FAILED", FailureKind::InvalidInput, message),
            "{body}"
        );
    }
    assert!(StaffRerouteInput::parse(&json!({
        "expectedVersion": 9007199254740991_i64, "instanceVersion": 1, "approverUserId": "u", "reason": "abc"
    }))
    .is_ok());
}

#[test]
fn parse_reason_bounds_use_trimmed_unicode_scalar_count() {
    let run = |reason: String| {
        StaffRerouteInput::parse(&json!({
            "expectedVersion": 1, "instanceVersion": 1, "approverUserId": "u", "reason": reason
        }))
    };
    assert_eq!(
        run(" ab ".into()).unwrap_err().message,
        "String must contain at least 3 character(s)"
    );
    assert!(run("ab".into()).is_err());
    assert_eq!(run("abc".into()).unwrap().reason, "abc");
    assert!(run("x".repeat(2000)).is_ok());
    assert_eq!(
        run("x".repeat(2001)).unwrap_err().message,
        "String must contain at most 2000 character(s)"
    );
    assert!(run("😀".repeat(2)).is_err());
    assert!(run("😀".repeat(3)).is_ok());
    assert!(run("😀".repeat(2000)).is_ok());
    assert!(run("😀".repeat(2001)).is_err());
    assert_eq!(
        run("\u{feff}\u{00a0}abc\u{00a0}\u{feff}".into())
            .unwrap()
            .reason,
        "abc"
    );
    assert_eq!(run("\t\n abc \r".into()).unwrap().reason, "abc");
    assert_eq!(
        run("\u{0085}abc\u{0085}".into()).unwrap().reason,
        "\u{0085}abc\u{0085}"
    );
    assert!(run("   ".into()).is_err());
}

#[test]
fn plan_mappings_cover_leave_expense_stage_pool_and_fact_overrides() {
    let facts = StaffRerouteFacts::default();
    let plan = plan_staff_reroute(
        &inp(),
        &inst("leave"),
        &[step(0, "old-approver", "department")],
        &facts,
    )
    .unwrap();
    assert_eq!(plan.instance_id, "inst-1");
    assert_eq!(plan.company_id, "company");
    assert_eq!(plan.record_type, "leave");
    assert_eq!(plan.record_id, "rec-1");
    assert_eq!(plan.step_id, "step-0");
    assert_eq!(plan.previous_approver_user_id, "old-approver");
    assert_eq!(plan.approver_user_id, "new-approver");
    assert_eq!(plan.authority, "department");
    assert_eq!(plan.approver_pool_json, None);
    assert_eq!(plan.route_snapshot_json, None);
    assert_eq!(plan.reason, "Approver unavailable");
    assert_eq!(plan.expected_version, 4);
    assert_eq!(plan.instance_version, 3);
    assert_eq!(plan.record_state, "pending_approval");
    assert_eq!(plan.flow_stage_key, "approval_0");
    assert_eq!(plan.flow_kind, "leave");
    assert_eq!(
        plan.result,
        json!({"id": "rec-1", "instanceId": "inst-1", "version": 5})
    );
    let mut pooled = step(0, "old-approver", "department");
    pooled.approver_pool_json = Some("[\"old-approver\",\"other\"]".into());
    pooled.stage = Some("intake".into());
    pooled.route_snapshot_json = Some("{\"snap\":1}".into());
    let plan = plan_staff_reroute(&inp(), &inst("expense"), &[pooled], &facts).unwrap();
    assert_eq!(plan.record_state, "in_review");
    assert_eq!(plan.flow_stage_key, "intake");
    assert_eq!(
        plan.approver_pool_json.as_deref(),
        Some(json!(["new-approver"]).to_string().as_str())
    );
    assert_eq!(plan.route_snapshot_json.as_deref(), Some("{\"snap\":1}"));
    let override_facts = StaffRerouteFacts {
        replacement_authority: Some("hr_admin".into()),
        replacement_route_snapshot_json: Some("{\"snap\":2}".into()),
        ..StaffRerouteFacts::default()
    };
    let mut overtime = inst("overtime");
    overtime.phase = "completion".into();
    let mut current = step(0, "old-approver", "named");
    current.route_snapshot_json = Some("{\"snap\":1}".into());
    let plan = plan_staff_reroute(&inp(), &overtime, &[current], &override_facts).unwrap();
    assert_eq!(plan.authority, "hr_admin");
    assert_eq!(plan.route_snapshot_json.as_deref(), Some("{\"snap\":2}"));
    assert_eq!(plan.record_state, "pending_hr");
    assert_eq!(plan.flow_stage_key, "completion_0");
}

#[test]
fn plan_refusals_follow_legal_pending_then_missing_step_order() {
    let facts = StaffRerouteFacts::default();
    let mut legal_approved = inst("legal");
    legal_approved.state = "approved".into();
    let error = plan_staff_reroute(&inp(), &legal_approved, &[step(0, "old", "named")], &facts)
        .unwrap_err();
    assert_eq!(
        (error.code, error.kind),
        ("LEGAL_OWNER_REQUIRED", FailureKind::Conflict)
    );
    let mut approved_missing = inst("expense");
    approved_missing.state = "approved".into();
    let error = plan_staff_reroute(
        &inp(),
        &approved_missing,
        &[step(1, "old", "named")],
        &facts,
    )
    .unwrap_err();
    assert_eq!(
        (error.code, error.kind),
        ("APPROVAL_NOT_PENDING", FailureKind::Conflict)
    );
    for state in ["rejected", "blocked"] {
        let mut instance = inst("expense");
        instance.state = state.into();
        assert_eq!(
            plan_staff_reroute(&inp(), &instance, &[step(0, "old", "named")], &facts)
                .unwrap_err()
                .code,
            "APPROVAL_NOT_PENDING"
        );
    }
    assert_eq!(
        plan_staff_reroute(&inp(), &inst("expense"), &[], &facts)
            .unwrap_err()
            .code,
        "APPROVAL_STEP_MISSING"
    );
    assert_eq!(
        plan_staff_reroute(&inp(), &inst("expense"), &[step(1, "old", "named")], &facts)
            .unwrap_err()
            .code,
        "APPROVAL_STEP_MISSING"
    );
}

#[test]
fn plan_leave_family_independence_exempts_current_step_and_expense() {
    let facts = StaffRerouteFacts::default();
    let overlapping = vec![
        step(0, "old-approver", "department"),
        step(1, "new-approver", "hr_admin"),
    ];
    for kind in ["leave", "leave_cancellation", "overtime"] {
        let error = plan_staff_reroute(&inp(), &inst(kind), &overlapping, &facts).unwrap_err();
        assert_eq!(
            (error.code, error.kind),
            ("INDEPENDENT_HR_REQUIRED", FailureKind::InvalidInput),
            "{kind}"
        );
    }
    let plan = plan_staff_reroute(&inp(), &inst("expense"), &overlapping, &facts).unwrap();
    assert_eq!(plan.approver_user_id, "new-approver");
    let same = plan_staff_reroute(
        &inp(),
        &inst("leave"),
        &[step(0, "new-approver", "department")],
        &facts,
    )
    .unwrap();
    assert_eq!(same.previous_approver_user_id, "new-approver");
    assert_eq!(same.approver_user_id, "new-approver");
}

#[test]
fn plan_preparer_and_blocked_facts_follow_independence_precedence() {
    let preparer = StaffRerouteFacts {
        expense_preparer_is_replacement: true,
        ..StaffRerouteFacts::default()
    };
    let error = plan_staff_reroute(
        &inp(),
        &inst("expense"),
        &[step(0, "old", "named")],
        &preparer,
    )
    .unwrap_err();
    assert_eq!(
        (error.code, error.kind),
        ("SELF_APPROVAL", FailureKind::InvalidInput)
    );
    assert!(
        plan_staff_reroute(
            &inp(),
            &inst("leave"),
            &[step(0, "old", "named")],
            &preparer
        )
        .is_ok()
    );
    let blocked = StaffRerouteFacts {
        replacement_blocked_reason: Some("This approval would be a self-approval."),
        ..StaffRerouteFacts::default()
    };
    let error = plan_staff_reroute(
        &inp(),
        &inst("expense"),
        &[step(0, "old", "named")],
        &blocked,
    )
    .unwrap_err();
    assert_eq!(
        (error.code, error.kind, error.message),
        (
            "APPROVER_INELIGIBLE",
            FailureKind::InvalidInput,
            "This approval would be a self-approval."
        )
    );
    let preparer_blocked = StaffRerouteFacts {
        expense_preparer_is_replacement: true,
        replacement_blocked_reason: Some("This approval would be a self-approval."),
        ..StaffRerouteFacts::default()
    };
    assert_eq!(
        plan_staff_reroute(
            &inp(),
            &inst("expense"),
            &[step(0, "old", "named")],
            &preparer_blocked
        )
        .unwrap_err()
        .code,
        "SELF_APPROVAL"
    );
    let overlapping = vec![
        step(0, "old-approver", "department"),
        step(1, "new-approver", "hr_admin"),
    ];
    assert_eq!(
        plan_staff_reroute(&inp(), &inst("leave"), &overlapping, &blocked)
            .unwrap_err()
            .code,
        "INDEPENDENT_HR_REQUIRED"
    );
}

#[test]
fn record_state_matrix_refuses_task_legal_and_unknown_kinds() {
    assert_eq!(
        reroute_record_state("leave", "completion", "hr_admin").unwrap(),
        "pending_approval"
    );
    assert_eq!(
        reroute_record_state("leave_cancellation", "request", "named").unwrap(),
        "approved"
    );
    assert_eq!(
        reroute_record_state("overtime", "start", "hr_admin").unwrap(),
        "pending_authorization"
    );
    assert_eq!(
        reroute_record_state("overtime", "start", "named").unwrap(),
        "pending_authorization"
    );
    assert_eq!(
        reroute_record_state("overtime", "completion", "hr_admin").unwrap(),
        "pending_hr"
    );
    assert_eq!(
        reroute_record_state("overtime", "completion", "department").unwrap(),
        "pending_verification"
    );
    assert_eq!(
        reroute_record_state("expense", "request", "named").unwrap(),
        "in_review"
    );
    let legal = reroute_record_state("legal", "request", "named").unwrap_err();
    assert_eq!(
        (legal.code, legal.kind),
        ("LEGAL_OWNER_REQUIRED", FailureKind::Conflict)
    );
    for kind in ["task", "payroll", ""] {
        let error = reroute_record_state(kind, "request", "named").unwrap_err();
        assert_eq!(
            (error.code, error.kind),
            (
                "NATIVE_APPROVAL_REVISION_REQUIRED",
                FailureKind::Unavailable
            ),
            "{kind}"
        );
    }
    let facts = StaffRerouteFacts::default();
    for kind in ["task", "payroll"] {
        let error = plan_staff_reroute(&inp(), &inst(kind), &[step(0, "old", "named")], &facts)
            .unwrap_err();
        assert_eq!(
            (error.code, error.kind),
            (
                "NATIVE_APPROVAL_REVISION_REQUIRED",
                FailureKind::Unavailable
            ),
            "{kind}"
        );
    }
}

#[test]
fn snapshot_rewrite_applies_only_to_department_policy_objects() {
    let rewritten = rewrite_department_policy_snapshot(
        Some("{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-old\",\"selectedPositionId\":\"pos-old\",\"custom\":7}"),
        "person-new",
        Some("pos-new"),
    )
    .unwrap();
    let value: Value = serde_json::from_str(&rewritten).unwrap();
    assert_eq!(
        value["selector"],
        json!({"kind": "person", "personId": "person-new"})
    );
    assert_eq!(value["selectedPersonId"], "person-new");
    assert_eq!(value["selectedPositionId"], "pos-new");
    assert_eq!(value["reroutedFromPersonId"], "person-old");
    assert_eq!(value["rerouted"], true);
    assert_eq!(value["departmentPolicyVersion"], 2);
    assert_eq!(value["custom"], 7);
    let fresh = rewrite_department_policy_snapshot(
        Some("{\"departmentPolicyVersion\":1}"),
        "person-new",
        None,
    )
    .unwrap();
    let value: Value = serde_json::from_str(&fresh).unwrap();
    assert_eq!(value["selectedPersonId"], "person-new");
    assert_eq!(value["selectedPositionId"], Value::Null);
    assert!(value.get("reroutedFromPersonId").is_none());
    assert_eq!(value["rerouted"], true);
    for snapshot in [
        None,
        Some("{}"),
        Some("{\"selectedPersonId\":\"person-old\"}"),
        Some("not json"),
        Some("[1,2]"),
        Some("\"text\""),
    ] {
        assert_eq!(
            rewrite_department_policy_snapshot(snapshot, "person-new", None),
            None,
            "{snapshot:?}"
        );
    }
}

#[test]
fn block_reason_accepts_only_the_closed_verdict_set() {
    for text in [
        "The selected department approver no longer occupies the saved position. Reroute with a reason.",
        "The appointed HR reviewer is unavailable. Reroute with a reason.",
        "No eligible independent reviewer remains. Resolve this approval in Administration.",
        "The assigned approver is unavailable. An administrator must reroute with a reason.",
        "This approval would be a self-approval.",
        "The assigned approver no longer has the required company or HR authority.",
        "The HR decision must be independent of the department decision.",
    ] {
        assert_eq!(block_reason(text).unwrap(), text);
    }
    for text in [
        "",
        "something else",
        "This approval would be a self-approval",
        "This approval would be a self-approval. ",
    ] {
        let error = block_reason(text).unwrap_err();
        assert_eq!(
            (error.code, error.kind),
            (
                "STAFF_APPROVAL_REROUTE_UNAVAILABLE",
                FailureKind::Unavailable
            ),
            "{text:?}"
        );
    }
}

#[test]
fn parsed_input_flows_through_both_planners() {
    let parsed = StaffRerouteInput::parse(&json!({
        "expectedVersion": 7,
        "instanceVersion": 3,
        "approverUserId": "new-approver",
        "reason": "  Approver on leave  ",
        "ignored": 1
    }))
    .unwrap();
    let facts = StaffRerouteFacts::default();
    let plan = plan_staff_reroute(
        &parsed,
        &inst("leave"),
        &[step(0, "old-approver", "department")],
        &facts,
    )
    .unwrap();
    assert_eq!(plan.reason, "Approver on leave");
    assert_eq!(plan.expected_version, 7);
    assert_eq!(plan.instance_version, 3);
    assert_eq!(plan.result["version"], 8);
    let steps = vec![fstep(0, "old-approver", "named", None, None)];
    let plan =
        plan_from_resolved(&parsed, &full_inst("leave"), &steps, false, &resolved()).unwrap();
    assert_eq!(plan.record_state, "pending_approval");
    assert_eq!(plan.previous_approver_user_id, "old-approver");
    assert_eq!(plan.result["version"], 8);
}

#[test]
fn resolved_plan_selects_current_step_and_gates_department_rewrite() {
    let steps = vec![
        fstep(2, "approver-2", "named", None, None),
        fstep(0, "old-approver", "department", None, None),
        fstep(1, "approver-1", "named", None, None),
    ];
    let base = resolved();
    let mut instance = full_inst("leave");
    let plan = plan_from_resolved(&inp(), &instance, &steps, false, &base).unwrap();
    assert_eq!(plan.step_id, "step-0");
    assert_eq!(plan.previous_approver_user_id, "old-approver");
    instance.current_step = 1;
    let plan = plan_from_resolved(&inp(), &instance, &steps, false, &base).unwrap();
    assert_eq!(plan.step_id, "step-1");
    assert_eq!(plan.previous_approver_user_id, "approver-1");
    assert_eq!(plan.flow_stage_key, "approval_1");
    let dept_snapshot = "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-1\"}";
    let dept_steps = vec![fstep(
        0,
        "old-approver",
        "named",
        Some("department_approval"),
        Some(dept_snapshot),
    )];
    let mut eligible = resolved();
    eligible.step_block.department_step_eligible = true;
    let plan =
        plan_from_resolved(&inp(), &full_inst("leave"), &dept_steps, false, &eligible).unwrap();
    let rewritten: Value =
        serde_json::from_str(plan.route_snapshot_json.as_deref().unwrap()).unwrap();
    assert_eq!(rewritten["selectedPersonId"], "person-2");
    assert_eq!(rewritten["selectedPositionId"], "pos-2");
    assert_eq!(rewritten["reroutedFromPersonId"], "person-1");
    assert_eq!(rewritten["rerouted"], true);
    let mut no_person = resolved();
    no_person.selected_person_id = None;
    let error = plan_from_resolved(&inp(), &full_inst("leave"), &dept_steps, false, &no_person)
        .unwrap_err();
    assert_eq!(
        (error.code, error.kind),
        ("STAFF_LINK_REQUIRED", FailureKind::Conflict)
    );
    let wrong_stage = vec![fstep(
        0,
        "old-approver",
        "named",
        Some("hr_approval"),
        Some(dept_snapshot),
    )];
    let plan =
        plan_from_resolved(&inp(), &full_inst("leave"), &wrong_stage, false, &no_person).unwrap();
    assert_eq!(plan.route_snapshot_json.as_deref(), Some(dept_snapshot));
    let no_version = vec![fstep(
        0,
        "old-approver",
        "named",
        Some("department_approval"),
        Some("{\"selectedPersonId\":\"person-1\"}"),
    )];
    let plan =
        plan_from_resolved(&inp(), &full_inst("leave"), &no_version, false, &no_person).unwrap();
    assert_eq!(
        plan.route_snapshot_json.as_deref(),
        Some("{\"selectedPersonId\":\"person-1\"}")
    );
    let missing = vec![fstep(
        1,
        "old-approver",
        "named",
        Some("department_approval"),
        Some(dept_snapshot),
    )];
    assert_eq!(
        plan_from_resolved(&inp(), &full_inst("leave"), &missing, false, &no_person)
            .unwrap_err()
            .code,
        "APPROVAL_STEP_MISSING"
    );
}

#[test]
fn resolved_plan_legacy_route_wins_after_person_check_and_may_fall_back() {
    let dept_snapshot = "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-1\"}";
    let dept_steps = vec![fstep(
        0,
        "old-approver",
        "named",
        Some("department_approval"),
        Some(dept_snapshot),
    )];
    let mut legacy = resolved();
    legacy.step_block.department_step_eligible = true;
    legacy.legacy_authority = Some("hr_admin".into());
    legacy.legacy_snapshot_json = Some("{\"legacy\":true}".into());
    let plan =
        plan_from_resolved(&inp(), &full_inst("leave"), &dept_steps, false, &legacy).unwrap();
    assert_eq!(plan.authority, "hr_admin");
    assert_eq!(
        plan.route_snapshot_json.as_deref(),
        Some("{\"legacy\":true}")
    );
    let mut legacy_no_person = legacy.clone();
    legacy_no_person.selected_person_id = None;
    assert_eq!(
        plan_from_resolved(
            &inp(),
            &full_inst("leave"),
            &dept_steps,
            false,
            &legacy_no_person
        )
        .unwrap_err()
        .code,
        "STAFF_LINK_REQUIRED"
    );
    let mut legacy_no_snapshot = resolved();
    legacy_no_snapshot.legacy_authority = Some("hr_admin".into());
    let kept_steps = vec![fstep(
        0,
        "old-approver",
        "named",
        None,
        Some("{\"keep\":1}"),
    )];
    let plan = plan_from_resolved(
        &inp(),
        &full_inst("leave"),
        &kept_steps,
        false,
        &legacy_no_snapshot,
    )
    .unwrap();
    assert_eq!(plan.authority, "hr_admin");
    assert_eq!(plan.route_snapshot_json.as_deref(), Some("{\"keep\":1}"));
}

#[test]
fn resolved_plan_maps_step_block_branches_to_ineligible() {
    let dept_steps = vec![fstep(
        0,
        "old-approver",
        "named",
        Some("department_approval"),
        Some("{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-1\"}"),
    )];
    let mut dept = resolved();
    dept.step_block.department_step_eligible = false;
    let error =
        plan_from_resolved(&inp(), &full_inst("leave"), &dept_steps, false, &dept).unwrap_err();
    assert_eq!(
        (error.code, error.message),
        (
            "APPROVER_INELIGIBLE",
            "The selected department approver no longer occupies the saved position. Reroute with a reason."
        )
    );
    let hr_steps = vec![fstep(
        0,
        "old-approver",
        "named",
        Some("hr_approval"),
        Some("{\"appointedPersonId\":\"person-9\"}"),
    )];
    let mut hr = resolved();
    hr.step_block.appointed_hr_eligible = false;
    assert_eq!(
        plan_from_resolved(&inp(), &full_inst("leave"), &hr_steps, false, &hr)
            .unwrap_err()
            .message,
        "The appointed HR reviewer is unavailable. Reroute with a reason."
    );
    let mut pooled = fstep(0, "old-approver", "named", None, None);
    pooled.approver_pool_json = Some("[\"old-approver\"]".into());
    let mut pool = resolved();
    pool.step_block.expense_pool_has_eligible = false;
    assert_eq!(
        plan_from_resolved(&inp(), &full_inst("expense"), &[pooled], false, &pool)
            .unwrap_err()
            .message,
        "No eligible independent reviewer remains. Resolve this approval in Administration."
    );
    let mut assignee_instance = full_inst("leave");
    assignee_instance.assignee_user_id = Some("asg-1".into());
    let mut inactive = resolved();
    inactive.step_block.assignee_active = false;
    let plain_steps = vec![fstep(0, "old-approver", "named", None, None)];
    assert_eq!(
        plan_from_resolved(&inp(), &assignee_instance, &plain_steps, false, &inactive)
            .unwrap_err()
            .message,
        "The assigned approver is unavailable. An administrator must reroute with a reason."
    );
    assert!(
        plan_from_resolved(&inp(), &full_inst("leave"), &plain_steps, false, &inactive).is_ok()
    );
}

#[test]
fn resolved_plan_self_approval_uses_requester_assignee_and_principals() {
    let plain_steps = vec![fstep(0, "old-approver", "named", None, None)];
    let mut as_requester = inp();
    as_requester.approver_user_id = "req-1".into();
    let error = plan_from_resolved(
        &as_requester,
        &full_inst("leave"),
        &plain_steps,
        false,
        &resolved(),
    )
    .unwrap_err();
    assert_eq!(
        (error.code, error.message),
        (
            "APPROVER_INELIGIBLE",
            "This approval would be a self-approval."
        )
    );
    let mut completion = full_inst("leave");
    completion.phase = "completion".into();
    assert!(
        plan_from_resolved(&as_requester, &completion, &plain_steps, false, &resolved()).is_ok()
    );
    let mut aliased = resolved();
    aliased.step_block.principal_ids = vec![
        ("req-1".into(), "person-x".into()),
        ("new-approver".into(), "person-x".into()),
    ];
    assert_eq!(
        plan_from_resolved(&inp(), &full_inst("leave"), &plain_steps, false, &aliased)
            .unwrap_err()
            .message,
        "This approval would be a self-approval."
    );
    let mut aliased_completion = full_inst("leave");
    aliased_completion.phase = "completion".into();
    assert!(plan_from_resolved(&inp(), &aliased_completion, &plain_steps, false, &aliased).is_ok());
    let mut assignee_instance = full_inst("leave");
    assignee_instance.phase = "completion".into();
    assignee_instance.assignee_user_id = Some("asg-1".into());
    let mut assignee_aliased = resolved();
    assignee_aliased.step_block.principal_ids = vec![
        ("asg-1".into(), "person-y".into()),
        ("new-approver".into(), "person-y".into()),
    ];
    assert_eq!(
        plan_from_resolved(
            &inp(),
            &assignee_instance,
            &plain_steps,
            false,
            &assignee_aliased
        )
        .unwrap_err()
        .message,
        "This approval would be a self-approval."
    );
}

#[test]
fn resolved_plan_authority_loss_and_hr_independence_branches() {
    for authority in ["hr_admin", "holding_owner"] {
        let steps = vec![fstep(0, "old-approver", authority, None, None)];
        let mut ineligible = resolved();
        ineligible.step_block.eligible_role_user = false;
        let error = plan_from_resolved(&inp(), &full_inst("expense"), &steps, false, &ineligible)
            .unwrap_err();
        assert_eq!(
            (error.code, error.message),
            (
                "APPROVER_INELIGIBLE",
                "The assigned approver no longer has the required company or HR authority."
            ),
            "{authority}"
        );
        let plan =
            plan_from_resolved(&inp(), &full_inst("expense"), &steps, false, &resolved()).unwrap();
        assert_eq!(plan.authority, authority);
    }
    let mut instance = full_inst("expense");
    instance.current_step = 1;
    let steps = vec![
        fstep(0, "dept-user", "department", None, None),
        fstep(1, "old-hr", "hr_admin", None, None),
    ];
    let mut aliased = resolved();
    aliased.step_block.principal_ids = vec![
        ("dept-user".into(), "person-same".into()),
        ("new-approver".into(), "person-same".into()),
    ];
    assert_eq!(
        plan_from_resolved(&inp(), &instance, &steps, false, &aliased)
            .unwrap_err()
            .message,
        "The HR decision must be independent of the department decision."
    );
    let plan = plan_from_resolved(&inp(), &instance, &steps, false, &resolved()).unwrap();
    assert_eq!(plan.step_id, "step-1");
    assert_eq!(plan.authority, "hr_admin");
}

#[test]
fn resolved_plan_refuses_legal_task_and_expense_preparer() {
    let steps = vec![fstep(0, "old-approver", "named", None, None)];
    let base = resolved();
    assert_eq!(
        plan_from_resolved(&inp(), &full_inst("legal"), &steps, false, &base)
            .unwrap_err()
            .code,
        "LEGAL_OWNER_REQUIRED"
    );
    assert_eq!(
        plan_from_resolved(&inp(), &full_inst("task"), &steps, false, &base)
            .unwrap_err()
            .code,
        "NATIVE_APPROVAL_REVISION_REQUIRED"
    );
    assert_eq!(
        plan_from_resolved(&inp(), &full_inst("expense"), &steps, true, &base)
            .unwrap_err()
            .code,
        "SELF_APPROVAL"
    );
    assert!(plan_from_resolved(&inp(), &full_inst("leave"), &steps, true, &base).is_ok());
    let mut not_pending = full_inst("leave");
    not_pending.state = "approved".into();
    assert_eq!(
        plan_from_resolved(&inp(), &not_pending, &steps, false, &base)
            .unwrap_err()
            .code,
        "APPROVAL_NOT_PENDING"
    );
}
