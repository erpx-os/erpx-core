//! Portable Staff approvals queue and reroute facts (browser `/approvals`).
//!
//! Field contract, read field-by-field against the retained TypeScript path
//! (`staff-api.ts` -> `approvalQueue` -> `wf_native_work_ui_approval_queue`):
//! the TS queue row is `approval_instances.*` plus the current step's
//! `approver_user_id`. The native oversight queue row is a strict subset and
//! CANNOT be reshaped into the TS row: it lacks `phase`, `cycle`,
//! `requester_user_id`, `assignee_user_id`, `current_step`, `updated_at`,
//! `insertion_order` and `approver_user_id`, it orders newest-first with
//! `LIMIT 50` instead of oldest-first `LIMIT 250`, it drops `legal` rows and
//! it has no beta expense-only filter. Adaptation therefore happens by
//! reading the TS-identical SELECT owner-locally, not by reshaping oversight.
//! Wire envelope: TS `canonicalDestinationLinks({data})` only rewrites
//! `href`-named string fields, and no queue column matches, so `{data: rows}`
//! is byte-identical for this resource.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;

pub const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// Queue row keys in `SELECT a.*, s.approver_user_id` column order.
pub const STAFF_APPROVAL_QUEUE_FIELDS: &[&str] = &[
    "id",
    "company_id",
    "branch_id",
    "department_id",
    "record_type",
    "record_id",
    "phase",
    "cycle",
    "requester_user_id",
    "assignee_user_id",
    "state",
    "current_step",
    "blocked_reason",
    "version",
    "created_at",
    "updated_at",
    "insertion_order",
    "approver_user_id",
];

/// Oversight queue keys (`approval_oversight::ApprovalQueueRow`): the subset
/// above minus the eight fields listed in the module doc.
pub const OVERSIGHT_APPROVAL_QUEUE_FIELDS: &[&str] = &[
    "id",
    "company_id",
    "branch_id",
    "department_id",
    "record_type",
    "record_id",
    "state",
    "blocked_reason",
    "version",
    "created_at",
];

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct StaffApprovalQueueRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_type: String,
    pub record_id: String,
    pub phase: String,
    pub cycle: i64,
    pub requester_user_id: String,
    pub assignee_user_id: Option<String>,
    pub state: String,
    pub current_step: i64,
    pub blocked_reason: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub insertion_order: i64,
    pub approver_user_id: Option<String>,
}

/// TS-identical payload: the service returns `.results` (the row array) and
/// the adapter wraps it as `{data}`; no evaluated-at/context envelope.
pub fn staff_queue_payload(rows: Vec<StaffApprovalQueueRow>) -> Value {
    serde_json::json!(rows)
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(character, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}
fn positive_int(value: &Value) -> Result<i64, BusinessError> {
    let number = value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| validation("Expected number, received string"))?;
    if number.fract() != 0.0 {
        return Err(validation("Expected integer, received float"));
    }
    if number <= 0.0 {
        return Err(validation("Number must be greater than 0"));
    }
    if number > MAX_SAFE as f64 {
        return Err(validation(
            "Number must be less than or equal to 9007199254740991",
        ));
    }
    Ok(number as i64)
}

/// Body validation mirroring the zod object in `staff-api.ts` (approvals
/// reroute): unknown keys are stripped, `reason` is trimmed before its
/// 3..=2000 length check, versions are positive integers. Lengths count
/// Unicode scalar values; zod counts UTF-16 code units, so astral-plane
/// text is the only divergence (bounds still fail closed at 2000 units for
/// BMP text, and astral text fails earlier in Rust than in TS).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffRerouteInput {
    pub expected_version: i64,
    pub instance_version: i64,
    pub approver_user_id: String,
    pub reason: String,
}

impl StaffRerouteInput {
    pub fn parse(body: &Value) -> Result<Self, BusinessError> {
        let object = body
            .as_object()
            .ok_or_else(|| validation("Expected object, received array"))?;
        let expected_version = positive_int(
            object
                .get("expectedVersion")
                .ok_or_else(|| validation("Required"))?,
        )?;
        let instance_version = positive_int(
            object
                .get("instanceVersion")
                .ok_or_else(|| validation("Required"))?,
        )?;
        let approver = object
            .get("approverUserId")
            .ok_or_else(|| validation("Required"))?
            .as_str()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| validation("String must contain at least 1 character(s)"))?
            .to_owned();
        let reason = js_trim(
            object
                .get("reason")
                .ok_or_else(|| validation("Required"))?
                .as_str()
                .ok_or_else(|| validation("Expected string, received number"))?,
        )
        .to_owned();
        let length = reason.chars().count();
        if length < 3 {
            return Err(validation("String must contain at least 3 character(s)"));
        }
        if length > 2000 {
            return Err(validation("String must contain at most 2000 character(s)"));
        }
        Ok(Self {
            expected_version,
            instance_version,
            approver_user_id: approver,
            reason,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffRerouteInstanceRow {
    pub id: String,
    pub company_id: String,
    pub record_type: String,
    pub record_id: String,
    pub phase: String,
    pub state: String,
    pub current_step: i64,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffRerouteStepRow {
    pub id: String,
    pub ordinal: i64,
    pub approver_user_id: String,
    pub authority: String,
    pub approver_pool_json: Option<String>,
    pub stage: Option<String>,
    pub route_snapshot_json: Option<String>,
}

/// Full step row: planner fields plus `state`/`required_role`, which
/// cross-owner pool/department fact resolution needs
/// (`ApprovalStepInfo` alone is insufficient for those ports).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffRerouteStepFullRow {
    pub id: String,
    pub ordinal: i64,
    pub approver_user_id: String,
    pub authority: String,
    pub approver_pool_json: Option<String>,
    pub stage: Option<String>,
    pub route_snapshot_json: Option<String>,
    pub state: String,
    pub required_role: Option<String>,
}

/// Cross-owner facts composition resolves before planning (mirrors the TS
/// ports): expense preparer match, `stepBlock` verdict for the replacement,
/// and optional authority/snapshot rewrites from the department-policy and
/// legacy-expense-route branches.
#[derive(Clone, Debug, Default)]
pub struct StaffRerouteFacts {
    pub expense_preparer_is_replacement: bool,
    /// TS `stepBlock` verdict text for the replacement step, when blocked.
    /// One of the closed TS strings, hence `&'static str` for BusinessError.
    pub replacement_blocked_reason: Option<&'static str>,
    pub replacement_authority: Option<String>,
    pub replacement_route_snapshot_json: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffReroutePlan {
    pub instance_id: String,
    pub company_id: String,
    pub record_type: String,
    pub record_id: String,
    pub step_id: String,
    pub previous_approver_user_id: String,
    pub approver_user_id: String,
    pub authority: String,
    pub approver_pool_json: Option<String>,
    pub route_snapshot_json: Option<String>,
    pub reason: String,
    pub expected_version: i64,
    pub instance_version: i64,
    pub record_state: &'static str,
    pub flow_stage_key: String,
    pub flow_kind: String,
    pub result: Value,
}

/// Record state written by the route-version guard, TS ternary verbatim.
pub fn reroute_record_state(
    record_type: &str,
    phase: &str,
    authority: &str,
) -> Result<&'static str, BusinessError> {
    Ok(match record_type {
        "leave" => "pending_approval",
        "leave_cancellation" => "approved",
        "overtime" => {
            if phase == "start" {
                "pending_authorization"
            } else if authority == "hr_admin" {
                "pending_hr"
            } else {
                "pending_verification"
            }
        }
        "expense" => "in_review",
        // Task-kind revision stays with the native task command
        // (`task_reroute.rs`); TS stage5 likewise refuses it here.
        "task" => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_APPROVAL_REVISION_REQUIRED",
                "Use the native task approval reroute command.",
            ));
        }
        "legal" => {
            return Err(conflict(
                "LEGAL_OWNER_REQUIRED",
                "Use Legal to replace approvers and review document scope.",
            ));
        }
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_APPROVAL_REVISION_REQUIRED",
                "This approval kind has no native reroute revision.",
            ));
        }
    })
}

/// Department-policy snapshot rewrite (TS `rerouteApproval`): only when the
/// saved snapshot carries `departmentPolicyVersion`. Returns the JSON text
/// to store, or `None` when the branch does not apply.
pub fn rewrite_department_policy_snapshot(
    current_snapshot_json: Option<&str>,
    selected_person_id: &str,
    selected_position_id: Option<&str>,
) -> Option<String> {
    let mut snapshot: Value = serde_json::from_str(current_snapshot_json.unwrap_or("{}")).ok()?;
    let object = snapshot.as_object_mut()?;
    if !object.contains_key("departmentPolicyVersion") {
        return None;
    }
    let previous = object.get("selectedPersonId").cloned();
    object.insert(
        "selector".to_owned(),
        serde_json::json!({"kind": "person", "personId": selected_person_id}),
    );
    object.insert(
        "selectedPersonId".to_owned(),
        Value::String(selected_person_id.to_owned()),
    );
    object.insert(
        "selectedPositionId".to_owned(),
        selected_position_id.map_or(Value::Null, |value| Value::String(value.to_owned())),
    );
    if let Some(previous) = previous {
        object.insert("reroutedFromPersonId".to_owned(), previous);
    }
    object.insert("rerouted".to_owned(), Value::Bool(true));
    Some(snapshot.to_string())
}

/// Pure planning half of TS `rerouteApproval` (`application/approvals.ts`).
/// Order and codes match TS: legal, pending, current step, leave-family
/// independence, expense preparer, replacement eligibility, then mappings.
/// Authority/replay/company-authority guards stay composition ports.
pub fn plan_staff_reroute(
    input: &StaffRerouteInput,
    instance: &StaffRerouteInstanceRow,
    steps: &[StaffRerouteStepRow],
    facts: &StaffRerouteFacts,
) -> Result<StaffReroutePlan, BusinessError> {
    if instance.record_type == "legal" {
        return Err(conflict(
            "LEGAL_OWNER_REQUIRED",
            "Use Legal to replace approvers and review document scope.",
        ));
    }
    if instance.state != "pending" {
        return Err(conflict(
            "APPROVAL_NOT_PENDING",
            "Only a pending approval can be rerouted.",
        ));
    }
    let current = steps
        .iter()
        .find(|step| step.ordinal == instance.current_step)
        .ok_or_else(|| {
            conflict(
                "APPROVAL_STEP_MISSING",
                "The current approval step is missing.",
            )
        })?;
    if matches!(
        instance.record_type.as_str(),
        "leave" | "leave_cancellation" | "overtime"
    ) && steps
        .iter()
        .any(|step| step.id != current.id && step.approver_user_id == input.approver_user_id)
    {
        return Err(BusinessError::invalid(
            "INDEPENDENT_HR_REQUIRED",
            "Department and HR decisions must remain independent.",
        ));
    }
    if instance.record_type == "expense" && facts.expense_preparer_is_replacement {
        return Err(BusinessError::invalid(
            "SELF_APPROVAL",
            "An expense preparer cannot review their own preparation.",
        ));
    }
    if let Some(blocked) = facts.replacement_blocked_reason {
        return Err(BusinessError::invalid("APPROVER_INELIGIBLE", blocked));
    }
    let authority = facts
        .replacement_authority
        .clone()
        .unwrap_or_else(|| current.authority.clone());
    let record_state = reroute_record_state(&instance.record_type, &instance.phase, &authority)?;
    let flow_stage_key = current.stage.clone().unwrap_or_else(|| {
        if instance.record_type == "leave" {
            format!("approval_{}", current.ordinal)
        } else {
            format!("{}_{}", instance.phase, current.ordinal)
        }
    });
    Ok(StaffReroutePlan {
        instance_id: instance.id.clone(),
        company_id: instance.company_id.clone(),
        record_type: instance.record_type.clone(),
        record_id: instance.record_id.clone(),
        step_id: current.id.clone(),
        previous_approver_user_id: current.approver_user_id.clone(),
        approver_user_id: input.approver_user_id.clone(),
        authority,
        approver_pool_json: current
            .approver_pool_json
            .as_ref()
            .map(|_| serde_json::json!([input.approver_user_id]).to_string()),
        route_snapshot_json: facts
            .replacement_route_snapshot_json
            .clone()
            .or_else(|| current.route_snapshot_json.clone()),
        reason: input.reason.clone(),
        expected_version: input.expected_version,
        instance_version: input.instance_version,
        record_state,
        flow_stage_key,
        flow_kind: if instance.record_type == "task" {
            "staff_task".to_owned()
        } else {
            instance.record_type.clone()
        },
        result: serde_json::json!({
            "id": instance.record_id,
            "instanceId": instance.id,
            "version": input.expected_version + 1,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(record_type: &str) -> StaffRerouteInstanceRow {
        StaffRerouteInstanceRow {
            id: "inst-1".into(),
            company_id: "company".into(),
            record_type: record_type.into(),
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
    fn input() -> StaffRerouteInput {
        StaffRerouteInput {
            expected_version: 4,
            instance_version: 3,
            approver_user_id: "new-approver".into(),
            reason: "Approver unavailable".into(),
        }
    }

    #[test]
    fn queue_field_diff_is_exactly_the_eight_missing_fields() {
        let missing: Vec<&str> = STAFF_APPROVAL_QUEUE_FIELDS
            .iter()
            .filter(|field| !OVERSIGHT_APPROVAL_QUEUE_FIELDS.contains(field))
            .copied()
            .collect();
        assert_eq!(
            missing,
            [
                "phase",
                "cycle",
                "requester_user_id",
                "assignee_user_id",
                "current_step",
                "updated_at",
                "insertion_order",
                "approver_user_id"
            ]
        );
        assert_eq!(STAFF_APPROVAL_QUEUE_FIELDS.len(), 18);
        assert_eq!(OVERSIGHT_APPROVAL_QUEUE_FIELDS.len(), 10);
    }

    #[test]
    fn queue_payload_is_the_bare_row_array() {
        let value = staff_queue_payload(vec![StaffApprovalQueueRow {
            id: "a".into(),
            company_id: "c".into(),
            branch_id: None,
            department_id: None,
            record_type: "legal".into(),
            record_id: "r".into(),
            phase: "request".into(),
            cycle: 1,
            requester_user_id: "u".into(),
            assignee_user_id: None,
            state: "pending".into(),
            current_step: 0,
            blocked_reason: None,
            version: 1,
            created_at: 10,
            updated_at: 20,
            insertion_order: 7,
            approver_user_id: None,
        }]);
        assert!(value.is_array());
        assert_eq!(value[0]["insertion_order"], 7);
        assert_eq!(value[0]["approver_user_id"], serde_json::Value::Null);
        assert_eq!(value[0]["record_type"], "legal");
    }

    #[test]
    fn parse_mirrors_zod_bounds_trim_and_stripped_unknown_keys() {
        let good = StaffRerouteInput::parse(&serde_json::json!({
            "expectedVersion": 4, "instanceVersion": 3,
            "approverUserId": "u2", "reason": "  padded reason  ", "extra": true
        }))
        .unwrap();
        assert_eq!(good.reason, "padded reason");
        for (body, message) in [
            (
                serde_json::json!({"expectedVersion": 0, "instanceVersion": 3, "approverUserId": "u", "reason": "abc"}),
                "Number must be greater than 0",
            ),
            (
                serde_json::json!({"expectedVersion": 1.5, "instanceVersion": 3, "approverUserId": "u", "reason": "abc"}),
                "Expected integer, received float",
            ),
            (
                serde_json::json!({"expectedVersion": 1, "instanceVersion": 3, "approverUserId": "", "reason": "abc"}),
                "String must contain at least 1 character(s)",
            ),
            (
                serde_json::json!({"expectedVersion": 1, "instanceVersion": 3, "approverUserId": "u", "reason": " ab "}),
                "String must contain at least 3 character(s)",
            ),
            (
                serde_json::json!({"instanceVersion": 3, "approverUserId": "u", "reason": "abc"}),
                "Required",
            ),
        ] {
            let error = StaffRerouteInput::parse(&body).unwrap_err();
            assert_eq!(
                (error.code, error.message),
                ("VALIDATION_FAILED", message),
                "{body}"
            );
        }
        let long = "x".repeat(2001);
        let error = StaffRerouteInput::parse(&serde_json::json!({
            "expectedVersion": 1, "instanceVersion": 1, "approverUserId": "u", "reason": long
        }))
        .unwrap_err();
        assert_eq!(
            error.message,
            "String must contain at most 2000 character(s)"
        );
    }

    #[test]
    fn plan_checks_follow_ts_order_and_codes() {
        let facts = StaffRerouteFacts::default();
        let legal = plan_staff_reroute(
            &input(),
            &instance("legal"),
            &[step(0, "old", "named")],
            &facts,
        )
        .unwrap_err();
        assert_eq!(
            (legal.code, legal.kind),
            ("LEGAL_OWNER_REQUIRED", FailureKind::Conflict)
        );
        let mut approved = instance("expense");
        approved.state = "approved".into();
        let error = plan_staff_reroute(&input(), &approved, &[step(0, "old", "named")], &facts)
            .unwrap_err();
        assert_eq!(error.code, "APPROVAL_NOT_PENDING");
        let missing = plan_staff_reroute(
            &input(),
            &instance("expense"),
            &[step(1, "old", "named")],
            &facts,
        )
        .unwrap_err();
        assert_eq!(missing.code, "APPROVAL_STEP_MISSING");
        let leave_steps = vec![
            step(0, "old", "department"),
            step(1, "new-approver", "hr_admin"),
        ];
        let indep =
            plan_staff_reroute(&input(), &instance("leave"), &leave_steps, &facts).unwrap_err();
        assert_eq!(
            (indep.code, indep.kind),
            ("INDEPENDENT_HR_REQUIRED", FailureKind::InvalidInput)
        );
        let prep = StaffRerouteFacts {
            expense_preparer_is_replacement: true,
            ..Default::default()
        };
        let self_approval = plan_staff_reroute(
            &input(),
            &instance("expense"),
            &[step(0, "old", "named")],
            &prep,
        )
        .unwrap_err();
        assert_eq!(self_approval.code, "SELF_APPROVAL");
        let blocked = StaffRerouteFacts {
            replacement_blocked_reason: Some("This approval would be a self-approval."),
            ..Default::default()
        };
        let ineligible = plan_staff_reroute(
            &input(),
            &instance("expense"),
            &[step(0, "old", "named")],
            &blocked,
        )
        .unwrap_err();
        assert_eq!(
            (ineligible.code, ineligible.message),
            (
                "APPROVER_INELIGIBLE",
                "This approval would be a self-approval."
            )
        );
    }

    #[test]
    fn plan_mappings_and_result_match_ts() {
        let facts = StaffRerouteFacts::default();
        let plan = plan_staff_reroute(
            &input(),
            &instance("leave"),
            &[step(0, "old", "department")],
            &facts,
        )
        .unwrap();
        assert_eq!(plan.record_state, "pending_approval");
        assert_eq!(plan.flow_stage_key, "approval_0");
        assert_eq!(plan.flow_kind, "leave");
        assert_eq!(
            plan.result,
            serde_json::json!({"id": "rec-1", "instanceId": "inst-1", "version": 5})
        );
        let mut expense_step = step(0, "old", "department");
        expense_step.approver_pool_json = Some("[\"old\"]".into());
        let plan =
            plan_staff_reroute(&input(), &instance("expense"), &[expense_step], &facts).unwrap();
        assert_eq!(plan.record_state, "in_review");
        assert_eq!(plan.flow_stage_key, "request_0");
        assert_eq!(
            plan.approver_pool_json.as_deref(),
            Some("[\"new-approver\"]")
        );
        assert_eq!(
            reroute_record_state("overtime", "completion", "hr_admin").unwrap(),
            "pending_hr"
        );
        assert_eq!(
            reroute_record_state("overtime", "completion", "named").unwrap(),
            "pending_verification"
        );
        assert_eq!(
            reroute_record_state("overtime", "start", "hr_admin").unwrap(),
            "pending_authorization"
        );
        assert_eq!(
            reroute_record_state("leave_cancellation", "request", "named").unwrap(),
            "approved"
        );
        assert_eq!(
            reroute_record_state("task", "start", "named")
                .unwrap_err()
                .code,
            "NATIVE_APPROVAL_REVISION_REQUIRED"
        );
    }

    #[test]
    fn department_policy_snapshot_rewrite_matches_ts_shape() {
        let rewritten = rewrite_department_policy_snapshot(
            Some("{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-old\",\"selectedPositionId\":\"pos-old\"}"),
            "person-new",
            Some("pos-new"),
        )
        .unwrap();
        let value: Value = serde_json::from_str(&rewritten).unwrap();
        assert_eq!(
            value["selector"],
            serde_json::json!({"kind": "person", "personId": "person-new"})
        );
        assert_eq!(value["selectedPersonId"], "person-new");
        assert_eq!(value["selectedPositionId"], "pos-new");
        assert_eq!(value["reroutedFromPersonId"], "person-old");
        assert_eq!(value["rerouted"], true);
        assert_eq!(
            rewrite_department_policy_snapshot(Some("{}"), "p", None),
            None
        );
        assert_eq!(rewrite_department_policy_snapshot(None, "p", None), None);
    }
}
